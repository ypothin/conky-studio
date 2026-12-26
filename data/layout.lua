-- Draws the layout made with conky-studio (function called by
-- lua_draw_hook_post). The table L, above, describes each block (frame) and
-- its elements, in absolute coordinates in the widget window.
-- The editor preview mirrors it in Rust (crates/gui/src/layout_view/render/):
-- any change to the drawing here must be carried over there.

require 'cairo'
pcall(require, 'cairo_xlib')

local history = {}

local function rgba(cr, c, alpha)
  cairo_set_source_rgba(cr, c[1], c[2], c[3], c[4] * (alpha or 1))
end

-- Network interface of the default route (read again every 5 s): it
-- replaces ${iface} in the texts, to follow Wi-Fi or cable.
local iface, iface_at = nil, -100

local function current_iface()
  local now = os.time()
  if now - iface_at < 5 and iface then return iface end
  iface_at = now
  local found, first
  local f = io.open('/proc/net/route')
  if f then
    for line in f:lines() do
      local name, dest = line:match('^(%S+)%s+(%x+)')
      if name and name ~= 'Iface' then
        first = first or name
        if dest == '00000000' then found = name break end
      end
    end
    f:close()
  end
  iface = found or first or iface or 'lo'
  -- The name goes into shell commands: only the usual characters are allowed.
  if not iface:match('^[%w%.%-_@]+$') then iface = 'lo' end
  return iface
end

-- ${execi N command}: conky_parse runs it in the background and recreates
-- it on each call, so its result never comes. The command is run here
-- instead, and its output kept N seconds.
local slow = {}

local function run_every(every, cmd)
  local now, c = os.time(), slow[cmd]
  if c and now - c.t < every then return c.v end
  local v = ''
  local f = io.popen(cmd)
  if f then
    v = (f:read('*a') or ''):gsub('%s+$', '')
    f:close()
  end
  slow[cmd] = { t = now, v = v }
  return v
end

local function parse(s)
  if s:find('${iface}', 1, true) then
    s = s:gsub('%${iface}', (current_iface():gsub('%%', '%%%%')))
  end
  if s:find('${execi', 1, true) then
    s = s:gsub('%${execi%s+(%d+)%s+([^}]*)}', function(every, cmd)
      -- "$" in the output must not be read as a conky variable.
      return (run_every(tonumber(every), cmd):gsub('%$', '$$'))
    end)
  end
  return conky_parse(s)
end

-- Numeric value of a conky expression ("12", "3,4"…).
local function number(expr)
  local s = (parse(expr) or ''):gsub(',', '.')
  return tonumber(s:match('%-?%d+%.?%d*')) or 0
end

local function text_width(cr, s)
  local ext = cairo_text_extents_t:create()
  tolua.takeownership(ext)
  cairo_text_extents(cr, s, ext)
  return ext.x_advance
end

local function font(cr, b, size, bold)
  cairo_select_font_face(cr, b.font, CAIRO_FONT_SLANT_NORMAL,
    bold and CAIRO_FONT_WEIGHT_BOLD or CAIRO_FONT_WEIGHT_NORMAL)
  cairo_set_font_size(cr, size)
end

local function draw_text(cr, b, it)
  local x, y = b.x, b.y + it.y
  font(cr, b, it.s, it.bold)
  -- "raw": texts read by the script itself (names of disks…), never given to conky.
  local label = it.label
  if not it.raw and label:find('${', 1, true) then label = parse(label) or '' end
  local label_w = 0
  if label ~= '' then
    rgba(cr, b.lc)
    cairo_move_to(cr, x, y)
    cairo_show_text(cr, label)
    label_w = text_width(cr, label)
  end
  if it.rule then
    local rx = x + label_w + (label_w > 0 and it.s * 0.5 or 0)
    if rx < x + b.w then
      rgba(cr, b.ac)
      cairo_set_line_width(cr, 1.5)
      cairo_move_to(cr, rx, y - it.s * 0.3)
      cairo_line_to(cr, x + b.w, y - it.s * 0.3)
      cairo_stroke(cr)
    end
  end
  if it.value ~= '' then
    -- Value alone (free text): bold if asked, aligned according to "an".
    font(cr, b, it.s, label == '' and it.bold)
    local v = it.raw and it.value or parse(it.value) or ''
    local vx = x
    if label == '' and (it.an or 0) > 0 then
      vx = x + (b.w - text_width(cr, v)) * it.an
    elseif label ~= '' then
      if b.align then
        vx = x + b.w - text_width(cr, v)
      else
        vx = x + label_w + it.s * 0.4
      end
    end
    rgba(cr, b.c)
    cairo_move_to(cr, vx, y)
    cairo_show_text(cr, v)
  end
end

local function rounded(cr, x, y, w, h, r)
  r = math.min(r, w / 2, h / 2)
  if r <= 0 then
    cairo_rectangle(cr, x, y, w, h)
    return
  end
  cairo_new_sub_path(cr)
  cairo_arc(cr, x + w - r, y + r, r, -math.pi / 2, 0)
  cairo_arc(cr, x + w - r, y + h - r, r, 0, math.pi / 2)
  cairo_arc(cr, x + r, y + h - r, r, math.pi / 2, math.pi)
  cairo_arc(cr, x + r, y + r, r, math.pi, 3 * math.pi / 2)
  cairo_close_path(cr)
end

-- Mix of two colours (t from 0 to 1).
local function mix(a, b, t)
  return { a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t,
           a[3] + (b[3] - a[3]) * t, a[4] + (b[4] - a[4]) * t }
end

-- Colour by level (percentage), if the element asks for it.
local function level_colour(b, pct, default)
  if b.lv then
    if pct >= b.lv.crit then return b.lv.c end
    if pct >= b.lv.warn then return b.lv.w end
  end
  return default or b.ac
end

local function linear(x0, y0, x1, y1, stops)
  local pat = cairo_pattern_create_linear(x0, y0, x1, y1)
  for _, s in ipairs(stops) do
    cairo_pattern_add_color_stop_rgba(pat, s[1], s[2][1], s[2][2], s[2][3], s[2][4] * (s[3] or 1))
  end
  return pat
end

local function fill_with(cr, pat)
  cairo_set_source(cr, pat)
  cairo_fill(cr)
  cairo_pattern_destroy(pat)
end

-- Glow: the shape enlarged, very transparent, several times.
local function halo(cr, c, shape)
  for g = 3, 1, -1 do
    shape(g * 1.5)
    rgba(cr, c, 0.07)
    cairo_fill(cr)
  end
end

local white = { 1, 1, 1, 1 }

-- Glossy highlight: white gradient on the top half of a shape.
local function gloss(cr, x, y, w, h, r, strength)
  cairo_save(cr)
  rounded(cr, x, y, w, h, r)
  cairo_clip(cr)
  cairo_rectangle(cr, x, y, w, h / 2)
  fill_with(cr, linear(0, y, 0, y + h / 2, { { 0, white, 0.55 * strength }, { 1, white, 0.08 * strength } }))
  cairo_restore(cr)
end

local function draw_bar(cr, b, it)
  local pct = math.max(0, math.min(100, it.pct or number(it.value)))
  local x, y, w, h = b.x, b.y + it.y, b.w, it.h
  local c = level_colour(b, pct)
  if b.bs == 'segments' then
    local n, gap = b.seg, 2
    local sw = (w - gap * (n - 1)) / n
    local lit = math.floor(n * pct / 100 + 0.5)
    for i = 0, n - 1 do
      local sx = x + i * (sw + gap)
      local r = math.min(2, h / 2)
      if i < lit then
        local cc = b.lv and level_colour(b, 100 * (i + 1) / n) or mix(b.ac, b.ac2, i / (n - 1))
        if b.glow then halo(cr, cc, function(g) rounded(cr, sx - g, y - g, sw + 2 * g, h + 2 * g, r + g) end) end
        rgba(cr, cc)
      else
        rgba(cr, b.ac, 0.15)
      end
      rounded(cr, sx, y, sw, h, r)
      cairo_fill(cr)
      if b.gloss and i < lit then gloss(cr, sx, y, sw, h, r, 1) end
    end
    return
  end
  local r = b.bs == 'flat' and 0 or h / 2
  rounded(cr, x, y, w, h, r)
  rgba(cr, b.ac, 0.18)
  cairo_fill(cr)
  if pct <= 0 then return end
  local fw = w * pct / 100
  -- Pill readable even at 1 %.
  if r > 0 then fw = math.max(fw, h) end
  if b.glow then halo(cr, c, function(g) rounded(cr, x - g, y - g, fw + 2 * g, h + 2 * g, r + g) end) end
  rounded(cr, x, y, fw, h, r)
  if b.bs == 'gradient' and not b.lv then
    fill_with(cr, linear(x, 0, x + w, 0, { { 0, b.ac }, { 1, b.ac2 } }))
  else
    rgba(cr, c)
    cairo_fill(cr)
  end
  if b.gloss then gloss(cr, x, y, fw, h, r, 1) end
end

local function draw_graph(cr, b, it)
  local h = history[it.id] or {}
  history[it.id] = h
  h[#h + 1] = number(it.value)
  local n = math.max(2, math.floor(b.w / 3))
  while #h > n do table.remove(h, 1) end
  local max = it.max or 0
  if max <= 0 then
    for _, v in ipairs(h) do if v > max then max = v end end
  end
  if max <= 0 then max = 1 end
  local x, y, gh = b.x, b.y + it.y, it.h
  local step = b.w / (n - 1)
  local x0 = x + b.w - (#h - 1) * step
  rgba(cr, b.ac, 0.1)
  rounded(cr, x, y, b.w, gh, b.gs == 'columns' and 0 or 3)
  cairo_fill(cr)
  if #h < 2 then return end
  local pts = {}
  for i, v in ipairs(h) do
    pts[i] = { x0 + (i - 1) * step, y + gh - gh * math.min(v, max) / max }
  end
  local last = 100 * math.min(h[#h], max) / max
  local c = level_colour(b, last)
  if b.gs == 'columns' then
    local cw = math.max(1, step - 1)
    for i, p in ipairs(pts) do
      local ph = y + gh - p[2]
      local pct = 100 * ph / gh
      rgba(cr, b.lv and level_colour(b, pct) or mix(b.ac, b.ac2, ph / gh))
      cairo_rectangle(cr, p[1] - cw / 2, p[2], cw, ph)
      cairo_fill(cr)
    end
    return
  end
  local function path(close)
    cairo_move_to(cr, pts[1][1], pts[1][2])
    for i = 2, #pts do
      local p0, p1 = pts[i - 1], pts[i]
      if b.gs == 'smooth' then
        local mx = (p0[1] + p1[1]) / 2
        cairo_curve_to(cr, mx, p0[2], mx, p1[2], p1[1], p1[2])
      else
        cairo_line_to(cr, p1[1], p1[2])
      end
    end
    if close then
      cairo_line_to(cr, pts[#pts][1], y + gh)
      cairo_line_to(cr, pts[1][1], y + gh)
      cairo_close_path(cr)
    end
  end
  if b.gs ~= 'line' then
    path(true)
    local top = b.gs == 'smooth' and b.ac2 or c
    fill_with(cr, linear(0, y, 0, y + gh, { { 0, top, 0.55 }, { 1, c, 0.04 } }))
  end
  if b.glow then
    path(false)
    rgba(cr, c, 0.18)
    cairo_set_line_width(cr, 6)
    cairo_stroke(cr)
  end
  path(false)
  rgba(cr, c)
  cairo_set_line_width(cr, 1.6)
  cairo_stroke(cr)
end

local function draw_rule(cr, b, it)
  local x, y = b.x, b.y + it.y
  rgba(cr, b.ac)
  if it.dotted then
    local px = x
    while px < x + b.w do
      cairo_rectangle(cr, px, y - it.th / 2, math.min(2, x + b.w - px), it.th)
      px = px + 5
    end
    cairo_fill(cr)
  else
    cairo_rectangle(cr, x, y - it.th / 2, b.w, it.th)
    cairo_fill(cr)
  end
end

-- Circular gauge: angles in degrees, 0 at the top, clockwise.
local function arc(cr, cx, cy, r, from, to)
  cairo_new_sub_path(cr)
  cairo_arc(cr, cx, cy, r, from, to)
  cairo_stroke(cr)
end

local function draw_ring(cr, b, it)
  local cx, cy = b.x + it.cx, b.y + it.cy
  local a0, a1 = math.rad(it.a0 - 90), math.rad(it.a1 - 90)
  local span = a1 - a0
  local cap = it.round and CAIRO_LINE_CAP_ROUND or CAIRO_LINE_CAP_BUTT
  for i, t in ipairs(it.tracks) do
    local base = i == 1 and b.ac or b.lc
    local second = i == 1 and b.ac2 or mix(b.lc, b.ac2, 0.5)
    local frac = math.max(0, math.min(1, number(t.value) / t.max))
    local c = level_colour(b, 100 * frac, base)
    cairo_set_line_width(cr, it.th)
    if b.rs == 'segments' then
      local n = b.seg
      local full = math.abs(span) >= 2 * math.pi - 0.01
      local gap = math.rad(4)
      local seg = (span - gap * (full and n or n - 1)) / n
      local lit = math.floor(n * frac + 0.5)
      cairo_set_line_cap(cr, CAIRO_LINE_CAP_BUTT)
      for k = 0, n - 1 do
        local s0 = a0 + k * (seg + gap)
        if k < lit then
          local cc = b.lv and level_colour(b, 100 * (k + 1) / n, base) or mix(base, second, k / math.max(1, n - 1))
          if b.glow then
            rgba(cr, cc, 0.12)
            cairo_set_line_width(cr, it.th + 6)
            arc(cr, cx, cy, t.r, s0, s0 + seg)
            cairo_set_line_width(cr, it.th)
          end
          rgba(cr, cc)
        else
          rgba(cr, base, 0.15)
        end
        arc(cr, cx, cy, t.r, s0, s0 + seg)
      end
    else
      cairo_set_line_cap(cr, cap)
      rgba(cr, base, 0.18)
      arc(cr, cx, cy, t.r, a0, a1)
      if frac > 0 then
        local a = a0 + span * frac
        if b.glow then
          cairo_set_line_width(cr, it.th + 7)
          rgba(cr, c, 0.1)
          arc(cr, cx, cy, t.r, a0, a)
          cairo_set_line_width(cr, it.th)
        end
        if b.rs == 'gradient' and not b.lv then
          -- Gradient along the arc: small pieces of interpolated colour.
          local pieces = math.max(2, math.ceil(math.abs(a - a0) / math.rad(2)))
          cairo_set_line_cap(cr, CAIRO_LINE_CAP_BUTT)
          for k = 0, pieces - 1 do
            local f0, f1 = k / pieces, (k + 1) / pieces
            rgba(cr, mix(base, second, frac * (f0 + f1) / 2))
            arc(cr, cx, cy, t.r, a0 + (a - a0) * f0, a0 + (a - a0) * f1 + 0.004)
          end
          if it.round then
            -- Rounded ends: a disc at each end.
            for _, e in ipairs({ { a0, base }, { a, mix(base, second, frac) } }) do
              rgba(cr, e[2])
              cairo_arc(cr, cx + t.r * math.cos(e[1]), cy + t.r * math.sin(e[1]), it.th / 2, 0, 2 * math.pi)
              cairo_fill(cr)
            end
          end
        else
          rgba(cr, c)
          arc(cr, cx, cy, t.r, a0, a)
        end
        if b.gloss then
          -- Highlight: a thin, light stroke on the outer edge of the arc.
          local lw = cairo_get_line_width(cr)
          cairo_set_line_width(cr, math.max(1, it.th * 0.3))
          rgba(cr, white, 0.35)
          arc(cr, cx, cy, t.r + it.th * 0.2, a0, a)
          cairo_set_line_width(cr, lw)
        end
      end
    end
  end
  cairo_set_line_cap(cr, CAIRO_LINE_CAP_BUTT)
  if it.text ~= '' then
    local s = parse(it.text) or ''
    font(cr, b, it.ts, true)
    rgba(cr, b.c)
    cairo_move_to(cr, cx - text_width(cr, s) / 2, cy + it.ty)
    cairo_show_text(cr, s)
  end
  if it.label ~= '' then
    font(cr, b, it.ls, false)
    rgba(cr, b.lc)
    cairo_move_to(cr, cx - text_width(cr, it.label) / 2, cy + it.ly)
    cairo_show_text(cr, it.label)
  end
end

-- PNG images, loaded once. "~" is the home folder; a
-- relative path starts from the theme folder (conky's current folder).
local images = {}

local function draw_image(cr, b, it)
  if it.path == '' then return end
  local img = images[it.path]
  if img == nil then
    local path = it.path:gsub('^~', os.getenv('HOME') or '~')
    img = cairo_image_surface_create_from_png(path)
    if cairo_surface_status(img) ~= CAIRO_STATUS_SUCCESS then
      cairo_surface_destroy(img)
      img = false
    end
    images[it.path] = img
  end
  if not img then return end
  local iw, ih = cairo_image_surface_get_width(img), cairo_image_surface_get_height(img)
  if iw == 0 or ih == 0 then return end
  cairo_save(cr)
  cairo_translate(cr, b.x, b.y + it.y)
  cairo_scale(cr, b.w / iw, it.h / ih)
  cairo_set_source_surface(cr, img, 0, 0)
  cairo_paint(cr)
  cairo_restore(cr)
end

-- Soft shadow around a block: growing, fainter outlines, drawn only
-- outside the block so that a see-through background stays clean.
local function panel_shadow(cr, p)
  cairo_save(cr)
  cairo_set_fill_rule(cr, CAIRO_FILL_RULE_EVEN_ODD)
  cairo_rectangle(cr, p.x - 40, p.y - 40, p.w + 80, p.h + 80)
  rounded(cr, p.x, p.y, p.w, p.h, p.r)
  cairo_clip(cr)
  cairo_set_fill_rule(cr, CAIRO_FILL_RULE_WINDING)
  for i = 1, 10 do
    rounded(cr, p.x - i, p.y - i + 3, p.w + 2 * i, p.h + 2 * i, p.r + i)
    cairo_set_source_rgba(cr, 0, 0, 0, 0.045 * (1 - i / 11))
    cairo_fill(cr)
  end
  cairo_restore(cr)
end

-- Frosted glass: conky-studio prepares blurred images of the wallpaper, one for
-- each screen, and gives in a small file their paths and the position of this
-- window. Without it, the block is simply transparent.
local glass_file = os.getenv('CONKY_STUDIO_GLASS')
local glass_text, glass_images = nil, {}
local glass = { x = 0, y = 0, shots = {} }

local function read_glass()
  local f = glass_file and io.open(glass_file)
  if not f then return end
  local text = f:read('*a')
  f:close()
  if not text or text == glass_text or not text:find('^conky%-studio%-glass 1\n') then return end
  glass_text = text
  glass = { x = 0, y = 0, shots = {} }
  local wanted = {}
  for line in text:gmatch('[^\n]+') do
    local wx, wy = line:match('^window (%-?%d+) (%-?%d+)$')
    if wx then glass.x, glass.y = tonumber(wx), tonumber(wy) end
    local bl, sa, x, y, w, h, path = line:match('^image (%d+) (%d+) (%-?%d+) (%-?%d+) (%d+) (%d+) (.+)$')
    if bl then
      table.insert(glass.shots, { bl = bl, sa = sa, x = tonumber(x), y = tonumber(y),
        w = tonumber(w), h = tonumber(h), path = path })
      wanted[path] = true
    end
  end
  -- The images of the previous wallpaper are freed.
  for path, img in pairs(glass_images) do
    if not wanted[path] then
      if img then cairo_surface_destroy(img) end
      glass_images[path] = nil
    end
  end
end

local function glass_image(path)
  local img = glass_images[path]
  if img == nil then
    img = cairo_image_surface_create_from_png(path)
    if cairo_surface_status(img) ~= CAIRO_STATUS_SUCCESS then
      cairo_surface_destroy(img)
      img = false
    end
    glass_images[path] = img
  end
  return img
end

local function draw_glass(cr, p)
  for _, s in ipairs(glass.shots) do
    local img = s.bl == p.bl and s.sa == p.sa and glass_image(s.path)
    if img then
      cairo_save(cr)
      rounded(cr, p.x, p.y, p.w, p.h, p.r)
      cairo_clip(cr)
      cairo_translate(cr, s.x - glass.x, s.y - glass.y)
      cairo_rectangle(cr, 0, 0, s.w, s.h)
      cairo_clip(cr)
      cairo_scale(cr, s.w / cairo_image_surface_get_width(img), s.h / cairo_image_surface_get_height(img))
      cairo_set_source_surface(cr, img, 0, 0)
      cairo_pattern_set_extend(cairo_get_source(cr), CAIRO_EXTEND_PAD)
      cairo_paint(cr)
      cairo_restore(cr)
    end
  end
end

local function draw_panel(cr, p)
  if p.sh then panel_shadow(cr, p) end
  if p.fx == 'frosted' then draw_glass(cr, p) end
  if p.bg[4] > 0 or (p.bg2 and p.bg2[4] > 0) then
    rounded(cr, p.x, p.y, p.w, p.h, p.r)
    if p.bg2 then
      fill_with(cr, linear(0, p.y, 0, p.y + p.h, { { 0, p.bg }, { 1, p.bg2 } }))
    else
      rgba(cr, p.bg)
      cairo_fill(cr)
    end
  end
  local s = p.fs or 0.6
  if p.fx == 'gloss' then
    gloss(cr, p.x, p.y, p.w, p.h, p.r, s)
    -- Light rim just below the top edge.
    rgba(cr, white, 0.6 * s)
    cairo_set_line_width(cr, 1)
    cairo_move_to(cr, p.x + p.r, p.y + 1.5)
    cairo_line_to(cr, p.x + p.w - p.r, p.y + 1.5)
    cairo_stroke(cr)
  elseif p.fx == 'glass' then
    -- Diagonal highlight from the top-left corner.
    cairo_save(cr)
    rounded(cr, p.x, p.y, p.w, p.h, p.r)
    cairo_clip(cr)
    cairo_rectangle(cr, p.x, p.y, p.w, p.h)
    fill_with(cr, linear(p.x, p.y, p.x + p.w * 0.7, p.y + p.h * 0.7,
      { { 0, white, 0.22 * s }, { 0.45, white, 0.05 * s }, { 1, white, 0 } }))
    cairo_restore(cr)
    -- Luminous edge: light at the top, almost invisible at the bottom.
    rounded(cr, p.x + 0.5, p.y + 0.5, p.w - 1, p.h - 1, p.r)
    local pat = linear(0, p.y, 0, p.y + p.h,
      { { 0, white, 0.7 * s }, { 0.35, white, 0.15 * s }, { 1, white, 0.05 * s } })
    cairo_set_source(cr, pat)
    cairo_set_line_width(cr, 1)
    cairo_stroke(cr)
    cairo_pattern_destroy(pat)
  elseif p.fx == 'frosted' then
    -- Light caught by the edge: bright at the top, fainter at the bottom.
    rounded(cr, p.x + 0.5, p.y + 0.5, p.w - 1, p.h - 1, p.r)
    local pat = linear(0, p.y, 0, p.y + p.h,
      { { 0, white, 0.75 * s }, { 0.5, white, 0.15 * s }, { 1, white, 0.35 * s } })
    cairo_set_source(cr, pat)
    cairo_set_line_width(cr, 1)
    cairo_stroke(cr)
    cairo_pattern_destroy(pat)
  end
  if p.fx == 'neon' and p.bc[4] > 0 then
    -- Glowing edge: wide, faint strokes of the border colour under it.
    local bw = math.max(1, p.bw)
    for g = 4, 1, -1 do
      rounded(cr, p.x + bw / 2, p.y + bw / 2, p.w - bw, p.h - bw, p.r)
      rgba(cr, p.bc, 0.12 * s)
      cairo_set_line_width(cr, bw + g * 3)
      cairo_stroke(cr)
    end
  end
  if p.bw > 0 and p.bc[4] > 0 then
    rounded(cr, p.x + p.bw / 2, p.y + p.bw / 2, p.w - p.bw, p.h - p.bw, p.r)
    rgba(cr, p.bc)
    cairo_set_line_width(cr, p.bw)
    cairo_stroke(cr)
  end
end

-- Analog clock. Angles in degrees, 0 at 12 o'clock, clockwise.
local ROMAN = { [0] = 'XII', [3] = 'III', [6] = 'VI', [9] = 'IX' }

local function polar(cx, cy, r, deg)
  local a = math.rad(deg)
  return cx + r * math.sin(a), cy - r * math.cos(a)
end

-- Straight stroke along the radius at `deg`, from r0 to r1, shifted by dx.
local function radial(cr, cx, cy, deg, r0, r1, w, dx)
  cairo_save(cr)
  cairo_translate(cr, cx, cy)
  cairo_rotate(cr, math.rad(deg))
  cairo_set_line_width(cr, w)
  cairo_move_to(cr, dx or 0, -r0)
  cairo_line_to(cr, dx or 0, -r1)
  cairo_stroke(cr)
  cairo_restore(cr)
end

-- A hand pointing at `deg`: `len` ahead of the center, `tail` behind it.
local function hand(cr, cx, cy, deg, len, w, tail, shape, c, shadow)
  cairo_save(cr)
  cairo_translate(cr, cx, cy)
  cairo_rotate(cr, math.rad(deg))
  if shape == 'baton' then
    cairo_set_line_cap(cr, CAIRO_LINE_CAP_ROUND)
    cairo_set_line_width(cr, w)
    cairo_move_to(cr, 0, tail)
    cairo_line_to(cr, 0, -len)
    rgba(cr, c)
    cairo_stroke(cr)
    if not shadow then
      -- Luminous strip along the hand.
      cairo_set_line_width(cr, w * 0.38)
      cairo_move_to(cr, 0, -len * 0.35)
      cairo_line_to(cr, 0, -len * 0.92)
      rgba(cr, white, 0.4)
      cairo_stroke(cr)
    end
  else
    cairo_move_to(cr, 0, tail)
    cairo_line_to(cr, -w / 2, -len * 0.22)
    cairo_line_to(cr, 0, -len)
    cairo_line_to(cr, w / 2, -len * 0.22)
    cairo_close_path(cr)
    rgba(cr, c)
    cairo_fill(cr)
    if not shadow then
      -- Two facets: the right half catches less light.
      cairo_move_to(cr, 0, tail)
      cairo_line_to(cr, w / 2, -len * 0.22)
      cairo_line_to(cr, 0, -len)
      cairo_close_path(cr)
      cairo_set_source_rgba(cr, 0, 0, 0, 0.25)
      cairo_fill(cr)
    end
  end
  cairo_restore(cr)
end

-- "Rings" face: arcs that fill clockwise from 12, outside in: the day
-- (24 h), the hours (12 h), the minutes and the seconds; inside, a plain
-- face with four marks and thin hands.
local RINGS = { { 0.36, 0.73, 0.66, 1 }, { 0.92, 0.60, 0.0, 1 }, { 0.57, 0.10, 0.49, 1 }, { 0.89, 0.0, 0.11, 1 } }

local function draw_rings_dial(cr, b, it, cx, cy, hour, minute, second, day, day24)
  local r = it.r
  local n = it.sec and 4 or 3
  local t, g = r * 0.075, r * 0.035
  local angles = { day24, hour, minute, second }
  cairo_set_line_cap(cr, CAIRO_LINE_CAP_BUTT)
  cairo_set_line_width(cr, t)
  for k = 1, n do
    local rk = r - t / 2 - (k - 1) * (t + g)
    local c = RINGS[k]
    -- Faint track, then the part of the turn already done.
    rgba(cr, c, 0.15)
    cairo_new_sub_path(cr)
    cairo_arc(cr, cx, cy, rk, 0, 2 * math.pi)
    cairo_stroke(cr)
    local a = angles[k]
    if a > 0.5 then
      local a0, a1 = -math.pi / 2, -math.pi / 2 + math.rad(a)
      if b.glow then
        rgba(cr, c, 0.25)
        cairo_set_line_width(cr, t + 6)
        cairo_new_sub_path(cr)
        cairo_arc(cr, cx, cy, rk, a0, a1)
        cairo_stroke(cr)
        cairo_set_line_width(cr, t)
      end
      rgba(cr, c)
      cairo_new_sub_path(cr)
      cairo_arc(cr, cx, cy, rk, a0, a1)
      cairo_stroke(cr)
    end
  end

  -- The face inside the rings.
  local rf = r - n * (t + g) - g
  if it.fill then
    local pat = cairo_pattern_create_radial(cx, cy - rf * 0.35, rf * 0.05, cx, cy, rf)
    cairo_pattern_add_color_stop_rgba(pat, 0, b.ac[1], b.ac[2], b.ac[3], 0.28 * b.ac[4])
    cairo_pattern_add_color_stop_rgba(pat, 1, b.ac2[1], b.ac2[2], b.ac2[3], 0.10 * b.ac2[4])
    cairo_arc(cr, cx, cy, rf, 0, 2 * math.pi)
    fill_with(cr, pat)
  end
  rgba(cr, b.c)
  for q = 0, 3 do
    if not (it.date and q == 1) then
      radial(cr, cx, cy, q * 90, rf * 0.88, rf * 0.72, math.max(1.2, rf * 0.035))
    end
  end
  if it.date then
    local w, h = rf * 0.3, rf * 0.2
    local x = cx + rf * 0.62 - w / 2
    rounded(cr, x, cy - h / 2, w, h, rf * 0.04)
    rgba(cr, b.c, 0.12)
    cairo_fill(cr)
    font(cr, b, h * 0.7, true)
    rgba(cr, b.c)
    cairo_move_to(cr, x + (w - text_width(cr, day)) / 2, cy + h * 0.25)
    cairo_show_text(cr, day)
  end
  if it.label ~= '' then
    font(cr, b, it.ls, false)
    rgba(cr, b.lc)
    cairo_move_to(cr, cx - text_width(cr, it.label) / 2, cy + rf * 0.45)
    cairo_show_text(cr, it.label)
  end
  cairo_set_line_cap(cr, CAIRO_LINE_CAP_ROUND)
  rgba(cr, b.c)
  radial(cr, cx, cy, hour, 0, rf * 0.45, math.max(1.5, rf * 0.05))
  radial(cr, cx, cy, minute, 0, rf * 0.7, math.max(1.2, rf * 0.04))
  cairo_new_sub_path(cr)
  cairo_arc(cr, cx, cy, math.max(2, rf * 0.07), 0, 2 * math.pi)
  cairo_fill(cr)
  cairo_set_line_cap(cr, CAIRO_LINE_CAP_BUTT)
end

local function draw_dial_at(cr, b, it, cx, cy, hour, minute, second, day, day24)
  if it.face == 'rings' then
    return draw_rings_dial(cr, b, it, cx, cy, hour, minute, second, day, day24)
  end
  local r = it.r
  cairo_set_line_cap(cr, CAIRO_LINE_CAP_BUTT)
  -- Tinted face: radial gradient of the two accent colours.
  if it.fill then
    local pat = cairo_pattern_create_radial(cx, cy - r * 0.35, r * 0.05, cx, cy, r)
    cairo_pattern_add_color_stop_rgba(pat, 0, b.ac[1], b.ac[2], b.ac[3], 0.28 * b.ac[4])
    cairo_pattern_add_color_stop_rgba(pat, 1, b.ac2[1], b.ac2[2], b.ac2[3], 0.10 * b.ac2[4])
    cairo_arc(cr, cx, cy, r, 0, 2 * math.pi)
    fill_with(cr, pat)
  end
  -- Bevelled rim: light at the top, darker at the bottom.
  local rim = linear(0, cy - r, 0, cy + r, { { 0, mix(b.lc, white, 0.6), 0.95 }, { 1, b.lc, 0.3 } })
  cairo_set_source(cr, rim)
  cairo_set_line_width(cr, math.max(1, r * 0.035))
  cairo_new_sub_path(cr)
  cairo_arc(cr, cx, cy, r * 0.98, 0, 2 * math.pi)
  cairo_stroke(cr)
  cairo_pattern_destroy(rim)

  -- Hour and minute marks.
  local ro = r * 0.9
  for i = 0, 59 do
    local deg, is_hour = i * 6, i % 5 == 0
    if it.face == 'minimal' then
      if is_hour then
        local x, y = polar(cx, cy, ro - r * 0.04, deg)
        rgba(cr, i % 15 == 0 and b.c or b.lc)
        cairo_new_sub_path(cr)
        cairo_arc(cr, x, y, i % 15 == 0 and r * 0.04 or r * 0.025, 0, 2 * math.pi)
        cairo_fill(cr)
      end
    elseif is_hour then
      rgba(cr, b.lc)
      if it.face == 'modern' then
        local w = math.max(1.5, r * 0.035)
        cairo_set_line_cap(cr, CAIRO_LINE_CAP_ROUND)
        if i == 0 then
          radial(cr, cx, cy, deg, ro, ro - r * 0.15, w, -w * 0.9)
          radial(cr, cx, cy, deg, ro, ro - r * 0.15, w, w * 0.9)
        else
          radial(cr, cx, cy, deg, ro, ro - r * 0.12, w)
        end
        cairo_set_line_cap(cr, CAIRO_LINE_CAP_BUTT)
      else
        radial(cr, cx, cy, deg, ro, ro - r * 0.09, math.max(1.2, r * 0.025))
      end
    else
      rgba(cr, b.lc, 0.55)
      radial(cr, cx, cy, deg, ro, ro - r * 0.04, math.max(0.6, r * 0.008))
    end
  end

  -- Numerals (the date window takes the place of 3).
  if it.face == 'classic' or it.face == 'roman' then
    local size = r * (it.face == 'roman' and 0.16 or 0.15)
    font(cr, b, size, it.face == 'roman')
    rgba(cr, b.c)
    for h = 0, 11 do
      local s = it.face == 'roman' and ROMAN[h] or (it.face == 'classic' and tostring(h == 0 and 12 or h))
      if s and not (it.date and h == 3) then
        local x, y = polar(cx, cy, r * 0.68, h * 30)
        cairo_move_to(cr, x - text_width(cr, s) / 2, y + size * 0.36)
        cairo_show_text(cr, s)
      end
    end
  end

  if it.date then
    local w, h = r * 0.27, r * 0.17
    local x, y = cx + r * 0.52 - w / 2, cy - h / 2
    rounded(cr, x, y, w, h, r * 0.03)
    cairo_set_source_rgba(cr, 0, 0, 0, 0.35)
    cairo_fill_preserve(cr)
    rgba(cr, b.ac)
    cairo_set_line_width(cr, math.max(0.8, r * 0.012))
    cairo_stroke(cr)
    font(cr, b, h * 0.7, true)
    rgba(cr, b.c)
    cairo_move_to(cr, x + (w - text_width(cr, day)) / 2, cy + h * 0.25)
    cairo_show_text(cr, day)
  end

  if it.label ~= '' then
    font(cr, b, it.ls, false)
    rgba(cr, b.lc)
    cairo_move_to(cr, cx - text_width(cr, it.label) / 2, cy + r * 0.38)
    cairo_show_text(cr, it.label)
  end

  -- Hands, each with its shadow slightly below and to the right.
  local sx, sy = r * 0.012, r * 0.025
  local shade = { 0, 0, 0, 0.35 }
  local function hands(dx, dy, shadow)
    hand(cr, cx + dx, cy + dy, hour, r * 0.5, r * 0.085, r * 0.1, it.hands, shadow and shade or b.c, shadow)
    hand(cr, cx + dx, cy + dy, minute, r * 0.76, r * 0.06, r * 0.12, it.hands, shadow and shade or b.c, shadow)
  end
  hands(sx, sy, true)
  hands(0, 0, false)
  if it.sec then
    local w = math.max(1, r * 0.014)
    cairo_set_line_cap(cr, CAIRO_LINE_CAP_ROUND)
    if b.glow then
      rgba(cr, b.ac, 0.15)
      radial(cr, cx, cy, second, -r * 0.2, r * 0.86, w + 5)
    end
    rgba(cr, shade)
    radial(cr, cx + sx, cy + sy, second, -r * 0.2, r * 0.86, w)
    rgba(cr, b.ac)
    radial(cr, cx, cy, second, -r * 0.2, r * 0.86, w)
    -- Counterweight.
    local x, y = polar(cx, cy, -r * 0.15, second)
    cairo_new_sub_path(cr)
    cairo_arc(cr, x, y, r * 0.035, 0, 2 * math.pi)
    cairo_fill(cr)
    cairo_set_line_cap(cr, CAIRO_LINE_CAP_BUTT)
  end
  -- Center cap.
  rgba(cr, b.c)
  cairo_new_sub_path(cr)
  cairo_arc(cr, cx, cy, r * 0.055, 0, 2 * math.pi)
  cairo_fill(cr)
  rgba(cr, b.ac)
  cairo_new_sub_path(cr)
  cairo_arc(cr, cx, cy, r * 0.032, 0, 2 * math.pi)
  cairo_fill(cr)

  if b.gloss then
    -- Glass over the dial: light on the top half.
    cairo_save(cr)
    cairo_new_sub_path(cr)
    cairo_arc(cr, cx, cy, r * 0.95, 0, 2 * math.pi)
    cairo_clip(cr)
    cairo_rectangle(cr, cx - r, cy - r, 2 * r, r)
    fill_with(cr, linear(0, cy - r, 0, cy, { { 0, white, 0.3 }, { 1, white, 0 } }))
    cairo_restore(cr)
  end
end

local function draw_dial(cr, b, it)
  local now = os.date('*t')
  draw_dial_at(cr, b, it, b.x + it.cx, b.y + it.cy,
    (now.hour % 12 + now.min / 60 + now.sec / 3600) * 30,
    (now.min + now.sec / 60) * 6,
    now.sec * 6,
    tostring(now.day),
    (now.hour + now.min / 60) * 15)
end

-- Calendar dial. Short names of the months and weekdays (Monday first), in
-- the locale of conky, read once.
local names
-- Capitals of the accented Latin letters (à → À…), which string.upper leaves.
local UPPER = {}
for c = 0xA0, 0xBE do
  if c ~= 0xB7 then UPPER['\195' .. string.char(c)] = '\195' .. string.char(c - 32) end
end
local function calendar_names()
  if names then return names end
  local function short(fmt, t)
    local s = os.date(fmt, os.time(t)):gsub('%.$', '')
    return (s:upper():gsub('\195[\160-\190]', UPPER))
  end
  names = { months = {}, days = {} }
  for m = 1, 12 do names.months[m] = short('%b', { year = 2024, month = m, day = 15, hour = 12 }) end
  -- 1 January 2024 was a Monday.
  for d = 1, 7 do names.days[d] = short('%a', { year = 2024, month = 1, day = d, hour = 12 }) end
  return names
end

-- Ring of `n` segments between radii r1 (outside) and r0, segment `lit` lit,
-- with its names along the ring (turned so as to stay readable).
local function calendar_ring(cr, b, cx, cy, r0, r1, list, lit)
  local n = #list
  local gap = math.deg(math.max(1.5, r1 * 0.012) / r1)
  local step = 360 / n
  local mid, size = (r0 + r1) / 2, (r1 - r0) * 0.42
  font(cr, b, size, false)
  for k = 1, n do
    local d0, d1 = (k - 1) * step + gap / 2, k * step - gap / 2
    local a0, a1 = math.rad(d0 - 90), math.rad(d1 - 90)
    cairo_new_sub_path(cr)
    cairo_arc(cr, cx, cy, r1, a0, a1)
    cairo_arc_negative(cr, cx, cy, r0, a1, a0)
    cairo_close_path(cr)
    if k == lit then
      if b.glow then
        cairo_save(cr)
        rgba(cr, b.ac, 0.25)
        cairo_set_line_width(cr, 6)
        cairo_stroke_preserve(cr)
        cairo_restore(cr)
      end
      rgba(cr, b.ac)
    else
      rgba(cr, b.lc, 0.12)
    end
    cairo_fill(cr)
    local name = list[k]
    local deg = (d0 + d1) / 2
    local w = text_width(cr, name)
    cairo_save(cr)
    cairo_translate(cr, cx, cy)
    if deg > 90 and deg < 270 then
      cairo_rotate(cr, math.rad(deg + 180))
      cairo_move_to(cr, -w / 2, mid + size * 0.35)
    else
      cairo_rotate(cr, math.rad(deg))
      cairo_move_to(cr, -w / 2, -mid + size * 0.35)
    end
    if k == lit then rgba(cr, b.c) else rgba(cr, b.lc, 0.8) end
    cairo_show_text(cr, name)
    cairo_restore(cr)
  end
end

-- Icon of a small gauge, centered on (x, y), u half its height, in the
-- current colour.
local function gauge_icon(cr, kind, x, y, u, lw)
  local function ellipse(cy, rx, ry, a0, a1)
    cairo_save(cr)
    cairo_translate(cr, x, cy)
    cairo_scale(cr, rx, ry)
    cairo_new_sub_path(cr)
    cairo_arc(cr, 0, 0, 1, a0, a1)
    cairo_restore(cr)
  end
  local function line(x0, y0, x1, y1)
    cairo_move_to(cr, x0, y0)
    cairo_line_to(cr, x1, y1)
  end
  cairo_set_line_width(cr, lw)
  if kind == 'disk' then
    local w, e = u * 0.8, u * 0.28
    local top, bottom = y - u + e, y + u - e
    ellipse(top, w, e, 0, 2 * math.pi)
    ellipse(y, w, e, 0, math.pi)
    ellipse(bottom, w, e, 0, math.pi)
    line(x - w, top, x - w, bottom)
    line(x + w, top, x + w, bottom)
    cairo_stroke(cr)
  elseif kind == 'memory' then
    cairo_rectangle(cr, x - u, y - u * 0.45, u * 2, u * 0.8)
    for _, k in ipairs({ -0.6, -0.2, 0.2, 0.6 }) do
      line(x + k * u, y + u * 0.35, x + k * u, y + u * 0.8)
    end
    cairo_stroke(cr)
  elseif kind == 'temp' then
    rounded(cr, x - u * 0.22, y - u, u * 0.44, u * 1.3, u * 0.22)
    cairo_stroke(cr)
    cairo_new_sub_path(cr)
    cairo_arc(cr, x, y + u * 0.55, u * 0.4, 0, 2 * math.pi)
    cairo_fill(cr)
  elseif kind == 'battery' then
    rounded(cr, x - u * 0.55, y - u * 0.75, u * 1.1, u * 1.6, u * 0.12)
    cairo_stroke(cr)
    cairo_rectangle(cr, x - u * 0.22, y - u, u * 0.44, u * 0.2)
    cairo_rectangle(cr, x - u * 0.32, y + u * 0.05, u * 0.64, u * 0.5)
    cairo_fill(cr)
  else
    cairo_rectangle(cr, x - u * 0.55, y - u * 0.55, u * 1.1, u * 1.1)
    for _, k in ipairs({ -0.25, 0.25 }) do
      line(x + k * u, y - u * 0.55, x + k * u, y - u * 0.9)
      line(x + k * u, y + u * 0.55, x + k * u, y + u * 0.9)
      line(x - u * 0.55, y + k * u, x - u * 0.9, y + k * u)
      line(x + u * 0.55, y + k * u, x + u * 0.9, y + k * u)
    end
    cairo_stroke(cr)
    cairo_rectangle(cr, x - u * 0.25, y - u * 0.25, u * 0.5, u * 0.5)
    cairo_fill(cr)
  end
end

local function draw_calendar_at(cr, b, it, cx, cy, now, values)
  local r = it.r
  local nm = calendar_names()
  -- Ticks of the minutes, then the markers of the minute and the second.
  rgba(cr, b.lc, 0.35)
  for m = 0, 59 do
    local long = m % 5 == 0
    radial(cr, cx, cy, m * 6, r * (long and 0.85 or 0.865), r * 0.9, math.max(0.8, r * (long and 0.008 or 0.005)))
  end
  if it.sec then
    font(cr, b, r * 0.045, true)
    for _, mk in ipairs({ { now.min, b.ac }, { now.sec, b.ac2 } }) do
      local deg = mk[1] * 6
      rgba(cr, mk[2])
      radial(cr, cx, cy, deg, r * 0.84, r * 0.92, math.max(1.5, r * 0.014))
      local s = string.format('%02d', mk[1])
      local x, y = polar(cx, cy, r * 0.96, deg)
      cairo_move_to(cr, x - text_width(cr, s) / 2, y + r * 0.016)
      cairo_show_text(cr, s)
    end
  end
  calendar_ring(cr, b, cx, cy, r * 0.71, r * 0.83, nm.months, now.month)
  calendar_ring(cr, b, cx, cy, r * 0.59, r * 0.69, nm.days, (now.wday + 5) % 7 + 1)

  -- Small gauges.
  local n = #it.gauges
  for i, gd in ipairs(it.gauges) do
    local gx, gy, gr = cx + (i - (n + 1) / 2) * r * 0.26, cy - r * 0.3, r * 0.095
    local frac = math.max(0, math.min(1, values[i] / gd.max))
    cairo_set_line_width(cr, math.max(1.5, r * 0.018))
    rgba(cr, b.ac, 0.18)
    arc(cr, gx, gy, gr, 0, 2 * math.pi)
    if frac > 0 then
      local c = level_colour(b, 100 * frac)
      if b.glow then
        cairo_set_line_width(cr, math.max(1.5, r * 0.018) + 5)
        rgba(cr, c, 0.15)
        arc(cr, gx, gy, gr, -math.pi / 2, -math.pi / 2 + 2 * math.pi * frac)
        cairo_set_line_width(cr, math.max(1.5, r * 0.018))
      end
      rgba(cr, c)
      arc(cr, gx, gy, gr, -math.pi / 2, -math.pi / 2 + 2 * math.pi * frac)
    end
    rgba(cr, b.lc)
    if it.icons then
      gauge_icon(cr, gd.icon, gx, gy - gr * 0.38, gr * 0.3, math.max(1, gr * 0.075))
    else
      font(cr, b, r * 0.032, false)
      cairo_move_to(cr, gx - text_width(cr, gd.label) / 2, gy - gr * 0.15)
      cairo_show_text(cr, gd.label)
    end
    local s = gd.shown
    font(cr, b, r * 0.046, true)
    rgba(cr, b.c)
    cairo_move_to(cr, gx - text_width(cr, s) / 2, gy + gr * 0.5)
    cairo_show_text(cr, s)
  end

  -- Time.
  local h = now.hour
  local time
  if it.h12 then
    time = string.format('%02d:%02d', (h + 11) % 12 + 1, now.min)
  else
    time = string.format('%02d:%02d', h, now.min)
  end
  font(cr, b, r * 0.2, false)
  local tw = text_width(cr, time)
  rgba(cr, b.c)
  local ty = it.hrs and cy + r * 0.07 or cy + r * 0.12
  cairo_move_to(cr, cx - tw / 2, ty)
  cairo_show_text(cr, time)
  if it.h12 then
    -- AM / PM after the time, small.
    font(cr, b, r * 0.045, true)
    rgba(cr, b.lc)
    cairo_move_to(cr, cx + tw / 2 + r * 0.015, ty)
    cairo_show_text(cr, h < 12 and 'AM' or 'PM')
  end

  -- Hours of the day: the past ones lit, the current one filling up.
  if it.hrs then
    local span, bh, bw = r * 0.62, r * 0.07, math.max(1.5, r * 0.02)
    local step = span / 12
    font(cr, b, r * 0.026, false)
    for k = 0, 23 do
      local col, row = k % 12, math.floor(k / 12)
      local x = cx - span / 2 + (col + 0.5) * step
      local y = cy + r * 0.13 + row * r * 0.15
      rounded(cr, x - bw / 2, y, bw, bh, bw / 2)
      rgba(cr, b.lc, 0.18)
      cairo_fill(cr)
      local f = k < h and 1 or (k == h and now.min / 60 or 0)
      if f > 0 then
        local fh = math.max(bw, bh * f)
        rounded(cr, x - bw / 2, y + bh - fh, bw, fh, bw / 2)
        local c, alpha = k == h and b.ac2 or b.ac, k == h and 1 or 0.85
        if it.grad then
          fill_with(cr, linear(0, y + bh, 0, y, { { 0, c, alpha }, { 1, c, 0.2 } }))
        else
          rgba(cr, c, alpha)
          cairo_fill(cr)
        end
      end
      local s = tostring(k)
      rgba(cr, b.lc, k == h and 1 or 0.6)
      cairo_move_to(cr, x - text_width(cr, s) / 2, y + bh + r * 0.04)
      cairo_show_text(cr, s)
    end
  end
end

local function draw_calendar(cr, b, it)
  local values = {}
  for i, gd in ipairs(it.gauges) do
    values[i] = number(gd.value)
    gd.shown = parse(gd.text) or ''
  end
  draw_calendar_at(cr, b, it, b.x + it.cx, b.y + it.cy, os.date('*t'), values)
end

-- Weather, from Open-Meteo. curl runs in the background and writes to a
-- cache file, read here: drawing never waits for the network.
local weather = {}

-- Single quotes for the shell.
local function sh_quote(s)
  return "'" .. s:gsub("'", "'\\''") .. "'"
end

local function url_encode(s)
  return (s:gsub('[^%w%-_%.~]', function(c) return string.format('%%%02X', c:byte()) end))
end

local function read_file(path)
  local f = io.open(path)
  if not f then return nil end
  local s = f:read('*a')
  f:close()
  return s
end

local function weather_dir()
  local cache = os.getenv('XDG_CACHE_HOME')
  if not cache or cache == '' then cache = (os.getenv('HOME') or '/tmp') .. '/.cache' end
  return cache .. '/conky-studio/weather'
end

-- Downloads url to path in the background (the old file stays until the new one is complete).
local function fetch(url, path)
  local dir = weather_dir()
  os.execute('mkdir -p ' .. sh_quote(dir) .. ' && (curl -sf --max-time 20 ' .. sh_quote(url) ..
    ' -o ' .. sh_quote(path .. '.part') .. ' && mv -f ' .. sh_quote(path .. '.part') .. ' ' ..
    sh_quote(path) .. ') >/dev/null 2>&1 &')
end

local function weather_kind(code)
  if code == 0 then return 'clear'
  elseif code == 1 or code == 2 then return 'partly'
  elseif code == 3 then return 'cloudy'
  elseif code == 45 or code == 48 then return 'fog'
  elseif code >= 51 and code <= 57 then return 'drizzle'
  elseif (code >= 61 and code <= 67) or (code >= 80 and code <= 82) then return 'rain'
  elseif (code >= 71 and code <= 77) or code == 85 or code == 86 then return 'snow'
  elseif code >= 95 and code <= 99 then return 'storm'
  end
  return 'cloudy'
end

local function numbers(json)
  local t = {}
  for n in (json or ''):gmatch('%-?[%d%.]+') do t[#t + 1] = tonumber(n) end
  return t
end

-- Weather of a place: { temp, feels, hum, wind, kind, day, days = { { t, kind, max, min } } }
-- or nil while there is none.
local function weather_of(place, imperial)
  local key = url_encode(place:lower()) .. (imperial and '_f' or '_c')
  local w = weather[key]
  if not w then
    w = { read = -100, tried = -1000 }
    weather[key] = w
  end
  local now = os.time()
  if now - w.read < 30 then return w.data end
  w.read = now
  local dir = weather_dir()
  -- Coordinates: given, or found once by the geocoding service.
  local lat, lon = place:match('^%s*(%-?%d+%.?%d*)%s*,%s*(%-?%d+%.?%d*)%s*$')
  if not lat then
    local geo_file = dir .. '/' .. url_encode(place:lower()) .. '.geo.json'
    local geo = read_file(geo_file)
    lat = geo and geo:match('"latitude":%s*(%-?[%d%.]+)')
    lon = geo and geo:match('"longitude":%s*(%-?[%d%.]+)')
    if not lat then
      if now - w.tried > 300 then
        w.tried = now
        fetch('https://geocoding-api.open-meteo.com/v1/search?count=1&format=json&name=' ..
          url_encode(place), geo_file)
      end
      return nil
    end
  end
  local file = dir .. '/' .. key .. '.json'
  local json = read_file(file)
  local data
  if json then
    local cur = json:match('"current":%s*(%b{})')
    local daily = json:match('"daily":%s*(%b{})')
    if cur then
      local function num(k) return tonumber(cur:match('"' .. k .. '":%s*(%-?[%d%.]+)')) end
      data = {
        at = num('time'),
        temp = num('temperature_2m'), feels = num('apparent_temperature'),
        hum = num('relative_humidity_2m'), wind = num('wind_speed_10m'),
        kind = weather_kind(num('weather_code') or 3), day = num('is_day') ~= 0,
        days = {},
      }
      if daily then
        local codes = numbers(daily:match('"weather_code":%s*(%b[])'))
        local maxs = numbers(daily:match('"temperature_2m_max":%s*(%b[])'))
        local mins = numbers(daily:match('"temperature_2m_min":%s*(%b[])'))
        -- Midnight of each day where the place is: its midday stays on the
        -- same date here, whatever the time zones.
        for k, t in ipairs(numbers(daily:match('"time":%s*(%b[])'))) do
          data.days[k] = { t = t + 43200, kind = weather_kind(codes[k] or 3), max = maxs[k], min = mins[k] }
        end
      end
    end
  end
  -- New data every 30 minutes; after a failure, a new try every 5 minutes.
  local stale = not data or not data.at or now - data.at > 1800
  if stale and now - w.tried > 300 then
    w.tried = now
    fetch('https://api.open-meteo.com/v1/forecast?latitude=' .. lat .. '&longitude=' .. lon ..
      '&current=temperature_2m,relative_humidity_2m,apparent_temperature,is_day,weather_code,wind_speed_10m' ..
      '&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&timeformat=unixtime&forecast_days=8' ..
      (imperial and '&temperature_unit=fahrenheit&wind_speed_unit=mph' or ''), file)
  end
  if data and not data.temp then data = nil end
  w.data = data
  return data
end

-- Weather icons, drawn in a square of side `sz` at (x, y).
local function cloud_path(cr, cx, cy, w)
  cairo_new_sub_path(cr)
  cairo_arc(cr, cx - 0.25 * w, cy + 0.05 * w, 0.2 * w, 0, 2 * math.pi)
  cairo_new_sub_path(cr)
  cairo_arc(cr, cx + 0.02 * w, cy - 0.08 * w, 0.28 * w, 0, 2 * math.pi)
  cairo_new_sub_path(cr)
  cairo_arc(cr, cx + 0.28 * w, cy + 0.07 * w, 0.18 * w, 0, 2 * math.pi)
  cairo_rectangle(cr, cx - 0.25 * w, cy, 0.53 * w, 0.25 * w)
end

local function sun(cr, b, cx, cy, r)
  rgba(cr, b.ac2)
  cairo_set_line_cap(cr, CAIRO_LINE_CAP_ROUND)
  for k = 0, 7 do
    radial(cr, cx, cy, k * 45, r * 1.4, r * 1.8, math.max(1, r * 0.22))
  end
  cairo_set_line_cap(cr, CAIRO_LINE_CAP_BUTT)
  cairo_new_sub_path(cr)
  cairo_arc(cr, cx, cy, r, 0, 2 * math.pi)
  cairo_fill(cr)
end

local function moon(cr, b, cx, cy, r)
  cairo_push_group(cr)
  rgba(cr, b.ac2)
  cairo_new_sub_path(cr)
  cairo_arc(cr, cx, cy, r, 0, 2 * math.pi)
  cairo_fill(cr)
  cairo_set_operator(cr, CAIRO_OPERATOR_CLEAR)
  cairo_new_sub_path(cr)
  cairo_arc(cr, cx + r * 0.55, cy - r * 0.35, r * 0.85, 0, 2 * math.pi)
  cairo_fill(cr)
  cairo_set_operator(cr, CAIRO_OPERATOR_OVER)
  cairo_pop_group_to_source(cr)
  cairo_paint(cr)
end

local function weather_icon(cr, b, kind, day, x, y, sz)
  if kind == 'clear' then
    if day then sun(cr, b, x + sz / 2, y + sz / 2, sz * 0.2) else moon(cr, b, x + sz / 2, y + sz / 2, sz * 0.32) end
    return
  end
  if kind == 'partly' then
    if day then sun(cr, b, x + sz * 0.64, y + sz * 0.36, sz * 0.14) else moon(cr, b, x + sz * 0.64, y + sz * 0.34, sz * 0.22) end
    cloud_path(cr, x + sz * 0.44, y + sz * 0.56, sz * 0.72)
    rgba(cr, b.c, 0.95)
    cairo_fill(cr)
    return
  end
  if kind == 'cloudy' then
    cloud_path(cr, x + sz * 0.62, y + sz * 0.38, sz * 0.55)
    rgba(cr, b.lc, 0.7)
    cairo_fill(cr)
    cloud_path(cr, x + sz * 0.44, y + sz * 0.52, sz * 0.8)
    rgba(cr, b.c, 0.95)
    cairo_fill(cr)
    return
  end
  local cy = kind == 'fog' and 0.34 or 0.4
  if kind == 'wait' then
    cloud_path(cr, x + sz * 0.5, y + sz * 0.45, sz * 0.85)
    rgba(cr, b.lc, 0.3)
    cairo_fill(cr)
    return
  end
  cloud_path(cr, x + sz * 0.5, y + sz * cy, sz * 0.85)
  rgba(cr, b.c, 0.95)
  cairo_fill(cr)
  local lw = math.max(1.2, sz * 0.055)
  cairo_set_line_cap(cr, CAIRO_LINE_CAP_ROUND)
  cairo_set_line_width(cr, lw)
  if kind == 'rain' or kind == 'drizzle' then
    rgba(cr, b.ac)
    local len = kind == 'rain' and 0.2 or 0.07
    for k = 0, 2 do
      local px = x + sz * (0.3 + k * 0.2)
      cairo_move_to(cr, px, y + sz * 0.7)
      cairo_line_to(cr, px - sz * len * 0.4, y + sz * (0.7 + len))
      cairo_stroke(cr)
    end
  elseif kind == 'snow' then
    rgba(cr, b.c)
    for k = 0, 2 do
      local px, py = x + sz * (0.3 + k * 0.2), y + sz * (k == 1 and 0.86 or 0.76)
      cairo_new_sub_path(cr)
      cairo_arc(cr, px, py, sz * 0.045, 0, 2 * math.pi)
      cairo_fill(cr)
    end
  elseif kind == 'storm' then
    rgba(cr, b.ac2)
    cairo_move_to(cr, x + sz * 0.54, y + sz * 0.6)
    cairo_line_to(cr, x + sz * 0.38, y + sz * 0.8)
    cairo_line_to(cr, x + sz * 0.5, y + sz * 0.8)
    cairo_line_to(cr, x + sz * 0.42, y + sz * 0.98)
    cairo_line_to(cr, x + sz * 0.66, y + sz * 0.72)
    cairo_line_to(cr, x + sz * 0.53, y + sz * 0.72)
    cairo_line_to(cr, x + sz * 0.62, y + sz * 0.6)
    cairo_close_path(cr)
    cairo_fill(cr)
  elseif kind == 'fog' then
    rgba(cr, b.lc, 0.8)
    for k = 0, 2 do
      local py = y + sz * (0.66 + k * 0.12)
      cairo_move_to(cr, x + sz * (0.18 + (k % 2) * 0.08), py)
      cairo_line_to(cr, x + sz * (0.82 - (k % 2) * 0.08), py)
      cairo_stroke(cr)
    end
  end
  cairo_set_line_cap(cr, CAIRO_LINE_CAP_BUTT)
end

local function deg(v) return v and string.format('%d°', math.floor(v + 0.5)) or '—' end

-- The card: place, big icon, temperature, description and details, then
-- one tile per day of forecast.
local function draw_weather_at(cr, b, it, data, dayname)
  local x, y, w, s = b.x, b.y + it.y, b.w, it.s
  if it.sp then
    font(cr, b, s * 0.95, true)
    rgba(cr, b.lc)
    cairo_move_to(cr, x, y + s)
    cairo_show_text(cr, it.place)
    y = y + it.ph
  end
  local kind = data and data.kind or 'wait'
  weather_icon(cr, b, kind, not data or data.day, x, y, it.icon)
  local tx = x + it.icon + s * 0.8
  font(cr, b, it.icon * 0.5, false)
  rgba(cr, b.c)
  local temp = data and deg(data.temp) or '—°'
  cairo_move_to(cr, tx, y + it.icon * 0.52)
  cairo_show_text(cr, temp)
  font(cr, b, s, false)
  rgba(cr, b.c, 0.9)
  cairo_move_to(cr, tx, y + it.icon * 0.52 + s * 1.5)
  cairo_show_text(cr, it.names[kind] or '')
  if data then
    -- Details: highest / lowest of the day, humidity (drop), wind (lines).
    local dy, ds = y + it.icon * 0.52 + s * 2.8, s * 0.85
    local px = tx
    local function piece(str, c, alpha, bold)
      font(cr, b, ds, bold)
      rgba(cr, c, alpha)
      cairo_move_to(cr, px, dy)
      cairo_show_text(cr, str)
      px = px + text_width(cr, str)
    end
    local today = data.days[1]
    if today then
      piece(deg(today.max), b.c, 1, true)
      piece(' / ' .. deg(today.min), b.lc, 1, false)
      px = px + ds
    end
    local h = ds * 0.9
    rgba(cr, b.ac)
    cairo_move_to(cr, px + h * 0.35, dy - h)
    cairo_curve_to(cr, px + h * 0.8, dy - h * 0.5, px + h * 0.75, dy, px + h * 0.35, dy)
    cairo_curve_to(cr, px - h * 0.05, dy, px - h * 0.1, dy - h * 0.5, px + h * 0.35, dy - h)
    cairo_fill(cr)
    px = px + h * 0.9
    piece(string.format('%d%%', math.floor((data.hum or 0) + 0.5)), b.lc, 1, false)
    px = px + ds
    rgba(cr, b.lc)
    cairo_set_line_cap(cr, CAIRO_LINE_CAP_ROUND)
    cairo_set_line_width(cr, math.max(1, h * 0.14))
    for k, len in ipairs({ 0.75, 1, 0.55 }) do
      local ly = dy - h + (k - 0.5) * h / 3
      cairo_move_to(cr, px, ly)
      cairo_line_to(cr, px + h * len, ly)
      cairo_stroke(cr)
    end
    cairo_set_line_cap(cr, CAIRO_LINE_CAP_BUTT)
    px = px + h * 1.3
    piece(string.format('%d %s', math.floor((data.wind or 0) + 0.5), it.imp and 'mph' or 'km/h'), b.lc, 1, false)
  end
  if it.days < 1 then return end
  y = y + it.icon + s * 0.8
  local n = it.days
  local gap = s * 0.4
  local tw = (w - gap * (n - 1)) / n
  local th = s * 2.7 + it.di
  for k = 1, n do
    local d = data and data.days[k + 1]
    local tx0 = x + (k - 1) * (tw + gap)
    rounded(cr, tx0, y, tw, th, math.min(10, s * 0.7))
    rgba(cr, b.lc, 0.08)
    cairo_fill(cr)
    local cx = tx0 + tw / 2
    local name = d and dayname(d.t) or '—'
    font(cr, b, s * 0.8, true)
    rgba(cr, b.lc)
    cairo_move_to(cr, cx - text_width(cr, name) / 2, y + s * 1.1)
    cairo_show_text(cr, name)
    weather_icon(cr, b, d and d.kind or 'wait', true, cx - it.di / 2, y + s * 1.35, it.di)
    local hi, lo = d and deg(d.max) or '', d and deg(d.min) or ''
    font(cr, b, s * 0.85, true)
    local hw = text_width(cr, hi)
    font(cr, b, s * 0.85, false)
    local lw = text_width(cr, lo)
    local sx = cx - (hw + lw + s * 0.4) / 2
    font(cr, b, s * 0.85, true)
    rgba(cr, b.c)
    cairo_move_to(cr, sx, y + th - s * 0.55)
    cairo_show_text(cr, hi)
    font(cr, b, s * 0.85, false)
    rgba(cr, b.lc, 0.8)
    cairo_move_to(cr, sx + hw + s * 0.4, y + th - s * 0.55)
    cairo_show_text(cr, lo)
  end
end

local function draw_weather(cr, b, it)
  local data = it.place ~= '' and weather_of(it.place, it.imp) or nil
  draw_weather_at(cr, b, it, data, function(t)
    return (os.date('%a', t):gsub('%.$', ''))
  end)
end

-- Mounted disks, read from df every 5 s (crates/core/src/blocks/drives.rs has
-- the same rules): an external drive appears as soon as it is mounted.
local drive_list, drives_at = {}, -100
local skipped = { '/boot', '/efi', '/snap/', '/var/lib/' }

local function drives()
  local now = os.time()
  if now - drives_at < 5 then return drive_list end
  drives_at = now
  local list, seen = {}, {}
  local f = io.popen('LC_ALL=C timeout 2 df -P -k -l 2>/dev/null')
  if f then
    for line in f:lines() do
      local dev, size, used, pct, mount =
        line:match('^(%S+)%s+(%d+)%s+(%d+)%s+%d+%s+(%d+)%%%s*(.-)%s*$')
      if dev then
        mount = mount:gsub('\\040', ' ')
        local ok = dev:find('^/dev/') and not dev:find('^/dev/loop') and not dev:find('^/dev/zram')
          and tonumber(size) > 0 and not seen[dev]
        for _, s in ipairs(skipped) do
          if mount:sub(1, #s) == s then ok = false end
        end
        if ok then
          seen[dev] = true
          local ext = false
          for _, s in ipairs({ '/run/media/', '/media/', '/mnt/' }) do
            if mount:sub(1, #s) == s then ext = true end
          end
          list[#list + 1] = { mount = mount, used = tonumber(used), size = tonumber(size),
            pct = tonumber(pct), ext = ext }
        end
      end
    end
    f:close()
  end
  drive_list = list
  return list
end

local units = { 'KiB', 'MiB', 'GiB', 'TiB', 'PiB' }

-- Size in KiB, written as conky does: "500GiB", "7.5GiB".
local function size_text(kib)
  local v, u = kib, 1
  while v >= 1024 and u < #units do
    v, u = v / 1024, u + 1
  end
  if v < 10 then
    local t = math.floor(v * 10 + 0.5)
    return string.format('%d.%d%s', math.floor(t / 10), t % 10, units[u])
  end
  return string.format('%d%s', math.floor(v + 0.5), units[u])
end

local function draw_drives(cr, b, it)
  local shown = {}
  for _, d in ipairs(drives()) do
    if (d.ext or not it.ext) and #shown < it.rows then shown[#shown + 1] = d end
  end
  if #shown == 0 then
    draw_text(cr, b, { y = it.y + it.s, s = it.s, bold = false, label = it.none, value = '', raw = true })
    return
  end
  for i, d in ipairs(shown) do
    local top = it.y + (i - 1) * it.rh
    local name = d.mount:gsub('/+$', ''):match('([^/]+)$') or it.sys
    local tb = b
    if it.mark and d.ext then
      -- Dot of the accent colour, the name after it.
      local shift = math.floor(it.s * 0.7 + 0.5)
      rgba(cr, b.ac)
      cairo_arc(cr, b.x + it.s * 0.25, b.y + top + it.s * 0.65, it.s * 0.22, 0, 2 * math.pi)
      cairo_fill(cr)
      tb = setmetatable({ x = b.x + shift, w = b.w - shift }, { __index = b })
    end
    draw_text(cr, tb, { y = top + it.s, s = it.s, bold = false, label = name, raw = true,
      value = size_text(d.used) .. ' / ' .. size_text(d.size), an = 0 })
    if it.bars then
      draw_bar(cr, b, { y = top + it.s * 1.55, h = it.bh, pct = d.pct })
    end
  end
end

local draw = { drives = draw_drives, text = draw_text, bar = draw_bar, graph = draw_graph, rule = draw_rule, ring = draw_ring, image = draw_image, dial = draw_dial, calendar = draw_calendar, weather = draw_weather }

-- Drawing function of a theme ("ring_stats" or "conky_ring_stats").
local function call_hook(name)
  local f = _G['conky_' .. name:gsub('^conky_', '')]
  if f then pcall(f) end
end

function conky_studio_layout()
  -- Hook already defined by the theme: it keeps being called.
  if L.previous then call_hook(L.previous) end
  if conky_window == nil then return end
  -- On X11, a new surface for each drawing (freed below): the one conky ≥ 1.22
  -- provides is not renewed when the window manager resizes the window, and
  -- nothing would show any more.
  local cs, own
  if cairo_xlib_surface_create and conky_window.display then
    cs, own = cairo_xlib_surface_create(conky_window.display, conky_window.drawable,
      conky_window.visual, conky_window.width, conky_window.height), true
  elseif conky_surface then
    cs = conky_surface()
  end
  if not cs then return end
  for _, p in ipairs(L.panels) do
    if p.fx == 'frosted' then read_glass() break end
  end
  local cr = cairo_create(cs)
  if L.under then
    -- The theme's own Lua drawing goes over the backgrounds and images, and
    -- under the rest.
    for _, p in ipairs(L.panels) do
      draw_panel(cr, p)
      for _, b in ipairs(p.blocks) do
        for _, it in ipairs(b.items) do
          if it.t == 'image' then draw_image(cr, b, it) end
        end
      end
    end
    -- It draws on its own surface: ours is flushed first.
    cairo_surface_flush(cs)
    call_hook(L.under)
    cairo_surface_mark_dirty(cs)
  end
  -- In the order of the layers: a block covers those before it.
  for _, p in ipairs(L.panels) do
    if not L.under then draw_panel(cr, p) end
    for _, b in ipairs(p.blocks) do
      for _, it in ipairs(b.items) do
        if it.t == 'image' then
          if not L.under then draw_image(cr, b, it) end
        elseif draw[it.t] then
          draw[it.t](cr, b, it)
        end
      end
    end
  end
  cairo_destroy(cr)
  if own then cairo_surface_destroy(cs) end
end

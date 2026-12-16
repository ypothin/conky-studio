-- Draws the layout made with conky-studio (function called by
-- lua_draw_hook_post). The table L, above, describes each block (frame) and
-- its elements, in absolute coordinates in the widget window.
-- The editor preview mirrors it in Rust (crates/gui/src/layout_view/render.rs):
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
  local label = it.label
  if label:find('${', 1, true) then label = parse(label) or '' end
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
    local v = parse(it.value) or ''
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
  local pct = math.max(0, math.min(100, number(it.value)))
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

local function draw_panel(cr, p)
  if p.bg[4] > 0 then
    rounded(cr, p.x, p.y, p.w, p.h, p.r)
    rgba(cr, p.bg)
    cairo_fill(cr)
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

local function draw_dial_at(cr, b, it, cx, cy, hour, minute, second, day)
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
    tostring(now.day))
end

local draw = { text = draw_text, bar = draw_bar, graph = draw_graph, rule = draw_rule, ring = draw_ring, image = draw_image, dial = draw_dial }

-- Drawing function of a theme ("ring_stats" or "conky_ring_stats").
local function call_hook(name)
  local f = _G['conky_' .. name:gsub('^conky_', '')]
  if f then pcall(f) end
end

function conky_studio_layout()
  -- Hook already defined by the theme: it keeps being called.
  if L.previous then call_hook(L.previous) end
  if conky_window == nil then return end
  -- conky ≥ 1.22 provides its surface; before that, create it (and free it).
  local cs, own
  if conky_surface then
    cs = conky_surface()
  else
    cs, own = cairo_xlib_surface_create(conky_window.display, conky_window.drawable,
      conky_window.visual, conky_window.width, conky_window.height), true
  end
  if not cs then return end
  local cr = cairo_create(cs)
  -- Backgrounds and images first, then the theme's Lua drawing, then the rest.
  for _, p in ipairs(L.panels) do
    draw_panel(cr, p)
    for _, b in ipairs(p.blocks) do
      for _, it in ipairs(b.items) do
        if it.t == 'image' then draw_image(cr, b, it) end
      end
    end
  end
  if L.under then
    -- The theme draws on its own surface: ours is flushed first.
    cairo_surface_flush(cs)
    call_hook(L.under)
    cairo_surface_mark_dirty(cs)
  end
  for _, p in ipairs(L.panels) do
    for _, b in ipairs(p.blocks) do
      for _, it in ipairs(b.items) do
        local f = it.t ~= 'image' and draw[it.t]
        if f then f(cr, b, it) end
      end
    end
  end
  cairo_destroy(cr)
  if own then cairo_surface_destroy(cs) end
end

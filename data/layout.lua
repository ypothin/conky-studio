-- Rendu de la disposition faite avec conky-studio (fonction appelée par
-- lua_draw_hook_post). La table L, au-dessus, décrit chaque bloc (cadre) et
-- ses éléments, en coordonnées absolues dans la fenêtre du widget.

require 'cairo'
pcall(require, 'cairo_xlib')

local history = {}

local function rgba(cr, c, alpha)
  cairo_set_source_rgba(cr, c[1], c[2], c[3], c[4] * (alpha or 1))
end

-- Valeur numérique d'une expression conky (« 12 », « 3,4 »…).
local function number(expr)
  local s = (conky_parse(expr) or ''):gsub(',', '.')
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
  if label:find('${', 1, true) then label = conky_parse(label) or '' end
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
    font(cr, b, it.s, false)
    local v = conky_parse(it.value) or ''
    local vx = x
    if label ~= '' then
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

local function draw_bar(cr, b, it)
  local v = math.max(0, math.min(100, number(it.value)))
  local x, y = b.x, b.y + it.y
  rgba(cr, b.ac, 0.25)
  cairo_rectangle(cr, x, y, b.w, it.h)
  cairo_fill(cr)
  rgba(cr, b.ac)
  cairo_rectangle(cr, x, y, b.w * v / 100, it.h)
  cairo_fill(cr)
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
  local x, y = b.x, b.y + it.y
  local step = b.w / (n - 1)
  local x0 = x + b.w - (#h - 1) * step
  local function path()
    for i, v in ipairs(h) do
      local px, py = x0 + (i - 1) * step, y + it.h - it.h * math.min(v, max) / max
      if i == 1 then cairo_move_to(cr, px, py) else cairo_line_to(cr, px, py) end
    end
  end
  rgba(cr, b.ac, 0.15)
  cairo_rectangle(cr, x, y, b.w, it.h)
  cairo_fill(cr)
  if #h >= 2 then
    path()
    cairo_line_to(cr, x + b.w, y + it.h)
    cairo_line_to(cr, x0, y + it.h)
    cairo_close_path(cr)
    rgba(cr, b.ac, 0.4)
    cairo_fill(cr)
    path()
    rgba(cr, b.ac)
    cairo_set_line_width(cr, 1.5)
    cairo_stroke(cr)
  end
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

local function draw_panel(cr, p)
  if p.bg[4] > 0 then
    rounded(cr, p.x, p.y, p.w, p.h, p.r)
    rgba(cr, p.bg)
    cairo_fill(cr)
  end
  if p.bw > 0 and p.bc[4] > 0 then
    rounded(cr, p.x + p.bw / 2, p.y + p.bw / 2, p.w - p.bw, p.h - p.bw, p.r)
    rgba(cr, p.bc)
    cairo_set_line_width(cr, p.bw)
    cairo_stroke(cr)
  end
end

local draw = { text = draw_text, bar = draw_bar, graph = draw_graph, rule = draw_rule }

function conky_studio_layout()
  -- Hook déjà défini par le thème : il continue d'être appelé.
  if L.previous then
    local name = L.previous:gsub('^conky_', '')
    local f = _G['conky_' .. name]
    if f then pcall(f) end
  end
  if conky_window == nil then return end
  -- conky ≥ 1.22 fournit sa surface ; avant, on la crée (et on la libère).
  local cs, own
  if conky_surface then
    cs = conky_surface()
  else
    cs, own = cairo_xlib_surface_create(conky_window.display, conky_window.drawable,
      conky_window.visual, conky_window.width, conky_window.height), true
  end
  if not cs then return end
  local cr = cairo_create(cs)
  for _, p in ipairs(L.panels) do
    draw_panel(cr, p)
    for _, b in ipairs(p.blocks) do
      for _, it in ipairs(b.items) do
        local f = draw[it.t]
        if f then f(cr, b, it) end
      end
    end
  end
  cairo_destroy(cr)
  if own then cairo_surface_destroy(cs) end
end

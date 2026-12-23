//! conky and the editor must draw the same thing: these tests run the real
//! `data/layout.lua` in an embedded Lua, with the cairo functions that conky
//! provides, and compare its image with the one of `render`, pixel by pixel.
//!
//! Every choice of every element of the catalog is tried, so a new element or
//! style is covered as soon as it exists. A function missing below fails with
//! "attempt to call a nil value (global 'cairo_…')": add it to `bind_cairo`.

use super::*;
use conky_studio_core::geometry::Rect;
use conky_studio_core::glass::{self, Shot};
use conky_studio_core::looks;
use gtk::gdk_pixbuf::Pixbuf;
use mlua::{AnyUserData, Lua, Table, UserData};
use std::collections::HashMap;
use std::path::Path;

struct Cr(Context);
struct Surface(cairo::ImageSurface);
struct Pattern(cairo::Gradient);
/// Source of a context, for `cairo_pattern_set_extend`.
struct Source(Context);

impl UserData for Cr {}
impl UserData for Surface {}
impl UserData for Pattern {}
impl UserData for Source {}

type Frame = Rc<RefCell<cairo::ImageSurface>>;

/// The moment, files and commands of the preview: Saturday 12 December 2026,
/// 10:09:36, sample weather, no network and no command.
const WORLD: &str = r#"
local real = { time = os.time, date = os.date, open = io.open, getenv = os.getenv }
local now = real.time({ year = 2026, month = 12, day = 12, hour = 10, min = 9, sec = 36 })
local midnight = real.time({ year = 2026, month = 12, day = 12, hour = 0 })
os.time = function(t) return t and real.time(t) or now end
os.date = function(f, t) return real.date(f, t or now) end
os.execute = function(c) error('command: ' .. c) end
io.popen = function(c)
  if c == DF_COMMAND then return { lines = function() return DF:gmatch('[^\n]+') end, close = function() end } end
  error('command: ' .. c)
end
os.getenv = function(n)
  if n == 'XDG_CACHE_HOME' then return '/cache' end
  if n == 'CONKY_STUDIO_GLASS' then return GLASS end
  return real.getenv(n)
end
local function text(s) return { read = function() return s end, close = function() end } end
io.open = function(path)
  if path == '/proc/net/route' then return nil end
  if path:match('%.geo%.json$') then return text('{"latitude": 48.85, "longitude": 2.35}') end
  if path:match('^/cache/.*%.json$') then
    local days = {}
    for k = 0, 7 do days[#days + 1] = string.format('%d', midnight + k * 86400) end
    return text('{"current": {"time": ' .. string.format('%d', now) .. ', "temperature_2m": 18.0,' ..
      '"apparent_temperature": 17.0, "relative_humidity_2m": 64, "wind_speed_10m": 12.0,' ..
      '"weather_code": ' .. CODES[1] .. ', "is_day": 1}, "daily": {"time": [' .. table.concat(days, ',') ..
      '], "weather_code": [' .. table.concat(CODES, ',') .. '], "temperature_2m_max": [' ..
      table.concat(MAX, ',') .. '], "temperature_2m_min": [' .. table.concat(MIN, ',') .. ']}}')
  end
  return real.open(path)
end
package.loaded.cairo = true
tolua = { takeownership = function() end }
cairo_text_extents_t = { create = function() return {} end }
"#;

fn bind_cairo(lua: &Lua) -> mlua::Result<()> {
    let g = lua.globals();
    // cairo_name(cr, numbers…)
    macro_rules! draw {
        ($($name:literal => |$cr:ident $(, $arg:ident: $ty:ty)*| $body:expr;)*) => {$(
            g.set($name, lua.create_function(|_, (cr $(, $arg)*,): (AnyUserData, $($ty,)*)| {
                let cr = cr.borrow::<Cr>()?;
                let $cr = &cr.0;
                let _ = $body;
                Ok(())
            })?)?;
        )*};
    }
    draw! {
        "cairo_arc" => |cr, x: f64, y: f64, r: f64, a: f64, b: f64| cr.arc(x, y, r, a, b);
        "cairo_arc_negative" => |cr, x: f64, y: f64, r: f64, a: f64, b: f64| cr.arc_negative(x, y, r, a, b);
        "cairo_clip" => |cr| cr.clip();
        "cairo_close_path" => |cr| cr.close_path();
        "cairo_curve_to" => |cr, a: f64, b: f64, c: f64, d: f64, e: f64, f: f64| cr.curve_to(a, b, c, d, e, f);
        "cairo_fill" => |cr| cr.fill();
        "cairo_fill_preserve" => |cr| cr.fill_preserve();
        "cairo_line_to" => |cr, x: f64, y: f64| cr.line_to(x, y);
        "cairo_move_to" => |cr, x: f64, y: f64| cr.move_to(x, y);
        "cairo_new_sub_path" => |cr| cr.new_sub_path();
        "cairo_paint" => |cr| cr.paint();
        "cairo_pop_group_to_source" => |cr| cr.pop_group_to_source();
        "cairo_push_group" => |cr| cr.push_group();
        "cairo_rectangle" => |cr, x: f64, y: f64, w: f64, h: f64| cr.rectangle(x, y, w, h);
        "cairo_restore" => |cr| cr.restore();
        "cairo_rotate" => |cr, a: f64| cr.rotate(a);
        "cairo_save" => |cr| cr.save();
        "cairo_scale" => |cr, x: f64, y: f64| cr.scale(x, y);
        "cairo_set_fill_rule" => |cr, even_odd: bool| cr.set_fill_rule(
            if even_odd { cairo::FillRule::EvenOdd } else { cairo::FillRule::Winding });
        "cairo_set_font_size" => |cr, s: f64| cr.set_font_size(s);
        "cairo_set_line_cap" => |cr, round: bool| cr.set_line_cap(
            if round { LineCap::Round } else { LineCap::Butt });
        "cairo_set_line_width" => |cr, w: f64| cr.set_line_width(w);
        "cairo_set_operator" => |cr, clear: bool| cr.set_operator(
            if clear { cairo::Operator::Clear } else { cairo::Operator::Over });
        "cairo_set_source_rgba" => |cr, r: f64, g: f64, b: f64, a: f64| cr.set_source_rgba(r, g, b, a);
        "cairo_show_text" => |cr, s: String| cr.show_text(&s);
        "cairo_stroke" => |cr| cr.stroke();
        "cairo_stroke_preserve" => |cr| cr.stroke_preserve();
        "cairo_translate" => |cr, x: f64, y: f64| cr.translate(x, y);
        "cairo_select_font_face" => |cr, family: String, _slant: bool, bold: bool| cr.select_font_face(
            &family, FontSlant::Normal, if bold { FontWeight::Bold } else { FontWeight::Normal });
        "cairo_set_source" => |cr, p: AnyUserData| cr.set_source(&p.borrow::<Pattern>()?.0);
        "cairo_set_source_surface" => |cr, s: AnyUserData, x: f64, y: f64|
            cr.set_source_surface(&s.borrow::<Surface>()?.0, x, y);
        "cairo_text_extents" => |cr, s: String, ext: Table|
            ext.set("x_advance", cr.text_extents(&s).map_or(0.0, |e| e.x_advance()))?;
    }
    // The two values used of each constant.
    for (name, on) in [
        ("FILL_RULE_EVEN_ODD", true),
        ("FILL_RULE_WINDING", false),
        ("FONT_SLANT_NORMAL", false),
        ("FONT_WEIGHT_BOLD", true),
        ("FONT_WEIGHT_NORMAL", false),
        ("LINE_CAP_ROUND", true),
        ("LINE_CAP_BUTT", false),
        ("OPERATOR_CLEAR", true),
        ("OPERATOR_OVER", false),
        ("EXTEND_PAD", true),
        ("STATUS_SUCCESS", true),
    ] {
        g.set(format!("CAIRO_{name}"), on)?;
    }
    let cr_of = |cr: &AnyUserData| cr.borrow::<Cr>().map(|cr| cr.0.clone());
    g.set(
        "cairo_get_line_width",
        lua.create_function(move |_, cr: AnyUserData| Ok(cr_of(&cr)?.line_width()))?,
    )?;
    g.set(
        "cairo_get_source",
        lua.create_function(move |_, cr: AnyUserData| Ok(Source(cr_of(&cr)?)))?,
    )?;
    g.set(
        "cairo_pattern_set_extend",
        lua.create_function(|_, (s, _pad): (AnyUserData, bool)| {
            s.borrow::<Source>()?.0.source().set_extend(cairo::Extend::Pad);
            Ok(())
        })?,
    )?;
    g.set(
        "cairo_pattern_create_linear",
        lua.create_function(|_, (a, b, c, d)| Ok(Pattern((*cairo::LinearGradient::new(a, b, c, d)).clone())))?,
    )?;
    g.set(
        "cairo_pattern_create_radial",
        lua.create_function(|_, (a, b, c, d, e, f)| {
            Ok(Pattern((*cairo::RadialGradient::new(a, b, c, d, e, f)).clone()))
        })?,
    )?;
    g.set(
        "cairo_pattern_add_color_stop_rgba",
        lua.create_function(|_, (p, at, r, g, b, a): (AnyUserData, f64, f64, f64, f64, f64)| {
            p.borrow::<Pattern>()?.0.add_color_stop_rgba(at, r, g, b, a);
            Ok(())
        })?,
    )?;
    g.set(
        "cairo_image_surface_create_from_png",
        lua.create_function(|_, path: String| {
            let pixbuf = Pixbuf::from_file(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
            let s = blank(pixbuf.width(), pixbuf.height());
            let cr = Context::new(&s).unwrap();
            cr.set_source_pixbuf(&pixbuf, 0.0, 0.0);
            cr.paint().unwrap();
            Ok(Surface(s))
        })?,
    )?;
    g.set(
        "cairo_surface_status",
        lua.create_function(|_, _: AnyUserData| Ok(true))?,
    )?;
    g.set(
        "cairo_image_surface_get_width",
        lua.create_function(|_, s: AnyUserData| Ok(s.borrow::<Surface>()?.0.width()))?,
    )?;
    g.set(
        "cairo_image_surface_get_height",
        lua.create_function(|_, s: AnyUserData| Ok(s.borrow::<Surface>()?.0.height()))?,
    )?;
    g.set(
        "cairo_create",
        lua.create_function(|_, s: AnyUserData| Ok(Cr(Context::new(&s.borrow::<Surface>()?.0).unwrap())))?,
    )?;
    // Freed by Rust.
    for name in [
        "cairo_destroy",
        "cairo_surface_destroy",
        "cairo_pattern_destroy",
        "cairo_surface_flush",
    ] {
        g.set(name, lua.create_function(|_, _: AnyUserData| Ok(()))?)?;
    }
    Ok(())
}

fn blank(w: i32, h: i32) -> cairo::ImageSurface {
    cairo::ImageSurface::create(cairo::Format::ARgb32, w, h).unwrap()
}

/// What conky answers to each expression of the layout: the samples of the preview.
fn samples(layout: &Layout, catalog: &[Block]) -> HashMap<String, String> {
    fn add(map: &mut HashMap<String, String>, expr: &str, sample: &str) {
        // Without any network route, the script falls back to "lo".
        let old = map.insert(expr.replace("${iface}", "lo"), sample.to_owned());
        let old = old.unwrap_or_else(|| sample.to_owned());
        assert_eq!(old, sample, "two samples for {expr}: the comparison would be wrong");
    }
    let mut map = HashMap::new();
    for e in layout.panels.iter().flat_map(|p| &p.elements) {
        let block = catalog.iter().find(|b| b.id == e.kind).unwrap();
        for d in layout::geometry(e, block).0 {
            match d {
                Drawn::Text {
                    label,
                    label_sample,
                    value,
                    sample,
                    ..
                } => {
                    add(&mut map, &value, &sample);
                    if label.contains("${") {
                        add(&mut map, &label, &label_sample);
                    }
                }
                Drawn::Bar { value, .. } => add(&mut map, &value, "60"),
                Drawn::Ring(g) => {
                    for t in &g.tracks {
                        add(&mut map, &t.value, &(t.sample * t.max).to_string());
                    }
                    add(&mut map, &g.text, &g.text_sample);
                }
                Drawn::Calendar(g) => {
                    for t in &g.gauges {
                        add(&mut map, &t.value, &(t.sample * t.max).to_string());
                        add(&mut map, &t.text, &t.text_sample);
                    }
                }
                // Graphs: one value for each frame, see `draw_lua`.
                _ => {}
            }
        }
    }
    map
}

/// Numbers of points and expressions of the graphs.
fn graphs(layout: &Layout, catalog: &[Block]) -> HashMap<String, usize> {
    let mut map = HashMap::new();
    for e in layout.panels.iter().flat_map(|p| &p.elements) {
        let block = catalog.iter().find(|b| b.id == e.kind).unwrap();
        for d in layout::geometry(e, block).0 {
            if let Drawn::Graph { value, .. } = d {
                map.insert(value.replace("${iface}", "lo"), graph_points(f64::from(e.width)));
            }
        }
    }
    map
}

/// The layout as conky draws it.
fn draw_lua(layout: &Layout, catalog: &[Block], glass_state: Option<&Path>) -> Vec<u8> {
    let lua = Lua::new();
    let g = lua.globals();
    let (w, h) = (layout.width as i32, layout.height as i32);
    let frame: Frame = Rc::new(RefCell::new(blank(w, h)));
    let graphs = graphs(layout, catalog);
    let frames = graphs.values().copied().max().unwrap_or(1);
    let count = Rc::new(Cell::new(0));

    bind_cairo(&lua).unwrap();
    g.set("GLASS", glass_state.map(|p| p.to_str().unwrap().to_owned()))
        .unwrap();
    let code = |kind: &str| (0..100).find(|c| blocks::weather_kind(*c) == kind).unwrap();
    g.set("CODES", PREVIEW_DAYS.map(|d| code(d.0)).to_vec()).unwrap();
    g.set("MAX", PREVIEW_DAYS.map(|d| d.1).to_vec()).unwrap();
    g.set("MIN", PREVIEW_DAYS.map(|d| d.2).to_vec()).unwrap();
    g.set("DF_COMMAND", blocks::DF_COMMAND).unwrap();
    g.set("DF", blocks::SAMPLE_DF).unwrap();
    lua.load(WORLD).exec().unwrap();

    let map = samples(layout, catalog);
    let n = count.clone();
    let parse = move |_: &Lua, expr: String| {
        if let Some(points) = graphs.get(&expr) {
            // The last `points` frames go through the curve of the preview.
            let i = (n.get() + points).saturating_sub(frames);
            return Ok((100.0 * graph_sample(i as f64 / (points - 1) as f64)).to_string());
        }
        match map.get(&expr) {
            Some(s) => Ok(s.clone()),
            None => panic!("expression without a sample: {expr}"),
        }
    };
    g.set("conky_parse", lua.create_function(parse).unwrap()).unwrap();
    let current = frame.clone();
    g.set(
        "conky_surface",
        lua.create_function(move |_, ()| Ok(Surface(current.borrow().clone())))
            .unwrap(),
    )
    .unwrap();
    let window = lua.create_table().unwrap();
    window.set("width", w).unwrap();
    window.set("height", h).unwrap();
    g.set("conky_window", window).unwrap();

    // The preview draws its sample graphs from 0 to 100 %.
    let script = layout::render_lua(layout, catalog).replace("max = nil, id", "max = 100, id");
    lua.load(script)
        .set_name("layout.lua")
        .exec()
        .unwrap_or_else(|e| panic!("{e}"));
    let draw: mlua::Function = g.get("conky_studio_layout").unwrap();
    for i in 0..frames {
        count.set(i);
        frame.replace(blank(w, h));
        draw.call::<()>(()).unwrap_or_else(|e| panic!("{e}"));
    }
    drop((draw, g, lua));
    pixels(frame.replace(blank(1, 1)))
}

/// The layout as the editor draws it.
fn draw_rust(layout: &Layout, catalog: &[Block]) -> Vec<u8> {
    let surface = blank(layout.width as i32, layout.height as i32);
    let cr = Context::new(&surface).unwrap();
    draw_layout(&cr, layout, catalog, &Backdrop::sample(layout));
    drop(cr);
    pixels(surface)
}

fn pixels(surface: cairo::ImageSurface) -> Vec<u8> {
    surface.flush();
    surface.take_data().expect("surface still used").to_vec()
}

/// Both drawings must be the same, up to the rounding of the numbers written
/// in the script (a thousandth of a pixel or of a colour).
fn compare(what: &str, layout: &Layout, catalog: &[Block], glass_state: Option<&Path>) -> Option<String> {
    let (a, b) = (draw_lua(layout, catalog, glass_state), draw_rust(layout, catalog));
    assert_eq!(a.len(), b.len());
    assert!(b.iter().any(|v| *v > 0), "{what}: nothing drawn");
    let worst = a.iter().zip(&b).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
    let mean = a.iter().zip(&b).map(|(a, b)| f64::from(a.abs_diff(*b))).sum::<f64>() / a.len() as f64;
    if std::env::var_os("PARITY_VERBOSE").is_some() {
        println!("{what}: worst {worst}, mean {mean:.4}");
    }
    (worst > WORST || mean > MEAN).then(|| format!("{what}: worst {worst}, mean {mean:.4}"))
}

/// Largest difference allowed, out of 255, and on average. The rounding gives
/// at most 2 and 0.2.
const WORST: u8 = 6;
const MEAN: f64 = 0.3;

fn report(failures: Vec<Option<String>>) {
    let failures: Vec<String> = failures.into_iter().flatten().collect();
    assert!(
        failures.is_empty(),
        "conky and the editor draw differently:\n{}",
        failures.join("\n")
    );
}

/// A layout with one element, alone on a plain block.
fn alone(e: Placed, catalog: &[Block]) -> Layout {
    let mut panel = Panel::new("A".into(), 10, 10);
    panel.width = e.width + 20;
    panel.height = layout::element_height(&e, catalog).ceil() as u32 + 30;
    (panel.background, panel.effect) = ("#202830ff".into(), Effect::None);
    let mut l = Layout::default();
    (l.width, l.height) = (panel.width + 20, panel.height + 20);
    panel.elements.push(e);
    l.panels.push(panel);
    l
}

fn element(block: &Block) -> Placed {
    let mut e = Placed::new(block, 10, 10);
    e.style.accent2 = "#ff8800ff".into();
    if block.id == "weather" {
        e.set_value("place", OptValue::Text("Paris".into()));
    }
    e
}

#[test]
fn every_option_of_every_element() {
    let catalog = blocks::catalog();
    let png = tempfile::Builder::new().suffix(".png").tempfile().unwrap();
    let pixbuf = Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, true, 8, 40, 30).unwrap();
    pixbuf.fill(0x3366_ccaa);
    pixbuf.savev(png.path(), "png", &[]).unwrap();

    let mut failures = Vec::new();
    for block in &catalog {
        let mut base = element(block);
        if block.id == "image" {
            base.set_value("path", OptValue::Text(png.path().to_str().unwrap().into()));
        }
        failures.push(compare(block.id, &alone(base.clone(), &catalog), &catalog, None));
        for option in &block.options {
            let values: Vec<OptValue> = match &option.kind {
                // The first ones are enough for the long lists (disks, cores).
                OptKind::Choice(list) => list.iter().take(12).map(|(v, _)| OptValue::Choice(v.clone())).collect(),
                OptKind::Bool => vec![OptValue::Bool(true), OptValue::Bool(false)],
                OptKind::Number { min, max } => vec![OptValue::Number(*min), OptValue::Number((*max).min(*min + 7))],
                OptKind::Text => continue,
            };
            for value in values {
                // The same source twice: the preview shows two values for it.
                if block.id == "ring" && option.id == "inner" && value == OptValue::Choice("cpu".into()) {
                    continue;
                }
                let what = format!("{} {}={value:?}", block.id, option.id);
                let mut e = base.clone();
                e.set_value(option.id, value);
                let l = alone(e, &catalog);
                failures.push(compare(&what, &l, &catalog, None));
            }
        }
    }
    report(failures);
}

#[test]
fn every_style() {
    let catalog = blocks::catalog();
    let mut failures = Vec::new();
    let with = |id: &str, options: &[(&str, &str)]| {
        let mut e = element(catalog.iter().find(|b| b.id == id).unwrap());
        for (option, value) in options {
            e.set_value(option, OptValue::Choice((*value).into()));
        }
        e
    };
    let mut check = |what: String, e: Placed| failures.push(compare(&what, &alone(e, &catalog), &catalog, None));
    for (glow, gloss, levels) in [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (true, true, true),
    ] {
        let dress = |mut e: Placed| {
            (e.style.glow, e.style.gloss, e.style.levels) = (glow, gloss, levels);
            e.style.warn_at = 50.0;
            e
        };
        let name = format!("glow {glow} gloss {gloss} levels {levels}");
        for bar in BarStyle::ALL {
            let mut e = dress(with("memory", &[]));
            e.style.bar = bar;
            check(format!("bar {} {name}", bar.id()), e);
        }
        for graph in GraphStyle::ALL {
            let mut e = dress(with("cpu", &[("style", "graph")]));
            e.style.graph = graph;
            check(format!("graph {} {name}", graph.id()), e);
        }
        for ring in RingStyle::ALL {
            let mut e = dress(with("ring", &[]));
            e.style.ring = ring;
            check(format!("ring {} {name}", ring.id()), e);
        }
        check(format!("calendar {name}"), dress(with("calendar", &[])));
    }
    report(failures);
}

#[test]
fn every_block_effect_and_look() {
    let catalog = blocks::catalog();
    let clock = catalog.iter().find(|b| b.id == "clock").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut failures = Vec::new();
    let mut check = |what: String, l: &Layout| {
        // The sample wallpaper of the preview, given to conky as files.
        let monitor = Rect {
            x: 0,
            y: 0,
            w: l.width,
            h: l.height,
        };
        let shots: Vec<Shot> = layout::frosts(l)
            .into_iter()
            .map(|frost| {
                let path = dir.path().join(format!("{}-{}.png", frost.blur, frost.saturation));
                backdrop::sample_pixbuf(l, frost).savev(&path, "png", &[]).unwrap();
                Shot { frost, monitor, path }
            })
            .collect();
        let state = dir.path().join("state");
        std::fs::write(&state, glass::state_text((0, 0), &shots)).unwrap();
        failures.push(compare(&what, l, &catalog, Some(&state)));
    };
    for effect in Effect::ALL {
        for (shadow, gradient, border, radius) in [
            (false, false, 0.0, 0.0),
            (true, false, 1.0, 14.0),
            (true, true, 3.0, 30.0),
        ] {
            let mut l = alone(element(clock), &catalog);
            let p = &mut l.panels[0];
            (p.effect, p.effect_strength, p.shadow) = (effect, 0.8, shadow);
            (p.border, p.border_width, p.radius) = ("#40c0ffcc".into(), border, radius);
            p.background = "#20283080".into();
            if gradient {
                p.background2 = "#80204080".into();
            }
            check(format!("{effect:?} shadow {shadow} gradient {gradient}"), &l);
        }
    }
    for look in looks::looks() {
        let mut l = alone(element(clock), &catalog);
        look.apply_to_panel(&mut l.panels[0]);
        look.apply_to_element(&mut l.panels[0].elements[0]);
        check(format!("look {}", look.id), &l);
    }
    report(failures);
}

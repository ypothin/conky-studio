//! The script that draws a layout in conky: the numbers of the layout, then the
//! drawing functions of `data/layout.lua`.

use std::fmt::Write as _;

use super::frosts::marker;
use super::{Drawn, Layout, Placed, geometry, parse_rgba};
use crate::blocks::{self, Block};
use crate::style::Effect;

const RENDERER: &str = include_str!("../../../../data/layout.lua");

/// Quoted Lua string, every control character escaped.
fn lua_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 || c == '\x7f' => {
                let _ = write!(out, "\\{:03}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn lua_colour(s: &str) -> String {
    let [r, g, b, a] = parse_rgba(s);
    format!("{{{r:.3},{g:.3},{b:.3},{a:.3}}}")
}

fn render_element(out: &mut String, p: &Placed, block: &Block, dx: i32, dy: i32, graph_id: &mut u32) {
    let _ = writeln!(
        out,
        "      {{ x = {}, y = {}, w = {}, font = {}, align = {}, c = {}, lc = {}, ac = {}, ac2 = {}, bs = '{}', gs = '{}', rs = '{}', seg = {}, glow = {}, gloss = {}, lv = {}, items = {{",
        p.x + dx,
        p.y + dy,
        p.width,
        lua_quote(&p.font),
        p.align_right,
        lua_colour(&p.colour),
        lua_colour(&p.label_colour),
        lua_colour(&p.accent),
        lua_colour(&p.style.accent2),
        p.style.bar.id(),
        p.style.graph.id(),
        p.style.ring.id(),
        p.style.segments.clamp(2, 100),
        p.style.glow,
        p.style.gloss,
        if p.style.levels {
            format!(
                "{{ warn = {}, crit = {}, w = {}, c = {} }}",
                p.style.warn_at,
                p.style.crit_at,
                lua_colour(&p.style.warn),
                lua_colour(&p.style.crit)
            )
        } else {
            "nil".to_owned()
        },
    );
    for d in geometry(p, block).0 {
        let line = match d {
            Drawn::Text {
                y,
                size,
                bold,
                label,
                value,
                rule,
                anchor,
                ..
            } => format!(
                "{{ t = 'text', y = {y:.3}, s = {size:.3}, bold = {bold}, label = {}, value = {}, rule = {rule}, an = {anchor} }}",
                lua_quote(&label),
                lua_quote(&value)
            ),
            Drawn::Drives(g) => format!(
                "{{ t = 'drives', y = {:.3}, s = {:.3}, rh = {:.3}, bh = {:.3}, rows = {}, ext = {}, bars = {}, mark = {}, sys = {}, none = {} }}",
                g.y,
                g.s,
                g.row_h,
                g.bar_h,
                g.drives.rows,
                g.drives.external_only,
                g.drives.bars,
                g.drives.mark,
                lua_quote(&g.drives.system),
                lua_quote(&g.drives.none)
            ),
            Drawn::Image { y, h, path } => {
                format!("{{ t = 'image', y = {y:.3}, h = {h:.3}, path = {} }}", lua_quote(&path))
            }
            Drawn::Bar { y, h, value } => {
                format!("{{ t = 'bar', y = {y:.3}, h = {h:.3}, value = {} }}", lua_quote(&value))
            }
            Drawn::Graph { y, h, value, max } => {
                *graph_id += 1;
                let max = max.map_or("nil".to_owned(), |m| format!("{m}"));
                format!(
                    "{{ t = 'graph', y = {y:.3}, h = {h:.3}, value = {}, max = {max}, id = {graph_id} }}",
                    lua_quote(&value)
                )
            }
            Drawn::Rule { y, thickness, dotted } => {
                format!("{{ t = 'rule', y = {y:.3}, th = {thickness:.3}, dotted = {dotted} }}")
            }
            Drawn::Ring(g) => {
                let tracks: Vec<String> = g
                    .tracks
                    .iter()
                    .zip(&g.radii)
                    .map(|(t, r)| format!("{{ value = {}, max = {}, r = {r:.3} }}", lua_quote(&t.value), t.max))
                    .collect();
                format!(
                    "{{ t = 'ring', cx = {:.3}, cy = {:.3}, th = {:.3}, a0 = {:.3}, a1 = {:.3}, round = {}, tracks = {{ {} }}, text = {}, ts = {:.3}, ty = {:.3}, label = {}, ls = {:.3}, ly = {:.3} }}",
                    g.cx,
                    g.cy,
                    g.thickness,
                    g.start,
                    g.end,
                    g.round,
                    tracks.join(", "),
                    lua_quote(&g.text),
                    g.text_size,
                    g.text_y,
                    lua_quote(&g.label),
                    g.label_size,
                    g.label_y,
                )
            }
            Drawn::Dial(g) => format!(
                "{{ t = 'dial', cx = {:.3}, cy = {:.3}, r = {:.3}, face = {}, hands = {}, sec = {}, date = {}, fill = {}, label = {}, ls = {:.3} }}",
                g.cx,
                g.cy,
                g.r,
                lua_quote(&g.face),
                lua_quote(&g.hands),
                g.seconds,
                g.date,
                g.fill,
                lua_quote(&g.label),
                g.label_size,
            ),
            Drawn::Calendar(g) => {
                let gauges: Vec<String> = g
                    .gauges
                    .iter()
                    .map(|t| {
                        format!(
                            "{{ value = {}, max = {}, label = {}, icon = '{}', text = {} }}",
                            lua_quote(&t.value),
                            t.max,
                            lua_quote(&t.label),
                            t.icon,
                            lua_quote(&t.text)
                        )
                    })
                    .collect();
                format!(
                    "{{ t = 'calendar', cx = {:.3}, cy = {:.3}, r = {:.3}, sec = {}, hrs = {}, h12 = {}, icons = {}, grad = {}, gauges = {{ {} }} }}",
                    g.cx,
                    g.cy,
                    g.r,
                    g.seconds,
                    g.hours,
                    g.twelve,
                    g.icons,
                    g.gradient,
                    gauges.join(", "),
                )
            }
            Drawn::Weather(g) => {
                let names: Vec<String> = blocks::weather_kinds()
                    .into_iter()
                    .map(|(k, t)| format!("{k} = {}", lua_quote(&t)))
                    .collect();
                format!(
                    "{{ t = 'weather', y = {:.3}, s = {:.3}, ph = {:.3}, icon = {:.3}, di = {:.3}, place = {}, imp = {}, days = {}, sp = {}, names = {{ {} }} }}",
                    g.y,
                    g.s,
                    g.place_h,
                    g.icon,
                    g.day_icon,
                    lua_quote(&g.weather.place),
                    g.weather.imperial,
                    g.weather.days,
                    g.weather.show_place,
                    names.join(", "),
                )
            }
        };
        let _ = writeln!(out, "        {line},");
    }
    out.push_str("      } },\n");
}

/// Lua script that draws the layout.
pub fn render_lua(layout: &Layout, catalog: &[Block]) -> String {
    let mut out = String::from("-- Generated by conky-studio (theme editor): do not edit by hand.\n");
    out.push_str(&marker(layout));
    out.push_str("L = {\n");
    if let Some(prev) = &layout.previous_hook {
        let _ = writeln!(out, "  previous = {},", lua_quote(prev));
    }
    if let Some(under) = &layout.under_hook {
        let _ = writeln!(out, "  under = {},", lua_quote(under));
    }
    out.push_str("  panels = {\n");
    let mut graph_id = 0;
    for panel in layout.panels.iter().filter(|p| !p.hidden) {
        let _ = writeln!(
            out,
            "    {{ x = {}, y = {}, w = {}, h = {}, bg = {}, bg2 = {}, sh = {}, bc = {}, bw = {:.3}, r = {:.3}, fx = '{}', fs = {:.2}{}, blocks = {{",
            panel.x,
            panel.y,
            panel.width,
            panel.height,
            lua_colour(&panel.background),
            if panel.background2.is_empty() {
                "nil".to_owned()
            } else {
                lua_colour(&panel.background2)
            },
            panel.shadow,
            lua_colour(&panel.border),
            panel.border_width.max(0.0),
            panel.radius.max(0.0),
            panel.effect.id(),
            panel.effect_strength.clamp(0.0, 1.0),
            if panel.effect == Effect::Frosted {
                let f = panel.frost();
                format!(", bl = '{}', sa = '{}'", f.blur, f.saturation)
            } else {
                String::new()
            },
        );
        for p in panel.elements.iter().filter(|e| !e.hidden) {
            if let Some(block) = catalog.iter().find(|b| b.id == p.kind) {
                render_element(&mut out, p, block, panel.x, panel.y, &mut graph_id);
            }
        }
        out.push_str("    } },\n");
    }
    out.push_str("  },\n}\n\n");
    out.push_str(RENDERER);
    out
}

use super::tokens::{SSID_COMMAND, Token, tokenize};
use super::*;
use crate::blocks::{self, OptValue};
use crate::layout::Placed;

const THEME: &str = "conky.config = {
    minimum_width = 300,
    maximum_width = 300,
    lua_load = 'rings.lua',
    lua_draw_hook_pre = 'ring_stats',
    font = 'DejaVu Sans:size=9',
    default_color = 'white',
    color1 = '5105DB',
}
conky.text = [[
${execi 600 ./weather.sh}\\
${font Abel:bold:size=45}${time %H:%M}${font}
${offset 14}${voffset 4}${color1}CPU ${cpu}%${alignr}${color red}${mem}
${if_running mpd}${mpd_artist}${else}No music${endif}
${offset 172}${downspeedgraph wlp9s0 24,110 5105DB FF1493}
Down ${downspeed wlp9s0} ${if_up eth0}up${endif}
${fs_bar 20,111 /home}
${hr 2}
${alignr 20}${time %a} ${color blue}${time %x}
${color1}A ${color1}B
]]
";

fn texts(c: &Converted) -> Vec<String> {
    c.layout.panels[0]
        .elements
        .iter()
        .filter(|e| e.kind == "text")
        .map(|e| match e.values.get("text") {
            Some(OptValue::Text(t)) => t.clone(),
            _ => String::new(),
        })
        .collect()
}

#[test]
fn comments_vanish_with_their_line_end() {
    assert_eq!(remove_comments("a\n# note\nb # fin\nc \\# d\n"), "a\nb c # d\n");
}

#[test]
fn tokenizes_variables() {
    let t = tokenize("CPU ${cpu cpu0}% $mem $$");
    assert_eq!(
        t,
        vec![
            Token::Text("CPU ".into()),
            Token::Var {
                name: "cpu".into(),
                args: "cpu0".into(),
                raw: "${cpu cpu0}".into()
            },
            Token::Text("% ".into()),
            Token::Var {
                name: "mem".into(),
                args: String::new(),
                raw: "$mem".into()
            },
            Token::Text(" $$".into()),
        ]
    );
}

#[test]
fn converts_a_theme() {
    let catalog = blocks::catalog();
    let c = convert(THEME, Path::new("/nonexistent"), &catalog).unwrap();
    let t = texts(&c);
    // The script with no output stays an element: conky keeps running it.
    assert!(t.contains(&"${execi 600 ./weather.sh}".to_owned()), "{t:?}");
    assert!(t.contains(&"${time %H:%M}".to_owned()), "{t:?}");
    assert!(t.contains(&"CPU ${cpu}%".to_owned()), "{t:?}");
    assert!(t.contains(&"${mem}".to_owned()), "{t:?}");
    // Colour repeated without change: a single piece.
    assert!(t.contains(&"A B".to_owned()), "{t:?}");
    assert!(t.contains(&"Down ${downspeed ${iface}}".to_owned()), "{t:?}");
    assert!(t.contains(&"${if_up ${iface}}up${endif}".to_owned()), "{t:?}");
    assert!(
        t.contains(&"${if_running mpd}${mpd_artist}${endif}".to_owned()),
        "{t:?}"
    );
    assert!(
        t.contains(&"${if_running mpd}${else}No music${endif}".to_owned()),
        "{t:?}"
    );

    let els = &c.layout.panels[0].elements;
    let cpu = els
        .iter()
        .find(|e| e.values.get("text") == Some(&OptValue::Text("CPU ${cpu}%".into())))
        .unwrap();
    assert_eq!(cpu.x, 14);
    assert_eq!(cpu.colour, "#5105dbff");
    let mem = els
        .iter()
        .find(|e| e.values.get("text") == Some(&OptValue::Text("${mem}".into())))
        .unwrap();
    assert_eq!(mem.colour, "#ff0000ff");
    assert_eq!(mem.values.get("align"), Some(&OptValue::Choice("right".into())));
    assert_eq!(mem.x as u32 + mem.width, 300);
    // Several pieces after ${alignr}: one after another, the last at the edge.
    let date = els
        .iter()
        .find(|e| e.values.get("text") == Some(&OptValue::Text("${time %x}".into())))
        .unwrap();
    let day = els
        .iter()
        .find(|e| e.values.get("text") == Some(&OptValue::Text("${time %a}".into())))
        .unwrap();
    assert!(day.x < date.x, "{} {}", day.x, date.x);
    assert_eq!(date.x as u32 + date.width, 280);
    assert_eq!(day.values.get("align"), Some(&OptValue::Choice("left".into())));

    let clock = els.iter().find(|e| e.font == "Abel").unwrap();
    assert!(clock.size > 59.0 && clock.size < 61.0, "{}", clock.size);
    assert_eq!(clock.values.get("bold"), Some(&OptValue::Bool(true)));

    let graph = els
        .iter()
        .find(|e| e.values.get("kind") == Some(&OptValue::Choice("graph".into())))
        .unwrap();
    assert_eq!(
        graph.values.get("value"),
        Some(&OptValue::Text("${downspeedf ${iface}}".into()))
    );
    assert_eq!((graph.x, graph.width, graph.style.graph_height), (172, 110, 24.0));
    assert_eq!(graph.style.accent2, "#ff1493ff");
    let bar = els
        .iter()
        .find(|e| e.values.get("kind") == Some(&OptValue::Choice("bar".into())))
        .unwrap();
    assert_eq!(
        bar.values.get("value"),
        Some(&OptValue::Text("${fs_used_perc /home}".into()))
    );
    assert!(els.iter().any(|e| e.kind == "rule"));

    // The text is emptied, the maximum width removed, the config stays valid.
    assert!(c.source.contains("conky.text = [[\n]]"));
    assert!(config::config_value(&c.source, "maximum_width").is_none());
    assert!(config::config_value(&c.source, "lua_draw_hook_pre").is_none());
    assert_eq!(c.layout.under_hook.as_deref(), Some("ring_stats"));
    assert!(config::check_syntax(&c.source).is_ok());
    // Nothing overflows the block.
    let mut l = c.layout.clone();
    let r = l.constrain(&catalog);
    assert_eq!(r.panels, 0);
    assert_eq!(r.too_tall, 0);
}

#[test]
fn ssid_scripts_become_a_variable() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(
        tmp.path().join("ssid"),
        "#!/bin/bash\nSSID_NAME=$(/sbin/iwgetid -r)\necho $SSID_NAME\n",
    )
    .unwrap();
    let src = "conky.text = [[\nWifi: ${execi 5 ./ssid} ${execi 5 ./other}\n]]";
    let c = convert(src, tmp.path(), &blocks::catalog()).unwrap();
    assert_eq!(texts(&c), vec![format!("Wifi: {SSID_COMMAND} ${{execi 5 ./other}}")]);
}

#[test]
fn images_png_become_elements() {
    let tmp = tempfile::tempdir().unwrap();
    // Minimal 2×3 PNG (header only: the size is enough).
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend(2u32.to_be_bytes());
    png.extend(3u32.to_be_bytes());
    fs::write(tmp.path().join("bg.png"), &png).unwrap();
    fs::write(tmp.path().join("photo.jpg"), "").unwrap();
    let src =
        "conky.text = [[\n${image bg.png -p 0,135 -s 300x461}${image bg.png -p 5,5}\n${image photo.jpg -p 1,1}\n]]";
    let c = convert(src, tmp.path(), &blocks::catalog()).unwrap();
    let imgs: Vec<&Placed> = c.layout.panels[0]
        .elements
        .iter()
        .filter(|e| e.kind == "image")
        .collect();
    assert_eq!(imgs.len(), 2);
    assert_eq!((imgs[0].x, imgs[0].y, imgs[0].width), (0, 135, 300));
    assert_eq!(imgs[0].values.get("height"), Some(&OptValue::Number(461)));
    assert_eq!((imgs[1].x, imgs[1].y, imgs[1].width), (5, 5, 2));
    assert_eq!(c.kept, 1);
    assert!(c.source.contains("${image photo.jpg -p 1,1}"));
}

use super::*;
use crate::blocks::{self, OptValue};
use crate::config::{self, ConfigValue};

#[test]
fn analog_clock_is_square_and_drawn_by_the_script() {
    let catalog = blocks::catalog();
    let block = catalog.iter().find(|b| b.id == "dial").unwrap();
    let mut e = Placed::new(block, 0, 0);
    e.width = 180;
    e.set_value("label", OptValue::Text("Paris \"night\"".into()));
    let (items, height) = geometry(&e, block);
    assert_eq!(height, 180.0, "as tall as it is wide");
    let Drawn::Dial(g) = &items[0] else { panic!() };
    assert_eq!((g.cx, g.cy, g.r), (90.0, 90.0, 90.0));
    assert_eq!(
        (g.face.as_str(), g.hands.as_str(), g.seconds),
        ("classic", "sword", true)
    );

    let mut panel = Panel::new(String::new(), 0, 0);
    panel.elements.push(e);
    let mut l = Layout::default();
    l.panels.push(panel);
    let lua = render_lua(&l, &catalog);
    assert!(lua.contains("t = 'dial'"));
    assert!(lua.contains(r#"label = "Paris \"night\"""#), "label quoted");
    assert!(lua.contains("dial = draw_dial"), "the renderer knows the element");
}

#[test]
fn calendar_dial_is_square_with_its_gauges() {
    let catalog = blocks::catalog();
    let block = catalog.iter().find(|b| b.id == "calendar").unwrap();
    let mut e = Placed::new(block, 0, 0);
    e.width = 300;
    e.set_value("gauge1", OptValue::Choice("mem".into()));
    e.set_value("gauge2", OptValue::Choice("cpu".into()));
    e.set_value("gauge3", OptValue::Choice(String::new()));
    let (items, height) = geometry(&e, block);
    assert_eq!(height, 300.0, "as tall as it is wide");
    let Drawn::Calendar(g) = &items[0] else { panic!() };
    assert_eq!((g.cx, g.cy, g.r), (150.0, 150.0, 150.0));
    let labels: Vec<&str> = g.gauges.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(labels, ["RAM", "CPU"], "an empty gauge is left out");
    let icons: Vec<&str> = g.gauges.iter().map(|t| t.icon).collect();
    assert_eq!(icons, ["memory", "cpu"]);

    let mut panel = Panel::new(String::new(), 0, 0);
    panel.elements.push(e);
    let mut l = Layout::default();
    l.panels.push(panel);
    let lua = render_lua(&l, &catalog);
    assert!(lua.contains("t = 'calendar'"));
    assert!(lua.contains(r#"value = "${memperc}""#));
    assert!(lua.contains("icon = 'memory'"), "the gauges show icons by default");
    assert!(lua.contains("icons = true, grad = true"));
    assert!(
        lua.contains("calendar = draw_calendar"),
        "the renderer knows the element"
    );
}

#[test]
fn weather_card_grows_with_its_forecast() {
    let catalog = blocks::catalog();
    let block = catalog.iter().find(|b| b.id == "weather").unwrap();
    let mut e = Placed::new(block, 0, 0);
    e.width = 300;
    e.set_value("place", OptValue::Text("Saint-Étienne 'x'".into()));
    e.set_value("days", OptValue::Number(0));
    let (_, alone) = geometry(&e, block);
    e.set_value("days", OptValue::Number(4));
    let (items, with_days) = geometry(&e, block);
    assert!(with_days > alone, "the forecast adds a row");
    let Drawn::Weather(g) = &items[0] else { panic!() };
    assert_eq!(g.weather.days, 4);

    let mut panel = Panel::new(String::new(), 0, 0);
    panel.elements.push(e);
    let mut l = Layout::default();
    l.panels.push(panel);
    let lua = render_lua(&l, &catalog);
    assert!(lua.contains("t = 'weather'"));
    assert!(lua.contains(r#"place = "Saint-Étienne 'x'""#), "place quoted as is");
    assert!(lua.contains("weather = draw_weather"), "the renderer knows the element");
}

#[test]
fn weather_codes_have_a_drawn_kind() {
    let kinds: Vec<&str> = blocks::weather_kinds().iter().map(|(k, _)| *k).collect();
    for code in 0..=99 {
        assert!(kinds.contains(&blocks::weather_kind(code)));
    }
    assert_eq!(blocks::weather_kind(61), "rain");
    assert_eq!(blocks::weather_kind(95), "storm");
}

#[test]
fn a_growing_element_makes_its_block_grow() {
    let catalog = blocks::catalog();
    let dial = catalog.iter().find(|b| b.id == "dial").unwrap();
    let mut l = Layout::default();
    let mut top = Panel::new("Top".into(), 0, 0);
    top.width = 200;
    top.height = 120;
    let mut e = Placed::new(dial, 10, 10);
    e.width = 100;
    top.elements.push(e);
    let mut below = Panel::new("Below".into(), 0, 130);
    below.width = 200;
    let beside = Panel::new("Beside".into(), 400, 130);
    l.panels = vec![top, below, beside];
    let frame = l.height;

    assert!(!l.fit_block_to_element(0, 0, &catalog), "it already fits");
    l.panels[0].elements[0].width = 250; // a dial is as tall as it is wide
    assert!(l.fit_block_to_element(0, 0, &catalog));
    let p = &l.panels[0];
    assert_eq!((p.width, p.height), (270, 270), "element + margin");
    assert_eq!(l.panels[1].y, 130 + 150, "the block below moves down");
    assert_eq!(l.panels[2].y, 130, "the block on the side stays");
    assert!(l.height >= l.panels[1].y as u32 + l.panels[1].height && l.height > frame);
    assert!(l.width >= 270);
}

#[test]
fn scaling_keeps_proportions() {
    let catalog = blocks::catalog();
    let block = |id: &str| catalog.iter().find(|b| b.id == id).unwrap();
    let cpu = Placed::new(block("cpu"), 7, 9);
    let big = cpu.scaled(block("cpu"), 2.0);
    assert_eq!((big.x, big.y), (7, 9), "position unchanged");
    assert_eq!(big.width, cpu.width * 2);
    assert_eq!(big.size, cpu.size * 2.0);
    let ratio = element_height(&big, &catalog) / element_height(&cpu, &catalog);
    assert!((ratio - 2.0).abs() < 0.05, "height follows: {ratio}");

    // Pixel options follow, defaults included; other numbers do not.
    let mut ring = Placed::new(block("ring"), 0, 0);
    ring.set_value("rotation", OptValue::Number(30));
    let half = ring.scaled(block("ring"), 0.5);
    assert_eq!(half.values.get("thickness"), Some(&OptValue::Number(5)));
    assert_eq!(half.values.get("rotation"), Some(&OptValue::Number(30)));

    let mut image = Placed::new(block("image"), 0, 0);
    image.style.bar_height = 8.0;
    let image = image.scaled(block("image"), 1.5);
    assert_eq!(image.values.get("height"), Some(&OptValue::Number(150)));
    assert_eq!(image.style.bar_height, 12.0);
    assert_eq!(image.style.graph_height, 0.0, "automatic height stays automatic");

    // A whole block: positions inside it follow too.
    let mut panel = sample().panels[0].clone();
    panel.elements[0].x = 10;
    panel.elements[0].y = 20;
    let double = panel.scaled(&catalog, 2.0);
    assert_eq!((double.x, double.y), (panel.x, panel.y), "the block stays in place");
    assert_eq!((double.width, double.height), (panel.width * 2, panel.height * 2));
    assert_eq!((double.elements[0].x, double.elements[0].y), (20, 40));
    assert_eq!(double.elements[0].width, panel.elements[0].width * 2);

    // Limits: never narrower than the minimum, text size clamped.
    let tiny = cpu.scaled(block("cpu"), 0.01);
    assert_eq!(tiny.width, MIN_ELEMENT_WIDTH as u32);
    assert_eq!(tiny.size, MIN_TEXT_SIZE);
}

fn sample() -> Layout {
    let catalog = blocks::catalog();
    let mut l = Layout::default();
    let mut panel = Panel::new("A".into(), 100, 50);
    panel
        .elements
        .push(Placed::new(catalog.iter().find(|b| b.id == "memory").unwrap(), 10, 20));
    panel
        .elements
        .push(Placed::new(catalog.iter().find(|b| b.id == "title").unwrap(), 10, 0));
    l.panels.push(panel);
    l
}

#[test]
fn geometry_stacks_items() {
    let catalog = blocks::catalog();
    let mem = catalog.iter().find(|b| b.id == "memory").unwrap();
    let (items, height) = geometry(&Placed::new(mem, 0, 0), mem);
    // Line, bar, swap line, swap bar.
    assert_eq!(items.len(), 4);
    assert!(matches!(items[1], Drawn::Bar { y, .. } if y > 13.0));
    assert!(height > 50.0 && height < 80.0, "{height}");
}

#[test]
fn layout_roundtrips_through_toml() {
    let mut l = sample();
    l.panels[0].elements[0].set_value("swap", OptValue::Bool(false));
    l.panels[0].elements[0].set_value("style", OptValue::Choice("graph".into()));
    let text = toml::to_string_pretty(&l).unwrap();
    let back: Layout = toml::from_str(&text).unwrap();
    assert_eq!(back.panels[0].elements.len(), 2);
    let catalog = blocks::catalog();
    let mem = catalog.iter().find(|b| b.id == "memory").unwrap();
    let v = back.panels[0].elements[0].values(mem);
    assert_eq!(v.get("style"), Some(&OptValue::Choice("graph".into())));
    assert_eq!(v.get("swap"), Some(&OptValue::Bool(false)));
}

#[test]
fn renders_quoted_lua() {
    let mut l = sample();
    l.previous_hook = Some("main".into());
    l.panels[0].elements[1].set_value("label", OptValue::Text("a \"b\" \\ ]] \n".into()));
    let lua = render_lua(&l, &blocks::catalog());
    assert!(lua.contains(r#"label = "a \"b\" \\ ]] \n""#), "{lua}");
    assert!(lua.contains(r#"previous = "main""#));
    assert!(lua.contains("t = 'bar'") && lua.contains("value = \"${memperc}\""));
    assert!(lua.contains("function conky_studio_layout()"));
    assert!(lua.contains("bs = 'flat'") && lua.contains("lv = nil"));
    // Absolute coordinates: block (100, 50) + element (10, 20).
    assert!(lua.contains("{ x = 110, y = 70,"), "{lua}");
    assert!(config::check_syntax(&lua).is_ok());
}

#[test]
fn attaches_to_the_config() {
    let src = "conky.config = {\n    lua_load = 'rings.lua',\n    lua_draw_hook_post = 'main',\n}\nconky.text = [[]]\n";
    let mut l = Layout::default();
    let out = attach(src, &mut l, "x.conf.layout.lua").unwrap();
    assert_eq!(l.previous_hook.as_deref(), Some("main"));
    assert_eq!(
        config::config_value(&out, "lua_load"),
        Some(ConfigValue::Str("rings.lua x.conf.layout.lua".into()))
    );
    assert_eq!(
        config::config_value(&out, "lua_draw_hook_post"),
        Some(ConfigValue::Str(HOOK.into()))
    );
    assert_eq!(
        config::config_value(&out, "minimum_width"),
        Some(ConfigValue::Num(300.0))
    );
    // Already wired: nothing changes.
    assert_eq!(attach(&out, &mut l, "x.conf.layout.lua").unwrap(), out);
    assert_eq!(l.previous_hook.as_deref(), Some("main"));
}

#[test]
fn old_format_goes_into_a_panel() {
    let old = "width = 300\nheight = 200\n[[blocks]]\nkind = 'cpu'\nx = 5\ny = 6\nwidth = 200\nfont = 'Sans'\nsize = 12.0\ncolour = '#ffffffff'\nlabel_colour = '#ffffffff'\naccent = '#ffffffff'\nalign_right = true\n";
    let mut l: Layout = toml::from_str(old).unwrap();
    l.migrate();
    assert_eq!(l.panels.len(), 1);
    assert_eq!(l.panels[0].elements[0].x, 5);
    assert_eq!((l.panels[0].width, l.panels[0].height), (300, 200));
    assert!(!toml::to_string(&l).unwrap().contains("[[blocks]]"));
}

#[test]
fn panel_fits_its_elements() {
    let catalog = blocks::catalog();
    let mut l = sample();
    l.panels[0].fit(&catalog);
    assert_eq!(l.panels[0].width, 280);
    assert!(l.panels[0].height > 60);
}

#[test]
fn frame_fractions() {
    assert_eq!(window_margin("conky.config = {}"), 10);
    assert_eq!(
        window_margin("conky.config = { border_inner_margin = 0, border_width = 0, border_outer_margin = 0 }"),
        0
    );
    assert_eq!(frame_size(1920, 1.0, 10), 1909);
    assert_eq!(frame_size(1920, 0.5, 0), 959);
    assert_eq!(frame_size(1042, 1.0, 10), 1031);
}

#[test]
fn shrinking_the_frame_constrains_blocks() {
    let catalog = blocks::catalog();
    let mut l = sample(); // block at (100, 50), 280 × 160
    l.width = 400;
    assert!(l.constrain(&catalog).is_empty());
    l.width = 200;
    l.height = 100;
    let report = l.constrain(&catalog);
    let p = &l.panels[0];
    assert_eq!((p.x, p.y, p.width, p.height), (0, 0, 200, 100));
    assert_eq!(report.panels, 1);
    // 260 px elements brought back to 200; the memory (≈ 70 px) went too low.
    assert_eq!(report.elements, 2);
    assert!(p.elements.iter().all(|e| e.width == 200 && e.x == 0));
    assert_eq!(report.too_tall, 0);
    l.height = 40;
    assert_eq!(l.constrain(&catalog).too_tall, 1);
}

#[test]
fn ring_geometry_and_lua() {
    let catalog = blocks::catalog();
    let ring = catalog.iter().find(|b| b.id == "ring").unwrap();
    let mut e = Placed::new(ring, 0, 0);
    e.set_value("inner", OptValue::Text("mem".into()));
    let (items, h) = geometry(&e, ring);
    assert_eq!(h, 120.0);
    let Drawn::Ring(g) = &items[0] else { panic!() };
    assert_eq!((g.cx, g.cy), (60.0, 60.0));
    assert_eq!(g.radii.len(), 2);
    assert_eq!(g.radii[0], 55.0);
    assert!(g.radii[1] < 45.0);
    e.set_value("shape", OptValue::Text("half".into()));
    assert!(geometry(&e, ring).1 < 100.0);

    let mut l = Layout::default();
    let mut panel = Panel::new("R".into(), 0, 0);
    panel.elements.push(e);
    l.panels.push(panel);
    let lua = render_lua(&l, &catalog);
    assert!(
        lua.contains("t = 'ring'") && lua.contains("value = \"${memperc}\""),
        "{lua}"
    );
    assert!(config::check_syntax(&lua).is_ok());
}

#[test]
fn colours() {
    assert_eq!(parse_rgba("#ff000080"), [1.0, 0.0, 0.0, 128.0 / 255.0]);
    assert_eq!(parse_rgba("#00ff00")[3], 1.0);
    assert_eq!(parse_rgba("bogus"), [1.0; 4]);
}

#[test]
fn layers_are_reordered() {
    let catalog = blocks::catalog();
    let mut l = Layout::default();
    for (i, name) in ["a", "b", "c"].iter().enumerate() {
        l.panels.push(Panel::new((*name).into(), 0, 200 * i as i32));
    }
    let names = |l: &Layout| l.panels.iter().map(|p| p.name.clone()).collect::<String>();
    assert_eq!(l.move_panel(0, 3), 2);
    assert_eq!(names(&l), "bca");
    assert_eq!(l.move_panel(2, 0), 0);
    assert_eq!(names(&l), "abc");
    assert_eq!(l.move_panel(1, 1), 1, "dropped on itself");
    assert_eq!(l.move_panel(1, 2), 1, "dropped just above itself");
    assert_eq!(names(&l), "abc");

    // Into another block: same place on screen, kept inside the block.
    let text = catalog.iter().find(|b| b.id == "clock").unwrap();
    let mut e = Placed::new(text, 10, 20);
    e.width = 100;
    l.panels[0].elements.push(e);
    l.panels[1].y = 10;
    assert_eq!(l.move_element((0, 0), (1, 0), &catalog), (1, 0));
    assert!(l.panels[0].elements.is_empty());
    assert_eq!((l.panels[1].elements[0].x, l.panels[1].elements[0].y), (10, 10));
    assert_eq!(l.move_element((1, 0), (9, 0), &catalog), (1, 0), "unknown block");
    assert_eq!(l.move_element((1, 5), (0, 0), &catalog), (1, 5), "unknown element");
}

#[test]
fn hidden_layers_are_not_drawn() {
    let catalog = blocks::catalog();
    let mut l = sample();
    let drawn = |l: &Layout| {
        render_lua(l, &catalog)
            .split("require 'cairo'")
            .next()
            .unwrap()
            .to_owned()
    };
    let count = |s: &str| s.matches("items = {").count();
    let all = count(&drawn(&l));
    l.panels[0].elements[0].hidden = true;
    assert_eq!(count(&drawn(&l)), all - 1);
    l.panels[0].hidden = true;
    assert_eq!(count(&drawn(&l)), 0);
    // Kept in the file, and absent from it when not used.
    let text = toml::to_string_pretty(&l).unwrap();
    assert_eq!(toml::from_str::<Layout>(&text).unwrap(), l);
    assert!(!toml::to_string_pretty(&sample()).unwrap().contains("hidden"));
}

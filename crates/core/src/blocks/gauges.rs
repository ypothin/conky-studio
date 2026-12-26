//! Ring gauges, and the calendar dial with its small gauges.

use super::item::*;
use super::options::*;
use super::{Block, BlockOption, OptKind, OptValue, Values};
use crate::machine::*;
use crate::tr;

/// Source of a gauge: (expression, maximum, label, center text, sample).
pub(super) fn ring_source(id: &str) -> Option<(String, f64, String, String, f64)> {
    let pct = |expr: String, label: String| Some((expr.clone(), 100.0, label, format!("{expr}%"), 0.6));
    if id == "cpu" {
        return pct("${cpu cpu0}".into(), tr!("CPU"));
    }
    if let Some(n) = id.strip_prefix("core") {
        let n: u32 = n.parse().ok()?;
        return pct(format!("${{cpu cpu{n}}}"), tr!("Core {}", n));
    }
    if id == "mem" {
        return pct("${memperc}".into(), tr!("RAM"));
    }
    if id == "swap" {
        return pct("${swapperc}".into(), tr!("Swap"));
    }
    if let Some(m) = id.strip_prefix("fs:") {
        return pct(format!("${{fs_used_perc {m}}}"), m.to_owned());
    }
    if let Some(b) = id.strip_prefix("bat:") {
        return pct(format!("${{battery_percent {b}}}"), tr!("Battery"));
    }
    if let Some(sensor) = id.strip_prefix("temp:") {
        let expr = format!("${{hwmon {sensor} temp 1}}");
        return Some((expr.clone(), 100.0, tr!("Temperature"), format!("{expr}°C"), 0.45));
    }
    None
}

/// Sources offered for the gauges, detected on the machine.
pub(super) fn ring_sources() -> Vec<(String, String)> {
    let mut list = vec![("cpu".to_owned(), tr!("Processor"))];
    list.extend((1..=cpu_count()).map(|n| (format!("core{n}"), tr!("Core {}", n))));
    list.push(("mem".into(), tr!("Memory")));
    list.push(("swap".into(), tr!("Swap")));
    list.extend(
        mount_points()
            .into_iter()
            .map(|m| (format!("fs:{m}"), tr!("Disk {}", m))),
    );
    list.extend(
        batteries()
            .into_iter()
            .map(|b| (format!("bat:{b}"), tr!("Battery {}", b))),
    );
    if let Some(sensor) = cpu_sensor() {
        list.push((format!("temp:{sensor}"), tr!("Processor temperature")));
    }
    list
}

/// Icon of a gauge source, for the small gauges of the calendar.
pub(super) fn gauge_icon(id: &str) -> &'static str {
    match id {
        _ if id.starts_with("fs:") => "disk",
        "mem" | "swap" => "memory",
        _ if id.starts_with("temp:") => "temp",
        _ if id.starts_with("bat:") => "battery",
        _ => "cpu",
    }
}

/// Short name of a gauge source, for the small gauges of the calendar.
pub(super) fn short_label(id: &str) -> String {
    if let Some(n) = id.strip_prefix("core") {
        return format!("C{n}");
    }
    if let Some(m) = id.strip_prefix("fs:") {
        return if m == "/" {
            "/".to_owned()
        } else {
            m.rsplit('/').next().unwrap_or(m).to_uppercase()
        };
    }
    match id {
        "cpu" => "CPU".into(),
        "mem" => "RAM".into(),
        "swap" => "SWAP".into(),
        _ if id.starts_with("bat:") => "BAT".into(),
        _ if id.starts_with("temp:") => "TEMP".into(),
        _ => String::new(),
    }
}

pub(super) fn ring() -> Block {
    let mut inner = vec![(String::new(), tr!("None"))];
    let sources = ring_sources();
    inner.extend(sources.iter().cloned());
    Block {
        id: "ring",
        title: tr!("Ring gauge"),
        description: tr!("A circular gauge, with an optional inner ring"),
        icon: "media-record-symbolic",
        options: vec![
            choice_option("source", tr!("Value"), sources),
            choice_option("inner", tr!("Inner ring"), inner),
            choice_option(
                "shape",
                tr!("Shape"),
                vec![
                    ("gauge".into(), tr!("Gauge (270°)")),
                    ("circle".into(), tr!("Full circle")),
                    ("half".into(), tr!("Half circle")),
                ],
            ),
            BlockOption {
                id: "thickness",
                label: tr!("Thickness"),
                kind: OptKind::Number { min: 1, max: 80 },
                default: OptValue::Number(10),
            },
            BlockOption {
                id: "rotation",
                label: tr!("Rotation (degrees)"),
                kind: OptKind::Number { min: -180, max: 180 },
                default: OptValue::Number(0),
            },
            BlockOption {
                id: "round",
                label: tr!("Rounded ends"),
                kind: OptKind::Bool,
                default: OptValue::Bool(true),
            },
            BlockOption {
                id: "value",
                label: tr!("Value in the center"),
                kind: OptKind::Bool,
                default: OptValue::Bool(true),
            },
            BlockOption {
                id: "show_label",
                label: tr!("Label in the center"),
                kind: OptKind::Bool,
                default: OptValue::Bool(true),
            },
            BlockOption {
                id: "label",
                label: tr!("Label (empty: name of the value)"),
                kind: OptKind::Text,
                default: OptValue::Text(String::new()),
            },
        ],
        width: 120,
        items: gen_ring,
    }
}

fn gen_ring(v: &Values) -> Vec<Item> {
    let Some((value, max, label, centre, sample)) = ring_source(choice(v, "source")) else {
        return vec![Item::Space];
    };
    let mut tracks = vec![Track { value, max, sample }];
    if let Some((value, max, ..)) = ring_source(choice(v, "inner")) {
        tracks.push(Track {
            value,
            max,
            sample: 0.35,
        });
    }
    let rotation = number(v, "rotation") as f64;
    let (start, end, half) = match choice(v, "shape") {
        "circle" => (0.0, 360.0, false),
        "half" => (-90.0, 90.0, true),
        _ => (-135.0, 135.0, false),
    };
    let custom = text(v, "label");
    vec![Item::Ring(Ring {
        tracks,
        start: start + rotation,
        end: end + rotation,
        half,
        thickness: number(v, "thickness") as f64,
        round: flag(v, "round"),
        text_sample: if flag(v, "value") {
            format!("{}%", (sample * 100.0).round())
        } else {
            String::new()
        },
        text: if flag(v, "value") { centre } else { String::new() },
        label: match (flag(v, "show_label"), custom.is_empty()) {
            (false, _) => String::new(),
            (true, true) => label,
            (true, false) => custom,
        },
    })]
}

pub(super) fn calendar() -> Block {
    let mut sources = vec![(String::new(), tr!("None"))];
    sources.extend(ring_sources());
    let pick = |want: &[&str]| -> OptValue {
        let id = want
            .iter()
            .find_map(|w| sources.iter().find(|(id, _)| id.starts_with(w)))
            .map_or(String::new(), |(id, _)| id.clone());
        OptValue::Choice(id)
    };
    let gauge = |id: &'static str, label: String, default: OptValue| BlockOption {
        id,
        label,
        kind: OptKind::Choice(sources.clone()),
        default,
    };
    Block {
        id: "calendar",
        title: tr!("Calendar dial"),
        description: tr!("Months and weekdays around the time, with small gauges and the hours of the day"),
        icon: "x-office-calendar-symbolic",
        options: vec![
            choice_option(
                "format",
                tr!("Format"),
                vec![("hm".into(), "14:05".into()), ("12h".into(), "02:05 PM".into())],
            ),
            gauge("gauge1", tr!("First gauge"), pick(&["fs:/"])),
            gauge("gauge2", tr!("Second gauge"), pick(&["mem"])),
            gauge("gauge3", tr!("Third gauge"), pick(&["temp:", "cpu"])),
            choice_option(
                "marks",
                tr!("In the gauges"),
                vec![("icons".into(), tr!("Icons")), ("text".into(), tr!("Short names"))],
            ),
            BlockOption {
                id: "seconds",
                label: tr!("Minute and second markers"),
                kind: OptKind::Bool,
                default: OptValue::Bool(true),
            },
            BlockOption {
                id: "hours",
                label: tr!("Hours of the day"),
                kind: OptKind::Bool,
                default: OptValue::Bool(true),
            },
            BlockOption {
                id: "gradient",
                label: tr!("Gradient hour bars"),
                kind: OptKind::Bool,
                default: OptValue::Bool(true),
            },
        ],
        width: 320,
        items: gen_calendar,
    }
}

fn gen_calendar(v: &Values) -> Vec<Item> {
    let gauges = ["gauge1", "gauge2", "gauge3"]
        .iter()
        .filter_map(|g| {
            let id = choice(v, g);
            let (value, max, _, text, sample) = ring_source(id)?;
            let unit = if id.starts_with("temp:") { "°C" } else { "%" };
            Some(Gauge {
                value,
                max,
                label: short_label(id),
                text,
                text_sample: format!("{}{unit}", (sample * max).round()),
                sample,
                icon: gauge_icon(id),
            })
        })
        .collect();
    vec![Item::Calendar(Calendar {
        gauges,
        seconds: flag(v, "seconds"),
        hours: flag(v, "hours"),
        twelve: choice(v, "format") == "12h",
        icons: choice(v, "marks") == "icons",
        gradient: flag(v, "gradient"),
    })]
}

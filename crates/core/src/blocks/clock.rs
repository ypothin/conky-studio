//! Digital and analog clocks.

use super::item::*;
use super::options::*;
use super::{Block, BlockOption, OptKind, OptValue, Values};
use crate::tr;

pub(super) fn clock() -> Block {
    Block {
        id: "clock",
        title: tr!("Clock"),
        description: tr!("Time in a large font, with the date"),
        icon: "alarm-symbolic",
        options: vec![
            choice_option(
                "format",
                tr!("Format"),
                vec![
                    ("hm".into(), "14:05".into()),
                    ("seconds".into(), "14:05:09".into()),
                    ("12h".into(), "02:05 PM".into()),
                ],
            ),
            BlockOption {
                id: "size",
                label: tr!("Size"),
                kind: OptKind::Number { min: 8, max: 200 },
                default: OptValue::Number(36),
            },
            BlockOption {
                id: "date",
                label: tr!("Show the date"),
                kind: OptKind::Bool,
                default: OptValue::Bool(true),
            },
        ],
        width: 260,
        items: gen_clock,
    }
}

fn gen_clock(v: &Values) -> Vec<Item> {
    let (value, sample) = match choice(v, "format") {
        "seconds" => ("${time %H:%M:%S}", "14:05:09"),
        "12h" => ("${time %I:%M %p}", "02:05 PM"),
        _ => ("${time %H:%M}", "14:05"),
    };
    let mut items = vec![Item::Big {
        value: value.into(),
        sample: sample.into(),
        size: number(v, "size") as f64,
    }];
    if flag(v, "date") {
        items.push(item_line("", "${time %A %d %B %Y}", "Thursday 10 December 2026"));
    }
    items
}

pub(super) fn dial() -> Block {
    Block {
        id: "dial",
        title: tr!("Analog clock"),
        description: tr!("A watch face with hands, at the current time"),
        icon: "preferences-system-time-symbolic",
        options: vec![
            choice_option(
                "face",
                tr!("Dial"),
                vec![
                    ("classic".into(), tr!("Classic (numerals)")),
                    ("roman".into(), tr!("Roman (XII, III, VI, IX)")),
                    ("modern".into(), tr!("Modern (bars)")),
                    ("minimal".into(), tr!("Minimal (dots)")),
                    ("rings".into(), tr!("Rings (day, hours, minutes, seconds)")),
                ],
            ),
            choice_option(
                "hands",
                tr!("Hands"),
                vec![
                    ("sword".into(), tr!("Sword (faceted)")),
                    ("baton".into(), tr!("Baton (rounded)")),
                ],
            ),
            BlockOption {
                id: "seconds",
                label: tr!("Seconds hand"),
                kind: OptKind::Bool,
                default: OptValue::Bool(true),
            },
            BlockOption {
                id: "date",
                label: tr!("Date window"),
                kind: OptKind::Bool,
                default: OptValue::Bool(false),
            },
            BlockOption {
                id: "fill",
                label: tr!("Tinted dial"),
                kind: OptKind::Bool,
                default: OptValue::Bool(true),
            },
            BlockOption {
                id: "label",
                label: tr!("Text under the center"),
                kind: OptKind::Text,
                default: OptValue::Text(String::new()),
            },
        ],
        width: 180,
        items: gen_dial,
    }
}

fn gen_dial(v: &Values) -> Vec<Item> {
    vec![Item::Dial(Dial {
        face: choice(v, "face").to_owned(),
        hands: choice(v, "hands").to_owned(),
        seconds: flag(v, "seconds"),
        date: flag(v, "date"),
        fill: flag(v, "fill"),
        label: text(v, "label"),
    })]
}

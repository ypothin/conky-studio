//! Titles, texts, separators, images, and bars or graphs of any variable.

use super::item::*;
use super::options::*;
use super::sample::sample_text;
use super::{Block, BlockOption, OptKind, OptValue, Values};
use crate::tr;

pub(super) fn title() -> Block {
    Block {
        id: "title",
        title: tr!("Section title"),
        description: tr!("A colored heading with a line"),
        icon: "format-text-bold-symbolic",
        options: vec![
            label_option(tr!("SYSTEM")),
            BlockOption {
                id: "rule",
                label: tr!("Line after the title"),
                kind: OptKind::Bool,
                default: OptValue::Bool(true),
            },
        ],
        width: 260,
        items: gen_title,
    }
}

fn gen_title(v: &Values) -> Vec<Item> {
    vec![Item::Heading {
        text: text(v, "label"),
        rule: flag(v, "rule"),
    }]
}

pub(super) fn rule() -> Block {
    Block {
        id: "rule",
        title: tr!("Separator"),
        description: tr!("A line or an empty line between two blocks"),
        icon: "list-remove-symbolic",
        options: vec![
            choice_option(
                "kind",
                tr!("Kind"),
                vec![
                    ("line".into(), tr!("Line")),
                    ("stippled".into(), tr!("Dotted line")),
                    ("space".into(), tr!("Empty line")),
                ],
            ),
            BlockOption {
                id: "height",
                label: tr!("Thickness"),
                kind: OptKind::Number { min: 1, max: 10 },
                default: OptValue::Number(1),
            },
        ],
        width: 260,
        items: gen_rule,
    }
}

fn gen_rule(v: &Values) -> Vec<Item> {
    match choice(v, "kind") {
        "space" => vec![Item::Space],
        kind => vec![Item::Rule {
            dotted: kind == "stippled",
            thickness: number(v, "height").max(1) as f64,
        }],
    }
}

pub(super) fn free_text() -> Block {
    Block {
        id: "text",
        title: tr!("Free text"),
        description: tr!("Any text, with conky variables such as ${cpu} or ${time %H:%M}"),
        icon: "insert-text-symbolic",
        options: vec![
            BlockOption {
                id: "text",
                label: tr!("Text"),
                kind: OptKind::Text,
                default: OptValue::Text("${time %H:%M}".into()),
            },
            BlockOption {
                id: "bold",
                label: tr!("Bold"),
                kind: OptKind::Bool,
                default: OptValue::Bool(false),
            },
            choice_option(
                "align",
                tr!("Alignment"),
                vec![
                    ("left".into(), tr!("Left")),
                    ("center".into(), tr!("Centered")),
                    ("right".into(), tr!("Right")),
                ],
            ),
        ],
        width: 200,
        items: gen_text,
    }
}

fn gen_text(v: &Values) -> Vec<Item> {
    let text = text(v, "text");
    vec![Item::Free {
        sample: sample_text(&text),
        text,
        bold: flag(v, "bold"),
        anchor: match choice(v, "align") {
            "center" => 0.5,
            "right" => 1.0,
            _ => 0.0,
        },
    }]
}

pub(super) fn meter() -> Block {
    Block {
        id: "meter",
        title: tr!("Custom bar or graph"),
        description: tr!("A bar (value from 0 to 100) or a graph of any conky variable"),
        icon: "network-cellular-signal-excellent-symbolic",
        options: vec![
            BlockOption {
                id: "value",
                label: tr!("Conky variable"),
                kind: OptKind::Text,
                default: OptValue::Text("${cpu}".into()),
            },
            choice_option(
                "kind",
                tr!("Kind"),
                vec![("bar".into(), tr!("Bar")), ("graph".into(), tr!("Graph"))],
            ),
            BlockOption {
                id: "max",
                label: tr!("Graph maximum (0: automatic)"),
                kind: OptKind::Number { min: 0, max: 1_000_000 },
                default: OptValue::Number(0),
            },
        ],
        width: 200,
        items: gen_meter,
    }
}

fn gen_meter(v: &Values) -> Vec<Item> {
    let value = text(v, "value");
    match choice(v, "kind") {
        "graph" => vec![Item::Graph {
            value,
            max: Some(number(v, "max")).filter(|m| *m > 0).map(|m| m as f64),
        }],
        _ => vec![Item::Bar { value }],
    }
}

pub(super) fn image() -> Block {
    Block {
        id: "image",
        title: tr!("Image"),
        description: tr!("A PNG picture"),
        icon: "image-x-generic-symbolic",
        options: vec![
            BlockOption {
                id: "path",
                label: tr!("PNG file"),
                kind: OptKind::Text,
                default: OptValue::Text(String::new()),
            },
            BlockOption {
                id: "height",
                label: tr!("Height"),
                kind: OptKind::Number { min: 1, max: 4000 },
                default: OptValue::Number(100),
            },
        ],
        width: 100,
        items: gen_image,
    }
}

fn gen_image(v: &Values) -> Vec<Item> {
    vec![Item::Image {
        path: text(v, "path"),
        height: number(v, "height").max(1) as f64,
    }]
}

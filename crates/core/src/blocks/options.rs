//! Reading the values of the options, and the options shared by several elements.

use super::{BlockOption, OptKind, OptValue, Values};
use crate::tr;

pub(super) fn text(v: &Values, id: &str) -> String {
    match v.get(id) {
        Some(OptValue::Text(s)) => s.clone(),
        _ => String::new(),
    }
}

pub(super) fn choice<'a>(v: &'a Values, id: &str) -> &'a str {
    match v.get(id) {
        Some(OptValue::Choice(s)) => s,
        _ => "",
    }
}

pub(super) fn flag(v: &Values, id: &str) -> bool {
    matches!(v.get(id), Some(OptValue::Bool(true)))
}

pub(super) fn number(v: &Values, id: &str) -> i64 {
    match v.get(id) {
        Some(OptValue::Number(n)) => *n,
        _ => 0,
    }
}

pub(super) fn label_option(default: String) -> BlockOption {
    BlockOption {
        id: "label",
        label: tr!("Label"),
        kind: OptKind::Text,
        default: OptValue::Text(default),
    }
}

pub(super) fn style_option(with_graph: bool) -> BlockOption {
    let mut choices = vec![
        ("text".to_owned(), tr!("Text only")),
        ("bar".to_owned(), tr!("Text and bar")),
    ];
    if with_graph {
        choices.push(("graph".to_owned(), tr!("Text and graph")));
    }
    BlockOption {
        id: "style",
        label: tr!("Style"),
        kind: OptKind::Choice(choices),
        default: OptValue::Choice("bar".into()),
    }
}

pub(super) fn choice_option(id: &'static str, label: String, choices: Vec<(String, String)>) -> BlockOption {
    let default = choices.first().map(|(v, _)| v.clone()).unwrap_or_default();
    BlockOption {
        id,
        label,
        kind: OptKind::Choice(choices),
        default: OptValue::Choice(default),
    }
}

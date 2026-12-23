//! Catalog of elements: clock, processor, memory, disks and drives, network… Each one has
//! options and generates its content, with conky variables. The choices offered
//! (interfaces, disks, battery, sensor) are detected on the machine.
//!
//! An element and its options are described next to the function that builds its
//! items, in the file of its family. To add one: write both there, and list it
//! in [`catalog`].

mod basic;
mod clock;
mod drives;
mod gauges;
mod item;
mod options;
mod sample;
mod system;
mod weather;

use std::collections::HashMap;

pub use drives::{DF_COMMAND, Drive, SAMPLE_DF, drive_name, format_kib, parse_df};
pub use item::{Calendar, Dial, Drives, Gauge, Item, Ring, Track, Weather};
pub use sample::sample_text;
pub use weather::{weather_kind, weather_kinds};

/// Value of an option. In a file, choices and texts are strings:
/// [`Block::values_from`] puts them back in the right variant.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum OptValue {
    Bool(bool),
    Number(i64),
    Text(String),
    Choice(String),
}

/// Kind of an option, to build the right control.
#[derive(Debug, Clone)]
pub enum OptKind {
    /// (value, displayed label)
    Choice(Vec<(String, String)>),
    Bool,
    Text,
    Number {
        min: i64,
        max: i64,
    },
}

#[derive(Debug, Clone)]
pub struct BlockOption {
    pub id: &'static str,
    pub label: String,
    pub kind: OptKind,
    pub default: OptValue,
}

/// Chosen values, by option identifier.
pub type Values = HashMap<&'static str, OptValue>;

#[derive(Clone)]
pub struct Block {
    pub id: &'static str,
    pub title: String,
    pub description: String,
    /// GNOME symbolic icon.
    pub icon: &'static str,
    pub options: Vec<BlockOption>,
    /// Width suggested when adding, in pixels.
    pub width: u32,
    items: fn(&Values) -> Vec<Item>,
}

impl Block {
    /// Default values of the options.
    pub fn defaults(&self) -> Values {
        self.options.iter().map(|o| (o.id, o.default.clone())).collect()
    }

    /// Elements of the block with these values (missing options keep their default).
    pub fn items(&self, values: &Values) -> Vec<Item> {
        let mut all = self.defaults();
        all.extend(values.iter().map(|(k, v)| (*k, v.clone())));
        (self.items)(&all)
    }

    /// Values read from a file (keys and types checked against the options).
    pub fn values_from(&self, raw: &std::collections::BTreeMap<String, OptValue>) -> Values {
        let mut values = Values::new();
        for o in &self.options {
            let Some(v) = raw.get(o.id) else { continue };
            let v = match (&o.kind, v) {
                (OptKind::Choice(c), OptValue::Text(s) | OptValue::Choice(s)) if c.iter().any(|(k, _)| k == s) => {
                    OptValue::Choice(s.clone())
                }
                (OptKind::Text, OptValue::Text(s) | OptValue::Choice(s)) => OptValue::Text(s.clone()),
                (OptKind::Bool, OptValue::Bool(b)) => OptValue::Bool(*b),
                (OptKind::Number { min, max }, OptValue::Number(n)) => OptValue::Number((*n).clamp(*min, *max)),
                _ => continue,
            };
            values.insert(o.id, v);
        }
        values
    }
}

/// Catalog of elements, with the choices detected on this machine.
pub fn catalog() -> Vec<Block> {
    let mut blocks = vec![
        basic::title(),
        clock::clock(),
        clock::dial(),
        gauges::calendar(),
        weather::weather(),
        system::system(),
        system::cpu(),
        system::cores(),
        system::memory(),
        system::disk(),
        drives::drives(),
    ];
    blocks.extend(system::network());
    blocks.extend(system::battery());
    blocks.extend([
        gauges::ring(),
        system::processes(),
        basic::rule(),
        basic::free_text(),
        basic::meter(),
        basic::image(),
    ]);
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tr;

    fn block(id: &str) -> Block {
        catalog().into_iter().find(|b| b.id == id).unwrap()
    }

    #[test]
    fn every_block_has_items() {
        for b in catalog() {
            assert!(!b.items(&Values::new()).is_empty(), "{}", b.id);
        }
    }

    #[test]
    fn memory_follows_options() {
        let items = block("memory").items(&Values::new());
        assert!(matches!(&items[1], Item::Bar { value } if value == "${memperc}"));
        let mut v = Values::new();
        v.insert("swap", OptValue::Bool(false));
        v.insert("style", OptValue::Choice("graph".into()));
        let items = block("memory").items(&v);
        assert_eq!(items.len(), 2);
        assert!(matches!(&items[1], Item::Graph { max: Some(_), .. }));
    }

    #[test]
    fn cores_follow_the_count() {
        let mut v = Values::new();
        v.insert("count", OptValue::Number(2));
        v.insert("style", OptValue::Choice("text".into()));
        let items = block("cores").items(&v);
        assert_eq!(items.len(), 2);
    }

    #[test]
    fn ring_follows_options() {
        let b = block("ring");
        let Item::Ring(ring) = &b.items(&Values::new())[0] else {
            panic!()
        };
        assert_eq!((ring.start, ring.end), (-135.0, 135.0));
        assert_eq!(ring.tracks.len(), 1);
        assert_eq!(ring.text, "${cpu cpu0}%");
        assert_eq!(ring.label, tr!("CPU"));
        let mut v = Values::new();
        v.insert("inner", OptValue::Choice("mem".into()));
        v.insert("shape", OptValue::Choice("half".into()));
        v.insert("rotation", OptValue::Number(10));
        v.insert("label", OptValue::Text("Charge".into()));
        let Item::Ring(ring) = &b.items(&v)[0] else { panic!() };
        assert_eq!(ring.tracks[1].value, "${memperc}");
        assert_eq!((ring.start, ring.end, ring.half), (-80.0, 100.0, true));
        assert_eq!(ring.label, "Charge");
    }

    #[test]
    fn values_from_file_are_checked() {
        let b = block("rule");
        let mut raw = std::collections::BTreeMap::new();
        raw.insert("kind".to_owned(), OptValue::Text("stippled".into()));
        raw.insert("height".to_owned(), OptValue::Number(99));
        raw.insert("unknown".to_owned(), OptValue::Bool(true));
        raw.insert("kind2".to_owned(), OptValue::Text("x".into()));
        let v = b.values_from(&raw);
        assert_eq!(v.get("kind"), Some(&OptValue::Choice("stippled".into())));
        assert_eq!(v.get("height"), Some(&OptValue::Number(10)));
        assert_eq!(v.len(), 2);
        raw.insert("kind".to_owned(), OptValue::Text("bogus".into()));
        assert!(!b.values_from(&raw).contains_key("kind"));
    }
}

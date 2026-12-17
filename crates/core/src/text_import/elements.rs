//! Turns the pieces read into elements of the catalog.

use super::reader::Piece;
use crate::blocks::{Block, OptValue};
use crate::layout::Placed;
use crate::style::{BarStyle, GraphStyle};

impl Piece {
    /// Lowest point that counts in the height of the widget (a line has none).
    pub(super) fn bottom(&self) -> f64 {
        match self {
            Piece::Text { y, font, .. } => y + font.px * 1.25,
            Piece::Meter { y, h, .. } => y + h + 2.0,
            Piece::Image { y, h, .. } => y + h,
            Piece::Rule { .. } => 0.0,
        }
    }
}

fn element(catalog: &[Block], kind: &str) -> Option<Placed> {
    catalog.iter().find(|b| b.id == kind).map(|b| Placed::new(b, 0, 0))
}

/// Element drawing `piece`, at its place.
pub(super) fn place(piece: &Piece, catalog: &[Block]) -> Option<Placed> {
    Some(match piece {
        Piece::Text {
            x,
            y,
            width,
            anchor,
            raw,
            font,
            colour,
        } => {
            let mut e = element(catalog, "text")?;
            e.set_value("text", OptValue::Text(raw.clone()));
            e.set_value("bold", OptValue::Bool(font.bold));
            let align = if *anchor == 1.0 {
                "right"
            } else if *anchor == 0.5 {
                "center"
            } else {
                "left"
            };
            e.set_value("align", OptValue::Choice(align.into()));
            e.font = font.family.clone();
            e.size = (font.px * 10.0).round() / 10.0;
            e.colour = colour.clone();
            e.label_colour = colour.clone();
            e.x = x.round() as i32;
            e.y = y.round() as i32;
            e.width = width.round().max(20.0) as u32;
            e
        }
        Piece::Meter {
            x,
            y,
            w,
            h,
            value,
            graph,
            max,
            colours,
        } => {
            let mut e = element(catalog, "meter")?;
            e.set_value("value", OptValue::Text(value.clone()));
            e.set_value("kind", OptValue::Choice(if *graph { "graph" } else { "bar" }.into()));
            if *graph {
                e.set_value("max", OptValue::Number(*max as i64));
                e.style.graph_height = *h;
                e.style.graph = if colours.1.is_some() {
                    GraphStyle::Columns
                } else {
                    GraphStyle::Area
                };
            } else {
                e.style.bar_height = *h;
                e.style.bar = BarStyle::Flat;
            }
            // Minimum size: only the drawing counts in the height.
            e.size = 4.0;
            e.accent = colours.0.clone();
            if let Some(c2) = &colours.1 {
                e.style.accent2 = c2.clone();
            }
            e.x = x.round() as i32;
            e.y = (y - 0.4).round() as i32;
            e.width = w.round().max(10.0) as u32;
            e
        }
        Piece::Rule {
            x,
            y,
            w,
            h,
            dotted,
            colour,
        } => {
            let mut e = element(catalog, "rule")?;
            e.set_value(
                "kind",
                OptValue::Choice(if *dotted { "stippled" } else { "line" }.into()),
            );
            e.set_value("height", OptValue::Number(h.round().clamp(1.0, 10.0) as i64));
            e.size = 4.0;
            e.accent = colour.clone();
            e.x = x.round() as i32;
            e.y = (y - 2.4).round() as i32;
            e.width = w.round() as u32;
            e
        }
        Piece::Image { x, y, w, h, path } => {
            let mut e = element(catalog, "image")?;
            e.set_value("path", OptValue::Text(path.clone()));
            e.set_value("height", OptValue::Number(h.round().max(1.0) as i64));
            e.x = x.round() as i32;
            e.y = y.round() as i32;
            e.width = w.round().max(1.0) as u32;
            e
        }
    })
}

//! What an element is made of, before it is placed: lines, bars, gauges…

use super::Values;
use super::options::choice;

/// Element drawn by a block, from top to bottom. Values are conky
/// expressions (`${cpu cpu0}`), labels are text shown as is.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// Label (label colour) and value (text colour). A label
    /// containing `${` is also evaluated by conky; `label_sample`
    /// then replaces it in the preview.
    Line {
        label: String,
        value: String,
        sample: String,
        label_sample: String,
    },
    /// Bold title, followed by a line up to the right edge.
    Heading {
        text: String,
        rule: bool,
    },
    /// Large value (`size` pixels).
    Big {
        value: String,
        sample: String,
        size: f64,
    },
    /// Bar from 0 to 100.
    Bar {
        value: String,
    },
    /// History; `max`: `None` for an automatic scale.
    Graph {
        value: String,
        max: Option<f64>,
    },
    Rule {
        dotted: bool,
        thickness: f64,
    },
    /// Free text evaluated by conky; `anchor`: 0 left, 0.5 centered, 1 right.
    Free {
        text: String,
        sample: String,
        bold: bool,
        anchor: f64,
    },
    /// PNG image (absolute path, or relative to the theme folder) `height` pixels high.
    Image {
        path: String,
        height: f64,
    },
    /// Circular gauge; its diameter is the element's width.
    Ring(Ring),
    /// Analog clock; its diameter is the element's width.
    Dial(Dial),
    /// Round calendar (months, weekdays, time, hours); its diameter is the
    /// element's width.
    Calendar(Calendar),
    /// Current weather and forecast, from Open-Meteo.
    Weather(Weather),
    /// Mounted disks, those plugged in later included.
    Drives(Drives),
    Space,
}

/// List of the disks, read by the widget itself (see `drives.rs`).
#[derive(Debug, Clone, PartialEq)]
pub struct Drives {
    /// Lines kept for disks: the element has this height.
    pub rows: u32,
    pub external_only: bool,
    /// A bar under each disk.
    pub bars: bool,
    /// Dot of the accent colour before the name of the external drives.
    pub mark: bool,
    /// Name of `/`, and text when there is no disk to show.
    pub system: String,
    pub none: String,
}

/// Weather card: the place, its units and the days of forecast.
#[derive(Debug, Clone, PartialEq)]
pub struct Weather {
    /// City name, or "latitude, longitude".
    pub place: String,
    /// Fahrenheit and mph instead of Celsius and km/h.
    pub imperial: bool,
    /// Days of forecast under the current weather (0 to 7).
    pub days: u32,
    /// Place name above the card.
    pub show_place: bool,
}

/// Small gauge in the middle of the calendar dial.
#[derive(Debug, Clone, PartialEq)]
pub struct Gauge {
    pub value: String,
    pub max: f64,
    /// Short name above the value ("RAM", "/"…).
    pub label: String,
    /// Value shown (conky expression) and its sample in the preview.
    pub text: String,
    pub text_sample: String,
    /// Fill in the preview (0 to 1).
    pub sample: f64,
    /// Icon drawn instead of the label when the dial shows icons: "disk",
    /// "memory", "cpu", "temp" or "battery".
    pub icon: &'static str,
}

/// Calendar dial: ring of the months, ring of the weekdays (the current ones
/// lit), ticks of the minutes, time, gauges and the hours of the day.
#[derive(Debug, Clone, PartialEq)]
pub struct Calendar {
    pub gauges: Vec<Gauge>,
    /// Markers of the current minute and second on the ticks.
    pub seconds: bool,
    /// The 24 hours of the day as small bars, those past lit.
    pub hours: bool,
    /// 12-hour time (02:45 PM).
    pub twelve: bool,
    /// Icons in the gauges instead of their short names.
    pub icons: bool,
    /// Hour bars filled with a gradient instead of a flat colour.
    pub gradient: bool,
}

/// Analog clock face and hands.
#[derive(Debug, Clone, PartialEq)]
pub struct Dial {
    /// "classic" (numerals), "roman", "modern" (bars) or "minimal" (dots).
    pub face: String,
    /// "sword" (tapered, two facets) or "baton" (rounded).
    pub hands: String,
    pub seconds: bool,
    /// Day of the month in a window at 3 o'clock.
    pub date: bool,
    /// Tinted face (radial gradient of the accent colours).
    pub fill: bool,
    /// Small text under the center (a city…), shown as is.
    pub label: String,
}

/// Ring of a gauge: value from 0 to `max`.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub value: String,
    pub max: f64,
    /// Fill in the preview (0 to 1).
    pub sample: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ring {
    /// From largest to smallest.
    pub tracks: Vec<Track>,
    /// Angles in degrees, 0 at the top, clockwise.
    pub start: f64,
    pub end: f64,
    /// Half circle: the element is only half as tall.
    pub half: bool,
    pub thickness: f64,
    pub round: bool,
    /// Value in the center (conky expression) and its sample.
    pub text: String,
    pub text_sample: String,
    pub label: String,
}

pub(super) fn item_line(label: impl Into<String>, value: impl Into<String>, sample: impl Into<String>) -> Item {
    Item::Line {
        label: label.into(),
        value: value.into(),
        sample: sample.into(),
        label_sample: String::new(),
    }
}

pub(super) fn bar(value: impl Into<String>) -> Item {
    Item::Bar { value: value.into() }
}

pub(super) fn graph(value: impl Into<String>, max: Option<f64>) -> Item {
    Item::Graph {
        value: value.into(),
        max,
    }
}

/// Bar or graph depending on the "style" option.
pub(super) fn meter(v: &Values, value: &str, out: &mut Vec<Item>) {
    match choice(v, "style") {
        "bar" => out.push(bar(value)),
        "graph" => out.push(graph(value, Some(100.0))),
        _ => {}
    }
}

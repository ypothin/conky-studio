//! Where each piece of an element goes inside its block. Computed only here: the
//! editor preview and the script of conky place everything at the same spots.

use super::Placed;
use crate::blocks::{Block, Calendar, Dial, Drives, Gauge, Item, Track, Weather};

/// Positioned element, relative to the top-left corner of the block.
#[derive(Debug, Clone, PartialEq)]
pub enum Drawn {
    /// `y`: text baseline.
    Text {
        y: f64,
        size: f64,
        bold: bool,
        label: String,
        value: String,
        sample: String,
        label_sample: String,
        rule: bool,
        /// Value alone (without a label): 0 left, 0.5 centered, 1 right.
        anchor: f64,
    },
    /// `y`: top of the image; it fills the element's width.
    Image {
        y: f64,
        h: f64,
        path: String,
    },
    /// `y`: top of the bar.
    Bar {
        y: f64,
        h: f64,
        value: String,
    },
    Graph {
        y: f64,
        h: f64,
        value: String,
        max: Option<f64>,
    },
    /// `y`: middle of the stroke.
    Rule {
        y: f64,
        thickness: f64,
        dotted: bool,
    },
    Ring(RingGeometry),
    Dial(DialGeometry),
    Calendar(CalendarGeometry),
    Weather(WeatherGeometry),
    Drives(DrivesGeometry),
}

/// Placed list of disks. `y`: top; one row per disk: its line of text (size
/// `s`), then its bar (`bar_h` high) if any.
#[derive(Debug, Clone, PartialEq)]
pub struct DrivesGeometry {
    pub y: f64,
    pub s: f64,
    pub row_h: f64,
    pub bar_h: f64,
    pub drives: Drives,
}

/// Placed weather card. `y`: top; sizes in pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct WeatherGeometry {
    pub y: f64,
    pub weather: Weather,
    /// Text size.
    pub s: f64,
    /// Height of the place name line (0 when hidden).
    pub place_h: f64,
    /// Side of the big icon.
    pub icon: f64,
    /// Side of the icons of the forecast.
    pub day_icon: f64,
}

/// Placed calendar dial: center relative to the block, radius.
#[derive(Debug, Clone, PartialEq)]
pub struct CalendarGeometry {
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
    pub gauges: Vec<Gauge>,
    pub seconds: bool,
    pub hours: bool,
    pub twelve: bool,
    pub icons: bool,
    pub gradient: bool,
}

/// Placed analog clock: center relative to the block, radius.
#[derive(Debug, Clone, PartialEq)]
pub struct DialGeometry {
    pub cx: f64,
    pub cy: f64,
    pub r: f64,
    pub face: String,
    pub hands: String,
    pub seconds: bool,
    pub date: bool,
    pub fill: bool,
    pub label: String,
    pub label_size: f64,
}

/// Placed gauge: center relative to the block, radii, texts around the center.
#[derive(Debug, Clone, PartialEq)]
pub struct RingGeometry {
    pub cx: f64,
    pub cy: f64,
    /// Radius (middle of the stroke) of each ring, from largest to smallest.
    pub radii: Vec<f64>,
    pub tracks: Vec<Track>,
    pub thickness: f64,
    /// Angles in degrees, 0 at the top, clockwise.
    pub start: f64,
    pub end: f64,
    pub round: bool,
    pub text: String,
    pub text_sample: String,
    pub text_size: f64,
    /// Baselines, relative to the center.
    pub text_y: f64,
    pub label: String,
    pub label_size: f64,
    pub label_y: f64,
}

/// Elements of the block placed from top to bottom, and total height.
pub fn geometry(placed: &Placed, block: &Block) -> (Vec<Drawn>, f64) {
    let s = placed.size.max(4.0);
    let mut top = 0.0;
    let mut out = Vec::new();
    for item in block.items(&placed.values(block)) {
        match item {
            Item::Line {
                label,
                value,
                sample,
                label_sample,
            } => {
                out.push(Drawn::Text {
                    y: top + s,
                    size: s,
                    bold: false,
                    label,
                    value,
                    sample,
                    label_sample,
                    rule: false,
                    anchor: 0.0,
                });
                top += s * 1.45;
            }
            Item::Heading { text, rule } => {
                out.push(Drawn::Text {
                    y: top + s,
                    size: s,
                    bold: true,
                    label: text,
                    value: String::new(),
                    sample: String::new(),
                    label_sample: String::new(),
                    rule,
                    anchor: 0.0,
                });
                top += s * 1.45;
            }
            Item::Big { value, sample, size } => {
                let size = size.max(4.0);
                out.push(Drawn::Text {
                    y: top + size * 0.95,
                    size,
                    bold: false,
                    label: String::new(),
                    value,
                    sample,
                    label_sample: String::new(),
                    rule: false,
                    anchor: 0.0,
                });
                top += size * 1.2;
            }
            Item::Bar { value } => {
                let h = if placed.style.bar_height > 0.0 {
                    placed.style.bar_height
                } else {
                    (s * 0.45).max(3.0)
                };
                out.push(Drawn::Bar {
                    y: top + s * 0.1,
                    h,
                    value,
                });
                top += h + s * 0.5;
            }
            Item::Graph { value, max } => {
                let h = if placed.style.graph_height > 0.0 {
                    placed.style.graph_height
                } else {
                    s * 2.4
                };
                out.push(Drawn::Graph {
                    y: top + s * 0.1,
                    h,
                    value,
                    max,
                });
                top += h + s * 0.45;
            }
            Item::Rule { dotted, thickness } => {
                out.push(Drawn::Rule {
                    y: top + s * 0.6,
                    thickness,
                    dotted,
                });
                top += s * 1.2;
            }
            Item::Space => top += s,
            Item::Free {
                text,
                sample,
                bold,
                anchor,
            } => {
                out.push(Drawn::Text {
                    y: top + s,
                    size: s,
                    bold,
                    label: String::new(),
                    value: text,
                    sample,
                    label_sample: String::new(),
                    rule: false,
                    anchor,
                });
                top += s * 1.25;
            }
            Item::Image { path, height } => {
                out.push(Drawn::Image {
                    y: top,
                    h: height,
                    path,
                });
                top += height;
            }
            Item::Ring(ring) => {
                let d = f64::from(placed.width).max(20.0);
                let th = ring.thickness.clamp(1.0, d / 4.0);
                let gap = (th * 0.3).max(2.0);
                let radii: Vec<f64> = (0..ring.tracks.len())
                    .map(|i| d / 2.0 - th / 2.0 - i as f64 * (th + gap))
                    .filter(|r| *r > th / 2.0)
                    .collect();
                let (text_size, label_size) = (s * 1.4, s * 0.85);
                let has_text = !ring.text.is_empty();
                let has_label = !ring.label.is_empty();
                let (text_y, label_y, height) = if ring.half {
                    // Value just above the center line, label below.
                    (
                        -th * 0.3,
                        label_size * 1.2,
                        d / 2.0 + th / 2.0 + if has_label { label_size * 1.6 } else { 0.0 },
                    )
                } else {
                    let total =
                        if has_text { text_size } else { 0.0 } + if has_label { label_size * 1.25 } else { 0.0 };
                    let text_y = -total / 2.0 + text_size * 0.85;
                    let label_y = if has_text {
                        text_y + label_size * 1.35
                    } else {
                        label_size * 0.35
                    };
                    (text_y, label_y, d)
                };
                out.push(Drawn::Ring(RingGeometry {
                    cx: d / 2.0,
                    cy: top + d / 2.0,
                    tracks: ring.tracks.into_iter().take(radii.len()).collect(),
                    radii,
                    thickness: th,
                    start: ring.start,
                    end: ring.end,
                    round: ring.round,
                    text: ring.text,
                    text_sample: ring.text_sample,
                    text_size,
                    text_y,
                    label: ring.label,
                    label_size,
                    label_y,
                }));
                top += height;
            }
            Item::Dial(Dial {
                face,
                hands,
                seconds,
                date,
                fill,
                label,
            }) => {
                let d = f64::from(placed.width).max(40.0);
                out.push(Drawn::Dial(DialGeometry {
                    cx: d / 2.0,
                    cy: top + d / 2.0,
                    r: d / 2.0,
                    face,
                    hands,
                    seconds,
                    date,
                    fill,
                    label,
                    label_size: (s * 0.85).min(d * 0.07).max(6.0),
                }));
                top += d;
            }
            Item::Calendar(Calendar {
                gauges,
                seconds,
                hours,
                twelve,
                icons,
                gradient,
            }) => {
                let d = f64::from(placed.width).max(80.0);
                out.push(Drawn::Calendar(CalendarGeometry {
                    cx: d / 2.0,
                    cy: top + d / 2.0,
                    r: d / 2.0,
                    gauges,
                    seconds,
                    hours,
                    twelve,
                    icons,
                    gradient,
                }));
                top += d;
            }
            Item::Drives(drives) => {
                let bar_h = if drives.bars {
                    if placed.style.bar_height > 0.0 {
                        placed.style.bar_height
                    } else {
                        (s * 0.45).max(3.0)
                    }
                } else {
                    0.0
                };
                // As a line, then a bar.
                let row_h = s * 1.45 + if drives.bars { bar_h + s * 0.5 } else { 0.0 };
                let height = row_h * f64::from(drives.rows);
                out.push(Drawn::Drives(DrivesGeometry {
                    y: top,
                    s,
                    row_h,
                    bar_h,
                    drives,
                }));
                top += height;
            }
            Item::Weather(weather) => {
                let w = f64::from(placed.width).max(60.0);
                let place_h = if weather.show_place { s * 1.6 } else { 0.0 };
                let icon = (w * 0.3).clamp(32.0, 120.0);
                let days = f64::from(weather.days);
                let day_icon = if days > 0.0 {
                    (w / days * 0.5).clamp(16.0, 48.0)
                } else {
                    0.0
                };
                let forecast = if days > 0.0 { s * 3.5 + day_icon } else { 0.0 };
                out.push(Drawn::Weather(WeatherGeometry {
                    y: top,
                    weather,
                    s,
                    place_h,
                    icon,
                    day_icon,
                }));
                top += place_h + icon + forecast;
            }
        }
    }
    (out, top.ceil())
}

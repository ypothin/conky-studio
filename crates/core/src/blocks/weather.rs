//! Weather card, from Open-Meteo.

use super::item::*;
use super::options::*;
use super::{Block, BlockOption, OptKind, OptValue, Values};
use crate::tr;

/// Kinds of weather drawn, with their description: (kind, text).
pub fn weather_kinds() -> Vec<(&'static str, String)> {
    vec![
        ("clear", tr!("Clear sky")),
        ("partly", tr!("Partly cloudy")),
        ("cloudy", tr!("Cloudy")),
        ("fog", tr!("Fog")),
        ("drizzle", tr!("Drizzle")),
        ("rain", tr!("Rain")),
        ("snow", tr!("Snow")),
        ("storm", tr!("Thunderstorm")),
        ("wait", tr!("Waiting for the weather…")),
    ]
}

/// Kind of weather of a WMO code, as Open-Meteo gives it.
pub fn weather_kind(code: u32) -> &'static str {
    match code {
        0 => "clear",
        1 | 2 => "partly",
        3 => "cloudy",
        45 | 48 => "fog",
        51..=57 => "drizzle",
        61..=67 | 80..=82 => "rain",
        71..=77 | 85 | 86 => "snow",
        95..=99 => "storm",
        _ => "cloudy",
    }
}

pub(super) fn weather() -> Block {
    Block {
        id: "weather",
        title: tr!("Weather"),
        description: tr!("Current weather and forecast (Open-Meteo, needs curl and Internet)"),
        icon: "weather-few-clouds-symbolic",
        options: vec![
            BlockOption {
                id: "place",
                label: tr!("City (or latitude, longitude)"),
                kind: OptKind::Text,
                default: OptValue::Text("Paris".into()),
            },
            choice_option(
                "units",
                tr!("Units"),
                vec![("metric".into(), tr!("°C, km/h")), ("imperial".into(), tr!("°F, mph"))],
            ),
            BlockOption {
                id: "days",
                label: tr!("Days of forecast"),
                kind: OptKind::Number { min: 0, max: 7 },
                default: OptValue::Number(4),
            },
            BlockOption {
                id: "show_place",
                label: tr!("Show the city name"),
                kind: OptKind::Bool,
                default: OptValue::Bool(true),
            },
        ],
        width: 300,
        items: gen_weather,
    }
}

fn gen_weather(v: &Values) -> Vec<Item> {
    vec![Item::Weather(Weather {
        place: text(v, "place").trim().to_owned(),
        imperial: choice(v, "units") == "imperial",
        days: number(v, "days").clamp(0, 7) as u32,
        show_place: flag(v, "show_place"),
    })]
}

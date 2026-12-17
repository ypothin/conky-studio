//! Palette of ready-made blocks for `conky.text`: clock, CPU,
//! memory, disks, network… Each block has options and generates its conky
//! text. The choices offered (interfaces, disks, battery, sensor) are
//! detected on the machine.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::tr;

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

fn text(v: &Values, id: &str) -> String {
    match v.get(id) {
        Some(OptValue::Text(s)) => s.clone(),
        _ => String::new(),
    }
}

fn choice<'a>(v: &'a Values, id: &str) -> &'a str {
    match v.get(id) {
        Some(OptValue::Choice(s)) => s,
        _ => "",
    }
}

fn flag(v: &Values, id: &str) -> bool {
    matches!(v.get(id), Some(OptValue::Bool(true)))
}

fn number(v: &Values, id: &str) -> i64 {
    match v.get(id) {
        Some(OptValue::Number(n)) => *n,
        _ => 0,
    }
}

fn label_option(default: String) -> BlockOption {
    BlockOption {
        id: "label",
        label: tr!("Label"),
        kind: OptKind::Text,
        default: OptValue::Text(default),
    }
}

fn style_option(with_graph: bool) -> BlockOption {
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

fn choice_option(id: &'static str, label: String, choices: Vec<(String, String)>) -> BlockOption {
    let default = choices.first().map(|(v, _)| v.clone()).unwrap_or_default();
    BlockOption {
        id,
        label,
        kind: OptKind::Choice(choices),
        default: OptValue::Choice(default),
    }
}

// ——— Detection ———

/// Network interfaces, the one of the default route first.
pub fn network_interfaces() -> Vec<String> {
    let mut list: Vec<String> = fs::read_dir("/sys/class/net")
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n != "lo")
                .collect()
        })
        .unwrap_or_default();
    list.sort();
    let default = fs::read_to_string("/proc/net/route").ok().and_then(|routes| {
        routes.lines().skip(1).find_map(|l| {
            let mut cols = l.split_whitespace();
            let iface = cols.next()?;
            (cols.next()? == "00000000").then(|| iface.to_owned())
        })
    });
    if let Some(d) = default
        && let Some(i) = list.iter().position(|n| *n == d)
    {
        let d = list.remove(i);
        list.insert(0, d);
    }
    list
}

/// Mount points of real file systems.
pub fn mount_points() -> Vec<String> {
    const TYPES: &[&str] = &[
        "ext4", "ext3", "xfs", "btrfs", "vfat", "f2fs", "ntfs3", "ntfs", "exfat", "zfs",
    ];
    let mut list = Vec::new();
    if let Ok(mounts) = fs::read_to_string("/proc/mounts") {
        for l in mounts.lines() {
            let cols: Vec<&str> = l.split_whitespace().collect();
            if let [_, mount, kind, ..] = cols.as_slice()
                && TYPES.contains(kind)
                && !mount.starts_with("/snap")
                && !mount.starts_with("/var/lib/")
                && !list.iter().any(|m| m == mount)
            {
                // Spaces are written "\040" in /proc/mounts.
                list.push(mount.replace("\\040", " "));
            }
        }
    }
    if list.is_empty() {
        list.push("/".into());
    }
    list
}

/// Batteries (BAT0…).
pub fn batteries() -> Vec<String> {
    let mut list: Vec<String> = fs::read_dir("/sys/class/power_supply")
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.starts_with("BAT"))
                .collect()
        })
        .unwrap_or_default();
    list.sort();
    list
}

/// CPU temperature sensor (hwmon name), if known.
pub fn cpu_sensor() -> Option<String> {
    const KNOWN: &[&str] = &["coretemp", "k10temp", "zenpower", "cpu_thermal", "acpitz"];
    let names: Vec<String> = fs::read_dir("/sys/class/hwmon")
        .ok()?
        .flatten()
        .filter_map(|e| fs::read_to_string(e.path().join("name")).ok())
        .map(|n| n.trim().to_owned())
        .collect();
    KNOWN
        .iter()
        .find(|k| names.iter().any(|n| n == *k))
        .map(|k| (*k).to_owned())
}

fn cpu_count() -> i64 {
    std::thread::available_parallelism().map_or(4, |n| n.get() as i64)
}

fn has(path: &str) -> bool {
    Path::new(path).exists()
}

// ——— Elements ———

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
    Space,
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

/// Source of a gauge: (expression, maximum, label, center text, sample).
fn ring_source(id: &str) -> Option<(String, f64, String, String, f64)> {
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
fn ring_sources() -> Vec<(String, String)> {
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

fn item_line(label: impl Into<String>, value: impl Into<String>, sample: impl Into<String>) -> Item {
    Item::Line {
        label: label.into(),
        value: value.into(),
        sample: sample.into(),
        label_sample: String::new(),
    }
}

fn bar(value: impl Into<String>) -> Item {
    Item::Bar { value: value.into() }
}

fn graph(value: impl Into<String>, max: Option<f64>) -> Item {
    Item::Graph {
        value: value.into(),
        max,
    }
}

/// Bar or graph depending on the "style" option.
fn meter(v: &Values, value: &str, out: &mut Vec<Item>) {
    match choice(v, "style") {
        "bar" => out.push(bar(value)),
        "graph" => out.push(graph(value, Some(100.0))),
        _ => {}
    }
}

fn gen_title(v: &Values) -> Vec<Item> {
    vec![Item::Heading {
        text: text(v, "label"),
        rule: flag(v, "rule"),
    }]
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

/// Short name of a gauge source, for the small gauges of the calendar.
fn short_label(id: &str) -> String {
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
            })
        })
        .collect();
    vec![Item::Calendar(Calendar {
        gauges,
        seconds: flag(v, "seconds"),
        hours: flag(v, "hours"),
        twelve: choice(v, "format") == "12h",
    })]
}

fn gen_weather(v: &Values) -> Vec<Item> {
    vec![Item::Weather(Weather {
        place: text(v, "place").trim().to_owned(),
        imperial: choice(v, "units") == "imperial",
        days: number(v, "days").clamp(0, 7) as u32,
        show_place: flag(v, "show_place"),
    })]
}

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

fn gen_system(v: &Values) -> Vec<Item> {
    let mut items = vec![item_line(text(v, "label"), "${nodename}", "fedora")];
    if flag(v, "kernel") {
        items.push(item_line(tr!("Kernel"), "${kernel}", "6.12.0"));
    }
    items.push(item_line(tr!("Uptime"), "${uptime_short}", "2h 14m"));
    items
}

fn gen_cpu(v: &Values) -> Vec<Item> {
    let mut items = vec![item_line(text(v, "label"), "${cpu cpu0}%", "12%")];
    meter(v, "${cpu cpu0}", &mut items);
    if flag(v, "freq") {
        items.push(item_line(tr!("Frequency"), "${freq_g 1} GHz", "2.40 GHz"));
    }
    let sensor = choice(v, "sensor");
    if !sensor.is_empty() {
        items.push(item_line(
            tr!("Temperature"),
            format!("${{hwmon {sensor} temp 1}}°C"),
            "45°C",
        ));
    }
    items
}

fn gen_cores(v: &Values) -> Vec<Item> {
    let bars = choice(v, "style") == "bar";
    let mut items = Vec::new();
    for i in 1..=number(v, "count").max(1) {
        items.push(item_line(tr!("Core {}", i), format!("${{cpu cpu{i}}}%"), "8%"));
        if bars {
            items.push(bar(format!("${{cpu cpu{i}}}")));
        }
    }
    items
}

fn gen_memory(v: &Values) -> Vec<Item> {
    let mut items = vec![item_line(text(v, "label"), "${mem} / ${memmax}", "4.2GiB / 16.0GiB")];
    meter(v, "${memperc}", &mut items);
    if flag(v, "swap") {
        items.push(item_line(tr!("Swap"), "${swap} / ${swapmax}", "0B / 8.0GiB"));
        if choice(v, "style") == "bar" {
            items.push(bar("${swapperc}"));
        }
    }
    items
}

fn gen_disk(v: &Values) -> Vec<Item> {
    let mount = choice(v, "mount");
    let label = match text(v, "label") {
        l if l.is_empty() => mount.to_owned(),
        l => l,
    };
    let mut items = vec![item_line(
        label,
        format!("${{fs_used {mount}}} / ${{fs_size {mount}}}"),
        "120GiB / 500GiB",
    )];
    if choice(v, "style") == "bar" {
        items.push(bar(format!("${{fs_used_perc {mount}}}")));
    }
    if flag(v, "io") {
        items.push(item_line(
            tr!("Read / write"),
            "${diskio_read} / ${diskio_write}",
            "1.2MiB / 300KiB",
        ));
    }
    items
}

fn gen_network(v: &Values) -> Vec<Item> {
    let iface = choice(v, "iface");
    let graphs = choice(v, "style") == "graph";
    let mut items = Vec::new();
    let title = text(v, "label");
    if !title.is_empty() {
        items.push(Item::Heading {
            text: title,
            rule: false,
        });
    }
    if flag(v, "address") {
        items.push(item_line(tr!("Address"), format!("${{addr {iface}}}"), "192.168.1.10"));
    }
    items.push(item_line(tr!("Down"), format!("${{downspeed {iface}}}"), "2.9KiB"));
    if graphs {
        items.push(graph(format!("${{downspeedf {iface}}}"), None));
    }
    items.push(item_line(tr!("Up"), format!("${{upspeed {iface}}}"), "1.1KiB"));
    if graphs {
        items.push(graph(format!("${{upspeedf {iface}}}"), None));
    }
    if flag(v, "totals") {
        items.push(item_line(
            tr!("Total"),
            format!("↓ ${{totaldown {iface}}}  ↑ ${{totalup {iface}}}"),
            "↓ 1.2GiB  ↑ 300MiB",
        ));
    }
    items
}

fn gen_battery(v: &Values) -> Vec<Item> {
    let bat = choice(v, "battery");
    let mut items = vec![item_line(
        text(v, "label"),
        format!("${{battery_percent {bat}}}%"),
        "79%",
    )];
    if choice(v, "style") == "bar" {
        items.push(bar(format!("${{battery_percent {bat}}}")));
    }
    if flag(v, "time") {
        items.push(item_line(
            tr!("Remaining"),
            format!("${{battery_time {bat}}}"),
            "3h 12m",
        ));
    }
    items
}

fn gen_processes(v: &Values) -> Vec<Item> {
    let (kind, value, unit, sample) = match choice(v, "sort") {
        "mem" => ("top_mem", "mem_res", "", "512MiB"),
        _ => ("top", "cpu", "%", "3,2%"),
    };
    let mut items = Vec::new();
    let title = text(v, "label");
    if !title.is_empty() {
        items.push(Item::Heading {
            text: title,
            rule: false,
        });
    }
    let samples = [
        "firefox",
        "gnome-shell",
        "conky",
        "Xwayland",
        "ptyxis",
        "systemd",
        "pipewire",
        "nautilus",
        "bash",
        "dbus",
    ];
    for i in 1..=number(v, "count").clamp(1, 10) {
        // The process name is used as the label (evaluated by conky).
        items.push(Item::Line {
            label: format!("${{{kind} name {i}}}"),
            value: format!("${{{kind} {value} {i}}}{unit}"),
            sample: sample.into(),
            label_sample: samples[(i - 1) as usize].into(),
        });
    }
    items
}

fn gen_text(v: &Values) -> Vec<Item> {
    let text = self::text(v, "text");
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

fn gen_image(v: &Values) -> Vec<Item> {
    vec![Item::Image {
        path: text(v, "path"),
        height: number(v, "height").max(1) as f64,
    }]
}

/// Sample value of a conky variable, for the preview.
fn sample_var(name: &str, args: &str) -> String {
    match name {
        "time" | "utime" => {
            let fmt = if args.trim().is_empty() {
                "%a %b %d %H:%M:%S %Y"
            } else {
                args.trim()
            };
            let mut out = String::new();
            let mut chars = fmt.chars();
            while let Some(c) = chars.next() {
                if c != '%' {
                    out.push(c);
                    continue;
                }
                out.push_str(match chars.next() {
                    Some('H') => "14",
                    Some('I') => "02",
                    Some('M') => "05",
                    Some('S') => "09",
                    Some('p') => "PM",
                    Some('A') => "Thursday",
                    Some('a') => "Thu",
                    Some('B') => "December",
                    Some('b') | Some('h') => "Dec",
                    Some('d') | Some('e') => "10",
                    Some('m') => "12",
                    Some('Y') => "2026",
                    Some('y') => "26",
                    Some('j') => "344",
                    Some('x') | Some('D') => "12/10/26",
                    Some('X') | Some('T') => "14:05:09",
                    Some('R') => "14:05",
                    Some('F') => "2026-12-10",
                    Some('c') => "Thu Dec 10 14:05:09 2026",
                    Some('Z') => "CET",
                    Some('%') => "%",
                    _ => "",
                });
            }
            out
        }
        "cpu" | "memperc" | "swapperc" | "battery_percent" | "fs_used_perc" | "fs_free_perc" | "loadavg" => "12".into(),
        "acpitemp" | "hwmon" | "platform" | "nvidia" => "42".into(),
        "mem" | "memmax" | "swap" | "swapmax" | "fs_used" | "fs_size" | "fs_free" | "memeasyfree" => "4.2GiB".into(),
        "downspeed" | "upspeed" | "diskio" | "diskio_read" | "diskio_write" => "12KiB".into(),
        "downspeedf" | "upspeedf" => "12.0".into(),
        "nodename" | "nodename_short" => "fedora".into(),
        "kernel" => "6.12".into(),
        "sysname" => "Linux".into(),
        "uptime" | "uptime_short" => "1d 2h".into(),
        "freq" | "freq_g" => "2.4".into(),
        "addr" => "192.168.1.10".into(),
        "iface" => "wlan0".into(),
        "processes" | "running_processes" | "threads" => "321".into(),
        "top" | "top_mem" => "firefox".into(),
        n if n.starts_with("exec") || n.starts_with("lua") => "…".into(),
        n => n.into(),
    }
}

/// Preview text: each variable replaced with a sample; the
/// conditions (`${if_…}`, `${else}`, `${endif}`) and the font or
/// colour changes disappear.
pub fn sample_text(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('$') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        if let Some(r) = rest.strip_prefix('$') {
            out.push('$');
            rest = r;
        } else if rest.starts_with('{') {
            let mut depth = 0;
            let mut end = rest.len();
            for (j, c) in rest.char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = j;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let inner = &rest[1..end.max(1)];
            let (name, args) = inner.split_once(char::is_whitespace).unwrap_or((inner, ""));
            let silent = name.starts_with("if_")
                || matches!(
                    name,
                    "else" | "endif" | "font" | "color" | "voffset" | "offset" | "goto" | "alignr" | "alignc" | "tab"
                )
                || name.starts_with("color");
            if let Some(sample) = crate::variables::sample_of(&format!("${{{inner}}}")) {
                out.push_str(sample);
            } else if !silent {
                out.push_str(&sample_var(name, args));
            }
            rest = rest.get(end + 1..).unwrap_or("");
        } else {
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            out.push_str(&sample_var(&rest[..end], ""));
            rest = &rest[end..];
        }
    }
    out.push_str(rest);
    out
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

/// Catalogue of blocks, with the choices detected on this machine.
pub fn catalog() -> Vec<Block> {
    let ifaces: Vec<(String, String)> = network_interfaces().into_iter().map(|i| (i.clone(), i)).collect();
    let mounts: Vec<(String, String)> = mount_points().into_iter().map(|m| (m.clone(), m)).collect();
    let bats: Vec<(String, String)> = batteries().into_iter().map(|b| (b.clone(), b)).collect();
    let mut sensors = vec![(String::new(), tr!("Do not show"))];
    if let Some(s) = cpu_sensor() {
        sensors.insert(0, (s.clone(), s));
    }

    let mut blocks = vec![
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
        },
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
        },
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
        },
        {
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
                ],
                width: 320,
                items: gen_calendar,
            }
        },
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
        },
        Block {
            id: "system",
            title: tr!("System"),
            description: tr!("Computer name, kernel and uptime"),
            icon: "computer-symbolic",
            options: vec![
                label_option(tr!("Host")),
                BlockOption {
                    id: "kernel",
                    label: tr!("Show the kernel"),
                    kind: OptKind::Bool,
                    default: OptValue::Bool(true),
                },
            ],
            width: 260,
            items: gen_system,
        },
        Block {
            id: "cpu",
            title: tr!("Processor"),
            description: tr!("Total CPU usage, frequency and temperature"),
            icon: "power-profile-performance-symbolic",
            options: vec![
                label_option(tr!("CPU")),
                style_option(true),
                BlockOption {
                    id: "freq",
                    label: tr!("Show the frequency"),
                    kind: OptKind::Bool,
                    default: OptValue::Bool(true),
                },
                choice_option("sensor", tr!("Temperature sensor"), sensors),
            ],
            width: 260,
            items: gen_cpu,
        },
        Block {
            id: "cores",
            title: tr!("Processor cores"),
            description: tr!("Usage of each core"),
            icon: "view-grid-symbolic",
            options: vec![
                BlockOption {
                    id: "count",
                    label: tr!("Number of cores"),
                    kind: OptKind::Number { min: 1, max: 256 },
                    default: OptValue::Number(cpu_count()),
                },
                style_option(false),
            ],
            width: 260,
            items: gen_cores,
        },
        Block {
            id: "memory",
            title: tr!("Memory"),
            description: tr!("RAM used, and swap"),
            icon: "drive-multidisk-symbolic",
            options: vec![
                label_option(tr!("RAM")),
                style_option(true),
                BlockOption {
                    id: "swap",
                    label: tr!("Show the swap"),
                    kind: OptKind::Bool,
                    default: OptValue::Bool(true),
                },
            ],
            width: 260,
            items: gen_memory,
        },
        Block {
            id: "disk",
            title: tr!("Disk"),
            description: tr!("Space used on a disk, and activity"),
            icon: "drive-harddisk-symbolic",
            options: vec![
                choice_option("mount", tr!("Disk"), mounts),
                label_option(String::new()),
                style_option(false),
                BlockOption {
                    id: "io",
                    label: tr!("Show the disk activity"),
                    kind: OptKind::Bool,
                    default: OptValue::Bool(false),
                },
            ],
            width: 260,
            items: gen_disk,
        },
    ];
    if !ifaces.is_empty() {
        blocks.push(Block {
            id: "network",
            title: tr!("Network"),
            description: tr!("Download and upload speed of an interface"),
            icon: "network-transmit-receive-symbolic",
            options: vec![
                choice_option("iface", tr!("Interface"), ifaces),
                label_option(tr!("NETWORK")),
                choice_option(
                    "style",
                    tr!("Style"),
                    vec![
                        ("text".into(), tr!("Text only")),
                        ("graph".into(), tr!("Text and graph")),
                    ],
                ),
                BlockOption {
                    id: "address",
                    label: tr!("Show the IP address"),
                    kind: OptKind::Bool,
                    default: OptValue::Bool(true),
                },
                BlockOption {
                    id: "totals",
                    label: tr!("Show the totals"),
                    kind: OptKind::Bool,
                    default: OptValue::Bool(false),
                },
            ],
            width: 260,
            items: gen_network,
        });
    }
    if !bats.is_empty() || has("/sys/class/power_supply/BAT0") {
        blocks.push(Block {
            id: "battery",
            title: tr!("Battery"),
            description: tr!("Charge level and remaining time"),
            icon: "battery-symbolic",
            options: vec![
                choice_option("battery", tr!("Battery"), bats),
                label_option(tr!("Battery")),
                style_option(false),
                BlockOption {
                    id: "time",
                    label: tr!("Show the remaining time"),
                    kind: OptKind::Bool,
                    default: OptValue::Bool(true),
                },
            ],
            width: 260,
            items: gen_battery,
        });
    }
    let mut inner = vec![(String::new(), tr!("None"))];
    let sources = ring_sources();
    inner.extend(sources.iter().cloned());
    blocks.push(Block {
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
    });
    blocks.push(Block {
        id: "processes",
        title: tr!("Top processes"),
        description: tr!("The programs using the most CPU or memory"),
        icon: "view-list-symbolic",
        options: vec![
            label_option(tr!("PROCESSES")),
            choice_option(
                "sort",
                tr!("Sort by"),
                vec![("cpu".into(), tr!("Processor")), ("mem".into(), tr!("Memory"))],
            ),
            BlockOption {
                id: "count",
                label: tr!("Number of processes"),
                kind: OptKind::Number { min: 1, max: 10 },
                default: OptValue::Number(5),
            },
        ],
        width: 260,
        items: gen_processes,
    });
    blocks.push(Block {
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
    });
    blocks.push(Block {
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
    });
    blocks.push(Block {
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
    });
    blocks.push(Block {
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
    });
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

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

//! System, processor, memory, disks, network, battery and processes.

use super::item::*;
use super::options::*;
use super::{Block, BlockOption, OptKind, OptValue, Values};
use crate::machine::*;
use crate::tr;

pub(super) fn system() -> Block {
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

pub(super) fn cpu() -> Block {
    let sensors = match cpu_sensor() {
        Some(s) => vec![(s.clone(), s), (String::new(), tr!("Do not show"))],
        None => vec![(String::new(), tr!("Do not show"))],
    };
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
    }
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

pub(super) fn cores() -> Block {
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
    }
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

pub(super) fn memory() -> Block {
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
    }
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

pub(super) fn disk() -> Block {
    let mounts: Vec<(String, String)> = mount_points().into_iter().map(|v| (v.clone(), v)).collect();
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
    }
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

/// Not offered on a machine without one.
pub(super) fn network() -> Option<Block> {
    let ifaces: Vec<(String, String)> = network_interfaces().into_iter().map(|v| (v.clone(), v)).collect();
    (!ifaces.is_empty()).then(|| Block {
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
    })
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

/// Not offered on a machine without one.
pub(super) fn battery() -> Option<Block> {
    let bats: Vec<(String, String)> = batteries().into_iter().map(|v| (v.clone(), v)).collect();
    (!bats.is_empty() || has("/sys/class/power_supply/BAT0")).then(|| Block {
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
    })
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

pub(super) fn processes() -> Block {
    Block {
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
    }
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

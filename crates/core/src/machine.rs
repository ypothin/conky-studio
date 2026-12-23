//! What this machine offers: interfaces, disks, batteries, sensor, cores.

use std::fs;
use std::path::Path;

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

/// Graphics card whose usage can be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Gpu {
    /// Through `nvidia-smi` (conky's own NVIDIA support is often left out).
    Nvidia,
    /// AMD: usage file of the card, and its hwmon sensor.
    Amd { busy: String },
}

pub fn gpu() -> Option<Gpu> {
    if command_exists("nvidia-smi") && has("/proc/driver/nvidia") {
        return Some(Gpu::Nvidia);
    }
    let mut cards: Vec<_> = fs::read_dir("/sys/class/drm")
        .ok()?
        .flatten()
        .map(|e| e.path())
        .collect();
    cards.sort();
    cards
        .into_iter()
        .map(|c| c.join("device/gpu_busy_percent"))
        .find(|p| p.is_file())
        .map(|p| Gpu::Amd {
            busy: p.to_string_lossy().into_owned(),
        })
}

/// Is this program in the PATH?
pub fn command_exists(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|d| d.join(name).is_file()))
}

/// Has the hwmon sensor of this name?
pub fn has_sensor(name: &str) -> bool {
    fs::read_dir("/sys/class/hwmon").is_ok_and(|d| {
        d.flatten()
            .any(|e| fs::read_to_string(e.path().join("name")).is_ok_and(|n| n.trim() == name))
    })
}

pub(crate) fn cpu_count() -> i64 {
    std::thread::available_parallelism().map_or(4, |n| n.get() as i64)
}

pub(crate) fn has(path: &str) -> bool {
    Path::new(path).exists()
}

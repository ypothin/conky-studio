//! Disks and external drives: every mounted disk, those plugged in later
//! included. conky has no variable for a list that changes, so the widget reads
//! `df` itself (see `drives` in `data/layout.lua`): the rules below are the
//! same there.

use super::item::{Drives, Item};
use super::options::{choice, flag, label_option, number, style_option, text};
use super::{Block, BlockOption, OptKind, OptValue, Values};
use crate::tr;

pub(super) fn drives() -> Block {
    Block {
        id: "drives",
        title: tr!("Disks and drives"),
        description: tr!("Space used on each disk, external drives included as soon as they are plugged in"),
        icon: "drive-removable-media-symbolic",
        options: vec![
            label_option(tr!("DISKS")),
            BlockOption {
                id: "which",
                label: tr!("Disks shown"),
                kind: OptKind::Choice(vec![
                    ("all".into(), tr!("All the disks")),
                    ("external".into(), tr!("External drives only")),
                ]),
                default: OptValue::Choice("all".into()),
            },
            BlockOption {
                id: "rows",
                label: tr!("Disks at most"),
                kind: OptKind::Number { min: 1, max: 12 },
                default: OptValue::Number(4),
            },
            style_option(false),
            BlockOption {
                id: "mark",
                label: tr!("Mark the external drives"),
                kind: OptKind::Bool,
                default: OptValue::Bool(true),
            },
        ],
        width: 260,
        items: gen_drives,
    }
}

fn gen_drives(v: &Values) -> Vec<Item> {
    let mut items = Vec::new();
    let title = text(v, "label");
    if !title.is_empty() {
        items.push(Item::Heading {
            text: title,
            rule: false,
        });
    }
    items.push(Item::Drives(Drives {
        rows: number(v, "rows").clamp(1, 12) as u32,
        external_only: choice(v, "which") == "external",
        bars: choice(v, "style") == "bar",
        mark: flag(v, "mark"),
        system: tr!("System"),
        none: tr!("No external drive"),
    }));
    items
}

/// A mounted disk, as the widget shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Drive {
    pub mount: String,
    pub used_kib: u64,
    pub size_kib: u64,
    /// Percentage used, as `df` rounds it.
    pub percent: u32,
    pub external: bool,
}

/// Command run by the widget: local file systems only (a network one could
/// hang), in POSIX format, sizes in KiB.
pub const DF_COMMAND: &str = "LC_ALL=C timeout 2 df -P -k -l 2>/dev/null";

/// Disks in the output of [`DF_COMMAND`]: devices of `/dev` (loop and zram
/// excepted), each once (its first mount point), without the boot partitions.
pub fn parse_df(out: &str) -> Vec<Drive> {
    let mut seen: Vec<&str> = Vec::new();
    let mut list = Vec::new();
    for line in out.lines() {
        let mut cols = line.split_whitespace();
        let (Some(dev), Some(size), Some(used), Some(_), Some(pct)) =
            (cols.next(), cols.next(), cols.next(), cols.next(), cols.next())
        else {
            continue;
        };
        // The mount point is the rest of the line, spaces included.
        let Some(at) = line.find(pct).map(|i| i + pct.len()) else {
            continue;
        };
        let mount = line[at..].trim().replace("\\040", " ");
        let (Ok(size), Ok(used), Ok(pct)) = (size.parse(), used.parse(), pct.trim_end_matches('%').parse()) else {
            continue;
        };
        if !dev.starts_with("/dev/")
            || dev.starts_with("/dev/loop")
            || dev.starts_with("/dev/zram")
            || size == 0
            || ["/boot", "/efi", "/snap/", "/var/lib/"]
                .iter()
                .any(|p| mount.starts_with(p))
            || seen.contains(&dev)
        {
            continue;
        }
        seen.push(dev);
        list.push(Drive {
            external: is_external(&mount),
            mount,
            used_kib: used,
            size_kib: size,
            percent: pct,
        });
    }
    list
}

/// Mounted where the desktop puts the drives it mounts, or by hand in `/mnt`.
pub fn is_external(mount: &str) -> bool {
    ["/run/media/", "/media/", "/mnt/"].iter().any(|p| mount.starts_with(p))
}

/// Name shown: `system` for `/`, otherwise the last part of the mount point
/// (the label of an external drive).
pub fn drive_name(mount: &str, system: &str) -> String {
    match mount.trim_end_matches('/').rsplit('/').next() {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => system.to_owned(),
    }
}

/// Size in KiB, written as conky does: "500GiB", "7.5GiB".
pub fn format_kib(kib: u64) -> String {
    const UNITS: [&str; 5] = ["KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut v = kib as f64;
    let mut unit = 0;
    while v >= 1024.0 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    if v < 10.0 {
        let tenths = (v * 10.0 + 0.5).floor() as u64;
        format!("{}.{}{}", tenths / 10, tenths % 10, UNITS[unit])
    } else {
        format!("{}{}", (v + 0.5).floor() as u64, UNITS[unit])
    }
}

/// What `df` answers in the editor preview: a system disk, a data disk and
/// a USB key.
pub const SAMPLE_DF: &str = "\
Filesystem     1024-blocks      Used Available Capacity Mounted on
/dev/nvme0n1p3   497394688 181199804 315104644      37% /
/dev/nvme0n1p3   497394688 181199804 315104644      37% /home
/dev/nvme0n1p1      613184     20580    592604       4% /boot/efi
/dev/sda1       1921725720 806024556 1018000000     45% /data
/dev/sdb1         31258828   7864320  23394508      26% /run/media/me/USB KEY
";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disks_of_df() {
        let d = parse_df(SAMPLE_DF);
        let mounts: Vec<&str> = d.iter().map(|d| d.mount.as_str()).collect();
        assert_eq!(mounts, ["/", "/data", "/run/media/me/USB KEY"]);
        assert_eq!((d[2].percent, d[2].external, d[0].external), (26, true, false));
        assert_eq!(drive_name(&d[2].mount, "System"), "USB KEY");
        assert_eq!(drive_name("/", "System"), "System");
        assert_eq!(drive_name("/data", "System"), "data");
        let pseudo = "tmpfs 100 1 99 1% /run\n/dev/loop0 100 100 0 100% /snap/x\n/dev/zram0 9 1 8 12% /z\n";
        assert!(parse_df(pseudo).is_empty());
    }

    #[test]
    fn sizes_like_conky() {
        assert_eq!(format_kib(497394688), "474GiB");
        assert_eq!(format_kib(7864320), "7.5GiB");
        assert_eq!(format_kib(512), "512KiB");
        assert_eq!(format_kib(0), "0.0KiB");
        assert_eq!(format_kib(1921725720), "1.8TiB");
    }

    /// The real `df` of this computer, when there is one: it must be readable.
    #[test]
    fn this_computer() {
        let Ok(out) = std::process::Command::new("sh").args(["-c", DF_COMMAND]).output() else {
            return;
        };
        let out = String::from_utf8_lossy(&out.stdout);
        if out.lines().any(|l| l.starts_with("/dev/")) {
            assert!(!parse_df(&out).is_empty(), "{out}");
        }
    }
}

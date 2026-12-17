//! Catalogue of the conky variables, and of system information that conky
//! has no variable for (operating system, user, desktop…), read with a
//! short command run once an hour (`${execi 3600 …}`).
//!
//! Offered in the editor to insert in any text; each one has a sample
//! value for the preview, so the editor never shows the real machine.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::machine::{batteries, cpu_sensor, mount_points, network_interfaces};
use crate::tr;

/// A variable to insert in a text.
#[derive(Debug, Clone)]
pub struct Variable {
    /// What is inserted (`${kernel}`, `${time %H:%M}`…).
    pub expr: String,
    /// Name shown in the list.
    pub label: String,
    /// Value shown in the editor preview.
    pub sample: String,
}

#[derive(Debug, Clone)]
pub struct Category {
    pub title: String,
    pub icon: &'static str,
    pub variables: Vec<Variable>,
}

fn var(label: String, expr: impl Into<String>, sample: &str) -> Variable {
    Variable {
        expr: expr.into(),
        label,
        sample: sample.into(),
    }
}

/// Value read once an hour with a shell command (no `$` in it: conky
/// would take it for a variable).
fn hourly(command: &str) -> String {
    every(3600, command)
}

/// Value read every `seconds` with a shell command.
fn every(seconds: u32, command: &str) -> String {
    format!("${{execi {seconds} {command}}}")
}

/// Field of /etc/os-release, without its quotes.
fn os_release(field: &str) -> String {
    hourly(&format!("sed -n 's/^{field}=//p' /etc/os-release | tr -d '\"'"))
}

/// The catalogue, with the network interface, disks, battery and
/// temperature sensor detected on this machine.
pub fn catalog() -> Vec<Category> {
    let iface = network_interfaces().into_iter().next().unwrap_or_else(|| "eth0".into());
    let battery = batteries().into_iter().next();
    let temperature = match cpu_sensor() {
        Some(sensor) => format!("${{hwmon {sensor} temp 1}}°C"),
        None => "${acpitemp}°C".into(),
    };

    let mut out = vec![
        Category {
            title: tr!("System"),
            icon: "computer-symbolic",
            variables: vec![
                var(tr!("Operating system"), os_release("PRETTY_NAME"), "Fedora Linux 45"),
                var(tr!("Distribution name"), os_release("NAME"), "Fedora Linux"),
                var(tr!("Distribution version"), os_release("VERSION_ID"), "45"),
                var(tr!("Kernel version"), "${kernel}", "6.12.0"),
                var(tr!("Kernel name"), "${sysname}", "Linux"),
                var(tr!("Architecture"), "${machine}", "x86_64"),
                var(tr!("Computer name"), "${nodename}", "fedora"),
                var(tr!("Computer name (short)"), "${nodename_short}", "fedora"),
                var(tr!("Uptime"), "${uptime}", "1d 2h 14m"),
                var(tr!("Uptime (short)"), "${uptime_short}", "1d 2h"),
                var(tr!("Load average"), "${loadavg}", "0.52 0.48 0.40"),
                var(tr!("Processes"), "${processes}", "321"),
                var(tr!("Conky version"), "${conky_version}", "1.22.2"),
            ],
        },
        Category {
            title: tr!("User and session"),
            icon: "avatar-default-symbolic",
            variables: vec![
                var(tr!("User name"), hourly("id -un"), "alex"),
                var(
                    tr!("Full name"),
                    hourly("getent passwd \"`id -un`\" | cut -d: -f5 | cut -d, -f1"),
                    "Alex Martin",
                ),
                var(tr!("Logged-in users"), "${user_names}", "alex"),
                var(tr!("Number of users"), "${user_number}", "1"),
                var(tr!("Desktop"), hourly("printenv XDG_CURRENT_DESKTOP"), "GNOME"),
                var(tr!("Session type"), hourly("printenv XDG_SESSION_TYPE"), "wayland"),
                var(tr!("Shell"), hourly("basename \"`printenv SHELL`\""), "bash"),
                var(tr!("Language"), hourly("printenv LANG"), "en_US.UTF-8"),
            ],
        },
        Category {
            title: tr!("Date and time"),
            icon: "preferences-system-time-symbolic",
            variables: vec![
                var(tr!("Time"), "${time %H:%M}", "14:05"),
                var(tr!("Time with seconds"), "${time %H:%M:%S}", "14:05:09"),
                var(tr!("Time (12-hour)"), "${time %I:%M %p}", "02:05 PM"),
                var(tr!("Day of the week"), "${time %A}", "Thursday"),
                var(tr!("Day of the month"), "${time %d}", "10"),
                var(tr!("Month"), "${time %B}", "December"),
                var(tr!("Year"), "${time %Y}", "2026"),
                var(tr!("Full date"), "${time %A %d %B %Y}", "Thursday 10 December 2026"),
                var(tr!("Short date"), "${time %x}", "12/10/26"),
                var(tr!("Week number"), "${time %V}", "50"),
                var(tr!("Day of the year"), "${time %j}", "344"),
                var(tr!("Time zone"), "${time %Z}", "CET"),
                var(tr!("Universal time (UTC)"), "${utime %H:%M}", "13:05"),
            ],
        },
        Category {
            title: tr!("Processor"),
            icon: "cpu-symbolic",
            variables: vec![
                var(tr!("Usage"), "${cpu cpu0}%", "12%"),
                var(
                    tr!("Model"),
                    hourly("sed -n 's/^model name[^:]*: //p' /proc/cpuinfo | head -1"),
                    "AMD Ryzen 7 7840U",
                ),
                var(tr!("Number of cores"), hourly("nproc"), "8"),
                var(tr!("Frequency (GHz)"), "${freq_g} GHz", "2.40 GHz"),
                var(tr!("Frequency (MHz)"), "${freq} MHz", "2400 MHz"),
                var(tr!("Temperature"), temperature, "45°C"),
                var(tr!("Busiest process"), "${top name 1}", "firefox"),
                var(tr!("Its usage"), "${top cpu 1}%", "8.5%"),
            ],
        },
        Category {
            title: tr!("Memory"),
            icon: "memory-symbolic",
            variables: vec![
                var(tr!("Used"), "${mem}", "4.2GiB"),
                var(tr!("Total"), "${memmax}", "16.0GiB"),
                var(tr!("Used (%)"), "${memperc}%", "26%"),
                var(tr!("Available"), "${memeasyfree}", "11.8GiB"),
                var(tr!("Swap used"), "${swap}", "0B"),
                var(tr!("Swap total"), "${swapmax}", "8.0GiB"),
                var(tr!("Swap used (%)"), "${swapperc}%", "0%"),
                var(tr!("Most memory-hungry process"), "${top_mem name 1}", "firefox"),
                var(tr!("Its memory"), "${top_mem mem_res 1}", "1.1GiB"),
            ],
        },
    ];

    let mut disks = Vec::new();
    for mount in mount_points().into_iter().take(4) {
        let (m, name) = (mount.clone(), mount);
        disks.extend([
            var(tr!("{}: used", name), format!("${{fs_used {m}}}"), "120GiB"),
            var(tr!("{}: size", name), format!("${{fs_size {m}}}"), "500GiB"),
            var(tr!("{}: free", name), format!("${{fs_free {m}}}"), "380GiB"),
            var(tr!("{}: used (%)", name), format!("${{fs_used_perc {m}}}%"), "24%"),
            var(tr!("{}: file system", name), format!("${{fs_type {m}}}"), "btrfs"),
        ]);
    }
    disks.extend([
        var(tr!("Disk reads"), "${diskio_read}", "1.2MiB"),
        var(tr!("Disk writes"), "${diskio_write}", "300KiB"),
    ]);
    out.push(Category {
        title: tr!("Disks"),
        icon: "drive-harddisk-symbolic",
        variables: disks,
    });

    out.push(Category {
        title: tr!("Network ({})", iface),
        icon: "network-wired-symbolic",
        variables: vec![
            var(tr!("Local address"), format!("${{addr {iface}}}"), "192.168.1.10"),
            var(tr!("Gateway"), "${gw_ip}", "192.168.1.1"),
            var(tr!("Download speed"), format!("${{downspeed {iface}}}"), "2.9KiB"),
            var(tr!("Upload speed"), format!("${{upspeed {iface}}}"), "1.1KiB"),
            var(
                tr!("Downloaded since startup"),
                format!("${{totaldown {iface}}}"),
                "1.2GiB",
            ),
            var(tr!("Uploaded since startup"), format!("${{totalup {iface}}}"), "300MiB"),
            // conky's own wireless variables are often left out of its
            // build (Fedora…): NetworkManager knows.
            var(
                tr!("Wi-Fi network"),
                every(30, &format!("nmcli -t -g GENERAL.CONNECTION device show {iface}")),
                "MyWiFi",
            ),
            var(
                tr!("Wi-Fi signal"),
                format!(
                    "{}%",
                    every(
                        30,
                        "nmcli -t -f IN-USE,SIGNAL device wifi list --rescan no | grep '^[*]' | cut -d: -f2"
                    )
                ),
                "78%",
            ),
        ],
    });

    if let Some(bat) = battery {
        out.push(Category {
            title: tr!("Battery"),
            icon: "battery-symbolic",
            variables: vec![
                var(tr!("Charge"), format!("${{battery_percent {bat}}}%"), "79%"),
                var(
                    tr!("State and charge"),
                    format!("${{battery {bat}}}"),
                    "discharging 79%",
                ),
                var(tr!("Time left"), format!("${{battery_time {bat}}}"), "3h 12m"),
            ],
        });
    }
    out
}

/// Sample value of a variable from the catalogue (`${…}` exactly as
/// inserted), for the editor preview.
pub fn sample_of(expr: &str) -> Option<&'static str> {
    static SAMPLES: OnceLock<HashMap<String, String>> = OnceLock::new();
    let samples = SAMPLES.get_or_init(|| {
        catalog()
            .into_iter()
            .flat_map(|c| c.variables)
            .map(|v| {
                // The "%" or unit after the variable is not part of it.
                let end = v.expr.rfind('}').map_or(v.expr.len(), |i| i + 1);
                let unit = &v.expr[end..];
                let sample = v.sample.strip_suffix(unit).unwrap_or(&v.sample).to_owned();
                (v.expr[..end].to_owned(), sample)
            })
            .collect()
    });
    samples.get(expr).map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_variable_is_well_formed() {
        for c in catalog() {
            assert!(!c.variables.is_empty(), "{}", c.title);
            for v in c.variables {
                assert!(v.expr.starts_with("${"), "{}", v.expr);
                // Balanced braces, no "$" inside the commands.
                assert_eq!(v.expr.matches('{').count(), v.expr.matches('}').count(), "{}", v.expr);
                assert_eq!(v.expr.matches('$').count(), 1, "{}", v.expr);
                assert!(!v.sample.is_empty());
            }
        }
    }

    #[test]
    fn previews_show_samples_not_commands() {
        let os = os_release("PRETTY_NAME");
        assert_eq!(sample_of(&os), Some("Fedora Linux 45"));
        assert_eq!(crate::blocks::sample_text(&format!("OS: {os}")), "OS: Fedora Linux 45");
        assert_eq!(crate::blocks::sample_text("${memperc}%"), "26%");
        assert_eq!(crate::blocks::sample_text("${time %H:%M}"), "14:05");
    }
}

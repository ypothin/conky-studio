//! Catalogue of the conky variables, and of system information that conky
//! has no variable for (operating system, user, desktop…), read with a
//! short command run once an hour (`${execi 3600 …}`).
//!
//! Offered in the editor to insert in any text; each one has a sample
//! value for the preview, so the editor never shows the real machine.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::machine::{Gpu, batteries, command_exists, cpu_sensor, gpu, has_sensor, mount_points, network_interfaces};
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

/// Word safe in a shell command read by conky: without quotes, `$`, braces
/// or backslash.
fn shell_word(s: &str) -> String {
    s.chars().filter(|c| !"'\"$`\\{}".contains(*c)).collect()
}

/// State of a lock key (`capslock`, `numlock`), from the lights of the
/// keyboards: on if one of them is lit.
fn keyboard_light(name: &str) -> String {
    every(
        1,
        &format!(
            "cat /sys/class/leds/*::{name}/brightness 2>/dev/null | grep -q '[1-9]' && echo {} || echo {}",
            shell_word(&tr!("on")),
            shell_word(&tr!("off"))
        ),
    )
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
                var(tr!("Running processes"), "${running_processes}", "2"),
                // conky's ${threads} stays at 0 (conky 1.24).
                var(tr!("Threads"), every(5, "ps -e -L --no-headers | wc -l"), "1482"),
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
                var(tr!("Workspace"), "${desktop}", "1"),
                var(tr!("Number of workspaces"), "${desktop_number}", "4"),
                var(tr!("Workspace name"), "${desktop_name}", "Workspace 1"),
            ],
        },
        // conky's own keyboard variables crash it outside X11 (conky 1.24):
        // the lights of the keyboards say the same.
        Category {
            title: tr!("Keyboard"),
            icon: "input-keyboard-symbolic",
            variables: vec![
                var(tr!("Caps Lock"), keyboard_light("capslock"), &tr!("off")),
                var(tr!("Num Lock"), keyboard_light("numlock"), &tr!("on")),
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
            title: tr!("World clock"),
            icon: "globe-symbolic",
            variables: vec![
                var(tr!("New York"), "${tztime America/New_York %H:%M}", "08:05"),
                var(tr!("Los Angeles"), "${tztime America/Los_Angeles %H:%M}", "05:05"),
                var(tr!("São Paulo"), "${tztime America/Sao_Paulo %H:%M}", "10:05"),
                var(tr!("London"), "${tztime Europe/London %H:%M}", "13:05"),
                var(tr!("Paris"), "${tztime Europe/Paris %H:%M}", "14:05"),
                var(tr!("Moscow"), "${tztime Europe/Moscow %H:%M}", "16:05"),
                var(tr!("Dubai"), "${tztime Asia/Dubai %H:%M}", "17:05"),
                var(tr!("New Delhi"), "${tztime Asia/Kolkata %H:%M}", "18:35"),
                var(tr!("Beijing"), "${tztime Asia/Shanghai %H:%M}", "21:05"),
                var(tr!("Tokyo"), "${tztime Asia/Tokyo %H:%M}", "22:05"),
                var(tr!("Sydney"), "${tztime Australia/Sydney %H:%M}", "00:05"),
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
                var(tr!("Frequency governor"), "${cpugovernor}", "powersave"),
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
                var(tr!("Free"), "${memfree}", "6.1GiB"),
                var(tr!("Cache"), "${cached}", "5.2GiB"),
                var(tr!("Buffers"), "${buffers}", "120MiB"),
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
            var(tr!("{}: free (%)", name), format!("${{fs_free_perc {m}}}%"), "76%"),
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
            var(tr!("IPv6 addresses"), format!("${{v6addrs {iface}}}"), "fe80::1"),
            var(tr!("Gateway"), "${gw_ip}", "192.168.1.1"),
            var(tr!("Interface of the default route"), "${gw_iface}", "wlan0"),
            var(tr!("DNS server"), "${nameserver}", "192.168.1.1"),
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
                tr!("Network connection"),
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

    // conky's own sound variables (PulseAudio) are often left out of its build.
    if command_exists("pactl") {
        out.push(Category {
            title: tr!("Sound"),
            icon: "audio-volume-high-symbolic",
            variables: vec![
                var(
                    tr!("Volume"),
                    every(2, "pactl get-sink-volume @DEFAULT_SINK@ | grep -o '[0-9]*%' | head -1"),
                    "45%",
                ),
                var(
                    tr!("Muted"),
                    every(2, "pactl get-sink-mute @DEFAULT_SINK@ | cut -d' ' -f2"),
                    "no",
                ),
                var(
                    tr!("Microphone volume"),
                    every(
                        2,
                        "pactl get-source-volume @DEFAULT_SOURCE@ | grep -o '[0-9]*%' | head -1",
                    ),
                    "80%",
                ),
            ],
        });
    }

    match gpu() {
        Some(Gpu::Nvidia) => {
            let query = |field: &str| {
                every(
                    5,
                    &format!("nvidia-smi --query-gpu={field} --format=csv,noheader,nounits"),
                )
            };
            out.push(Category {
                title: tr!("Graphics card"),
                icon: "video-display-symbolic",
                variables: vec![
                    var(
                        tr!("Model"),
                        hourly("nvidia-smi --query-gpu=name --format=csv,noheader"),
                        "NVIDIA GeForce RTX 4060",
                    ),
                    var(tr!("Usage"), format!("{}%", query("utilization.gpu")), "23%"),
                    var(tr!("Temperature"), format!("{}°C", query("temperature.gpu")), "52°C"),
                    var(tr!("Memory used"), format!("{} MiB", query("memory.used")), "1840 MiB"),
                    var(
                        tr!("Memory total"),
                        format!("{} MiB", query("memory.total")),
                        "8188 MiB",
                    ),
                    var(tr!("Power draw"), format!("{} W", query("power.draw")), "35.2 W"),
                    var(tr!("Frequency"), format!("{} MHz", query("clocks.gr")), "1830 MHz"),
                ],
            });
        }
        Some(Gpu::Amd { busy }) => {
            let mut variables = vec![var(
                tr!("Usage"),
                format!("{}%", every(2, &format!("cat {busy}"))),
                "23%",
            )];
            if has_sensor("amdgpu") {
                variables.push(var(tr!("Temperature"), "${hwmon amdgpu temp 1}°C", "52°C"));
            }
            out.push(Category {
                title: tr!("Graphics card"),
                icon: "video-display-symbolic",
                variables,
            });
        }
        None => {}
    }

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

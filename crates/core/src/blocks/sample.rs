//! Sample values of the conky variables, for the previews.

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

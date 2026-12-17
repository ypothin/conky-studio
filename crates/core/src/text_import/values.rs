//! Variables behind the bars and graphs of conky, and their arguments.

use super::settings::parse_colour;

/// Variable whose value a bar shows (from 0 to 100).
pub(super) fn bar_value(name: &str, args: &[&str]) -> Option<String> {
    let base = match name {
        "fs_bar" => "fs_used_perc",
        "fs_bar_free" => "fs_free_perc",
        "cpubar" | "cpugauge" => "cpu",
        "membar" | "memgauge" | "memwithbuffersbar" => "memperc",
        "swapbar" => "swapperc",
        "battery_bar" => "battery_percent",
        "execbar" | "execgauge" => "exec",
        "execibar" | "execigauge" => "execi",
        "lua_bar" | "lua_gauge" => "lua",
        "mixerbar" => "mixer",
        "wireless_link_bar" => "wireless_link_qual_perc",
        "nvidiabar" | "nvidiagauge" => "nvidia",
        n => n
            .strip_suffix("bar")
            .or_else(|| n.strip_suffix("gauge"))?
            .trim_end_matches('_'),
    };
    Some(if args.is_empty() {
        format!("${{{base}}}")
    } else {
        format!("${{{base} {}}}", args.join(" "))
    })
}

/// Variable of a graph, and its maximum (0: automatic).
pub(super) fn graph_value(name: &str, args: &[&str]) -> Option<(String, f64)> {
    let (base, max) = match name {
        "cpugraph" => ("cpu", 100.0),
        "memgraph" => ("memperc", 100.0),
        "downspeedgraph" => ("downspeedf", 0.0),
        "upspeedgraph" => ("upspeedf", 0.0),
        "loadgraph" => ("loadavg", 0.0),
        "execgraph" => ("exec", 0.0),
        "execigraph" => ("execi", 0.0),
        "lua_graph" => ("lua", 0.0),
        "diskiograph" => ("diskio", 0.0),
        "diskiograph_read" => ("diskio_read", 0.0),
        "diskiograph_write" => ("diskio_write", 0.0),
        "nvidiagraph" => ("nvidia", 100.0),
        _ => return None,
    };
    let args = if name == "loadgraph" { vec!["1"] } else { args.to_vec() };
    Some((
        if args.is_empty() {
            format!("${{{base}}}")
        } else {
            format!("${{{base} {}}}", args.join(" "))
        },
        max,
    ))
}

/// Arguments of a bar or graph: size (height, width),
/// colours, and the rest (device, command…).
pub(super) fn special_args(args: &str, graph: bool) -> (Option<f64>, Option<f64>, Vec<String>, Vec<String>) {
    let (mut h, mut w) = (None, None);
    let mut colours = Vec::new();
    let mut rest = Vec::new();
    let mut words: Vec<&str> = args.split_whitespace().collect();
    // Commands (exec…) keep their spaces: only the start is parsed.
    let mut i = 0;
    while i < words.len() {
        let word = words[i];
        let dims: Vec<&str> = word.split(',').collect();
        let numeric = |s: &str| s.parse::<f64>().ok();
        if h.is_none() && dims.len() == 2 && dims.iter().all(|d| numeric(d).is_some()) {
            h = numeric(dims[0]);
            w = numeric(dims[1]).filter(|w| *w > 0.0);
        } else if h.is_none() && dims.len() == 1 && rest.is_empty() && numeric(word).is_some() && !graph {
            h = numeric(word);
        } else if graph && parse_colour(word).is_some() && word.len() >= 6 && colours.len() < 2 {
            colours.push(word.to_owned());
        } else if word.starts_with('-') && word.len() == 2 {
            // Graph options (-t, -l).
        } else if graph && !colours.is_empty() && numeric(word).is_some() {
            // Scale of a graph.
        } else {
            rest.push(word.to_owned());
        }
        i += 1;
    }
    words.clear();
    (h, w, colours, rest)
}

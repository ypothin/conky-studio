//! Splits a line of `conky.text` into text and variables, and makes some
//! variables independent of the machine of their author.

use std::fs;
use std::path::Path;

use super::resolve;

/// Piece of a line: raw text or a `${name args}` variable.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Token {
    Text(String),
    Var { name: String, args: String, raw: String },
}

pub(super) fn tokenize(line: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut rest = line;
    while let Some(i) = rest.find('$') {
        text.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        if let Some(r) = rest.strip_prefix('$') {
            text.push_str("$$");
            rest = r;
            continue;
        }
        let (name, args, len) = if rest.starts_with('{') {
            let mut depth = 0;
            let mut end = None;
            for (j, c) in rest.char_indices() {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            end = Some(j);
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let Some(end) = end else {
                text.push('$');
                continue;
            };
            let inner = rest[1..end].trim();
            let (n, a) = inner.split_once(char::is_whitespace).unwrap_or((inner, ""));
            (n.to_owned(), a.trim().to_owned(), end + 1)
        } else {
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            if end == 0 {
                text.push('$');
                continue;
            }
            (rest[..end].to_owned(), String::new(), end)
        };
        if !text.is_empty() {
            out.push(Token::Text(std::mem::take(&mut text)));
        }
        out.push(Token::Var {
            name,
            args,
            raw: format!("${}", &rest[..len]),
        });
        rest = &rest[len..];
    }
    text.push_str(rest);
    if !text.is_empty() {
        out.push(Token::Text(text));
    }
    out
}

/// Variables whose first argument is a network interface.
pub(super) const NET_VARS: &[&str] = &[
    "downspeed",
    "downspeedf",
    "upspeed",
    "upspeedf",
    "totaldown",
    "totalup",
    "downspeedgraph",
    "upspeedgraph",
    "addr",
    "addrs",
    "addrs6",
    "v6addrs",
    "if_up",
    "wireless_essid",
    "wireless_mode",
    "wireless_bitrate",
    "wireless_ap",
    "wireless_channel",
    "wireless_freq",
    "wireless_link_qual",
    "wireless_link_qual_max",
    "wireless_link_qual_perc",
    "wireless_link_bar",
];

/// Hard-coded interface (`${downspeed wlp9s0}`) replaced with `${iface}`,
/// the interface of the default route at drawing time.
pub(super) fn generalize_iface(token: Token) -> Token {
    let Token::Var { name, args, raw } = token else {
        return token;
    };
    let first = args.split_whitespace().next().unwrap_or("");
    let is_iface = !first.is_empty()
        && !first.starts_with('-')
        && !first.contains(['$', '{', ','])
        && first.parse::<f64>().is_err();
    if !NET_VARS.contains(&name.as_str()) || !is_iface {
        return Token::Var { name, args, raw };
    }
    let args = format!("${{iface}}{}", &args[first.len()..]);
    Token::Var {
        raw: format!("${{{name} {args}}}"),
        name,
        args,
    }
}

/// Script showing the Wi-Fi name (`iwgetid -r`, often missing from
/// recent distributions) replaced with `iw`, on the current interface.
/// (`${wireless_essid}` only exists if conky is built with Wi-Fi, which
/// is not the case on Fedora.)
pub(super) const SSID_COMMAND: &str = "${execi 10 iw dev ${iface} link 2>/dev/null | sed -n 's/^.*SSID: //p'}";

pub(super) fn replace_ssid_script(token: Token, dir: &Path) -> Token {
    let Token::Var { name, args, raw } = &token else {
        return token;
    };
    if !matches!(name.as_str(), "exec" | "execi" | "execp" | "execpi") {
        return token;
    }
    let mut words = args.split_whitespace();
    if name.ends_with('i') {
        words.next(); // interval
    }
    let Some(command) = words.next() else { return token };
    let uses_iwgetid = command.contains("iwgetid")
        || fs::metadata(resolve(command, dir)).is_ok_and(|m| m.len() < 64 * 1024)
            && fs::read_to_string(resolve(command, dir)).is_ok_and(|s| s.contains("iwgetid"));
    if !uses_iwgetid {
        return Token::Var {
            name: name.clone(),
            args: args.clone(),
            raw: raw.clone(),
        };
    }
    Token::Var {
        name: "execi".into(),
        args: SSID_COMMAND["${execi ".len()..SSID_COMMAND.len() - 1].into(),
        raw: SSID_COMMAND.into(),
    }
}

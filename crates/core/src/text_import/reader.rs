//! Reads the text the way conky draws it: pieces with their position, font
//! and colour.

use std::fs;
use std::path::Path;

use super::resolve;
use super::settings::{Config, Font, parse_colour};
use super::tokens::{Token, generalize_iface, replace_ssid_script, tokenize};
use super::values::{bar_value, graph_value, special_args};

/// Open condition: its code (`${if_up eth0}`) and whether we are in the `${else}`.
#[derive(Debug, Clone)]
struct Cond {
    raw: String,
    in_else: bool,
    /// Position at the start of the condition: the `${else}` goes back to it.
    x: f64,
}

/// Text being built.
#[derive(Debug, Default)]
struct Run {
    raw: String,
    sample: String,
    x: f64,
    /// Baseline at the start of the piece.
    base: f64,
}

/// Placed piece, before turning it into an element.
#[derive(Debug)]
pub(super) enum Piece {
    Text {
        x: f64,
        y: f64,
        width: f64,
        anchor: f64,
        raw: String,
        font: Font,
        colour: String,
    },
    Meter {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        value: String,
        graph: bool,
        max: f64,
        colours: (String, Option<String>),
    },
    Rule {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        dotted: bool,
        colour: String,
    },
    Image {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        path: String,
    },
}

/// Size of a PNG image (read from its header).
fn png_size(path: &Path) -> Option<(f64, f64)> {
    let bytes = fs::read(path).ok()?;
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    Some((f64::from(w), f64::from(h)))
}

/// Text reader: current position, font, colour and conditions.
pub(super) struct Reader<'a> {
    cfg: &'a Config,
    dir: &'a Path,
    width: f64,
    font: Font,
    colour: String,
    conds: Vec<Cond>,
    pub(super) y: f64,
    pub(super) pieces: Vec<Piece>,
    /// Variables that cannot be converted.
    pub(super) kept: Vec<String>,
}

impl<'a> Reader<'a> {
    pub(super) fn new(cfg: &'a Config, dir: &'a Path, width: f64) -> Reader<'a> {
        Reader {
            cfg,
            dir,
            width,
            font: cfg.font.clone(),
            colour: cfg.colour.clone(),
            conds: Vec::new(),
            y: 0.0,
            pieces: Vec::new(),
            kept: Vec::new(),
        }
    }

    fn wrap(&self, raw: &str) -> String {
        let mut out = String::new();
        for c in &self.conds {
            out.push_str(&c.raw);
            if c.in_else {
                out.push_str("${else}");
            }
        }
        out.push_str(raw);
        for _ in &self.conds {
            out.push_str("${endif}");
        }
        out
    }

    fn colour_of(&self, arg: &str) -> String {
        if arg.trim().is_empty() {
            return self.cfg.colour.clone();
        }
        parse_colour(arg).unwrap_or_else(|| self.cfg.colour.clone())
    }

    /// A line, placed the way conky does it (`draw_line`): the baseline
    /// goes down to the largest font met, a bar or graph
    /// taller than the font makes the line taller, and the line ends with the descent of
    /// the last font.
    #[allow(unused_assignments)]
    pub(super) fn line(&mut self, line: &str) {
        let tokens: Vec<Token> = tokenize(line)
            .into_iter()
            .map(generalize_iface)
            .map(|t| replace_ssid_script(t, self.dir))
            .collect();
        let mut base = self.y + self.font.ascent();
        let mut extra: f64 = 0.0;
        let mut x = 0.0;
        let mut anchor = 0.0;
        // Right edge for `${alignr N}` (N pixels before the edge).
        let mut right = self.width;
        let mut run = Run::default();
        // Pieces aligned right since the last `${alignr}` (index,
        // width with spaces): conky aligns the rest of the line as one block.
        let mut group: Vec<(usize, f64)> = Vec::new();

        macro_rules! close_group {
            () => {
                if group.len() > 1 {
                    let total: f64 = group.iter().map(|(_, w)| w).sum();
                    let mut gx = (right - total).max(0.0);
                    let last = group.len() - 1;
                    for (i, (idx, w)) in group.iter().enumerate() {
                        if let Some(Piece::Text {
                            x, width, anchor: a, ..
                        }) = self.pieces.get_mut(*idx)
                        {
                            *x = gx;
                            if i == last {
                                *width = (right - gx).max(20.0);
                                *a = 1.0;
                            } else {
                                *width = w.max(20.0);
                                *a = 0.0;
                            }
                        }
                        gx += w;
                    }
                }
                group.clear();
            };
        }

        macro_rules! flush {
            () => {
                if !run.raw.is_empty() {
                    let trimmed = run.raw.trim_end().to_owned();
                    let visible = !run.sample.trim().is_empty() || trimmed.contains('$');
                    if visible {
                        let lead = run.raw.len() - run.raw.trim_start().len();
                        let lead_w = self.font.width(&run.raw[..lead]);
                        let raw = trimmed.trim_start().to_owned();
                        let w = self.font.width(run.sample.trim()).max(20.0);
                        let (px, width) = if anchor == 1.0 {
                            let left = (right - w).max(run.x).min(right - 20.0).max(0.0);
                            (left, right - left)
                        } else if anchor == 0.5 {
                            ((self.width - w) / 2.0, w)
                        } else {
                            (run.x + lead_w, w)
                        };
                        if anchor == 1.0 {
                            group.push((self.pieces.len(), self.font.width(&run.sample)));
                        }
                        self.pieces.push(Piece::Text {
                            x: px,
                            y: run.base - self.font.px,
                            width,
                            anchor,
                            raw: self.wrap(&raw),
                            font: self.font.clone(),
                            colour: self.colour.clone(),
                        });
                    }
                }
                run = Run::default();
            };
        }

        for t in tokens {
            match t {
                Token::Text(s) => {
                    if run.raw.is_empty() {
                        run.x = x;
                        run.base = base;
                    }
                    x += self.font.width(&s);
                    run.sample.push_str(&s);
                    run.raw.push_str(&s);
                }
                Token::Var { name, args, raw } => match name.as_str() {
                    "font" => {
                        // Same font: the text continues in one piece.
                        let font = Font::parse(&args, &self.cfg.font);
                        if font != self.font {
                            flush!();
                            let old = self.font.ascent();
                            self.font = font;
                            base += (self.font.ascent() - old).max(0.0);
                        }
                    }
                    n if n == "color"
                        || (n.len() == 6 && n.starts_with("color") && n[5..].parse::<usize>().is_ok()) =>
                    {
                        let colour = if n == "color" {
                            self.colour_of(&args)
                        } else {
                            let i: usize = n[5..].parse().unwrap_or(0);
                            self.cfg.colours[i].clone().unwrap_or_else(|| self.cfg.colour.clone())
                        };
                        // Same colour: the text continues in one piece.
                        if colour != self.colour {
                            flush!();
                            self.colour = colour;
                        }
                    }
                    "voffset" => {
                        flush!();
                        base += args.trim().parse::<f64>().unwrap_or(0.0);
                    }
                    "offset" => {
                        flush!();
                        x += args.trim().parse::<f64>().unwrap_or(0.0);
                    }
                    "goto" => {
                        flush!();
                        close_group!();
                        x = args.trim().parse::<f64>().unwrap_or(x);
                    }
                    "tab" => {
                        flush!();
                        x += self.font.px * 2.0;
                    }
                    "alignr" => {
                        flush!();
                        close_group!();
                        anchor = 1.0;
                        right = self.width - args.trim().parse::<f64>().unwrap_or(0.0);
                    }
                    "alignc" => {
                        flush!();
                        close_group!();
                        anchor = 0.5;
                    }
                    n if n.starts_with("if_") || n == "if_match" => {
                        flush!();
                        self.conds.push(Cond { raw, in_else: false, x });
                    }
                    "else" => {
                        flush!();
                        if let Some(c) = self.conds.last_mut() {
                            c.in_else = true;
                            x = c.x;
                        }
                    }
                    "endif" => {
                        flush!();
                        self.conds.pop();
                    }
                    "hr" | "stippled_hr" => {
                        flush!();
                        self.rule(&args, x, base, name == "stippled_hr");
                    }
                    "image" => {
                        flush!();
                        self.image(&raw, &args, x, base - self.font.ascent());
                    }
                    n if graph_value(n, &[]).is_some()
                        || bar_value(n, &[]).is_some() && (n.ends_with("bar") || n.ends_with("gauge")) =>
                    {
                        flush!();
                        let (w, h) = self.meter(n, &args, x, base);
                        if h >= self.font.height() {
                            extra = extra.max(h);
                        }
                        x += w;
                    }
                    _ => {
                        if run.raw.is_empty() {
                            run.x = x;
                            run.base = base;
                        }
                        let sample = crate::blocks::sample_text(&raw);
                        x += self.font.width(&sample);
                        run.sample.push_str(&sample);
                        run.raw.push_str(&raw);
                    }
                },
            }
        }
        flush!();
        close_group!();
        self.y = base + extra + (self.font.metrics.descent * self.font.px).ceil();
    }

    /// Horizontal line, to the right edge.
    fn rule(&mut self, args: &str, x: f64, base: f64, dotted: bool) {
        let h = args
            .split_whitespace()
            .next()
            .and_then(|a| a.parse().ok())
            .unwrap_or(1.0);
        self.pieces.push(Piece::Rule {
            x,
            y: base - ((self.font.ascent() / 2.0).floor() / 2.0).floor(),
            w: (self.width - x).max(10.0),
            h,
            dotted,
            colour: self.colour.clone(),
        });
    }

    /// Bar or graph. Returns its width and height.
    fn meter(&mut self, n: &str, args: &str, x: f64, base: f64) -> (f64, f64) {
        let graph = graph_value(n, &[]).is_some();
        let (h, w, colours, rest) = special_args(args, graph);
        let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
        let h = h.unwrap_or(if graph { 25.0 } else { 6.0 });
        let w = w.unwrap_or((self.width - x - 1.0).max(20.0));
        // Top of the drawing, like conky.
        let mut by = base - (self.font.ascent() / 2.0).floor() - 1.0;
        if h < self.font.height() {
            by -= (h / 2.0).floor() - 1.0;
        }
        let (value, max) = if graph {
            graph_value(n, &rest).unwrap_or_default()
        } else {
            (bar_value(n, &rest).unwrap_or_default(), 100.0)
        };
        let colours = match colours.as_slice() {
            [a, b, ..] => (parse_colour(a).unwrap_or(self.colour.clone()), parse_colour(b)),
            [a] => (parse_colour(a).unwrap_or(self.colour.clone()), None),
            [] => (self.colour.clone(), None),
        };
        self.pieces.push(Piece::Meter {
            x,
            y: by,
            w,
            h,
            value,
            graph,
            max,
            colours,
        });
        (w, h)
    }

    fn image(&mut self, raw: &str, args: &str, x: f64, y: f64) {
        let words: Vec<&str> = args.split_whitespace().collect();
        let Some(path) = words.first() else { return };
        let mut pos = None;
        let mut size = None;
        let pair = |s: &str, sep: char| {
            let (a, b) = s.split_once(sep)?;
            Some((a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?))
        };
        let mut i = 1;
        while i < words.len() {
            match words[i] {
                "-p" => pos = words.get(i + 1).and_then(|s| pair(s, ',')),
                "-s" => size = words.get(i + 1).and_then(|s| pair(s, 'x')),
                _ => {}
            }
            i += 1;
        }
        let full = resolve(path, self.dir);
        let Some(natural) = png_size(&full) else {
            // Not a readable PNG image: left in conky.text.
            self.kept.push(raw.to_owned());
            return;
        };
        let (w, h) = size.unwrap_or(natural);
        let (ix, iy) = pos.unwrap_or((x, y));
        self.pieces.push(Piece::Image {
            x: ix,
            y: iy,
            w,
            h,
            path: full.display().to_string(),
        });
    }
}

//! Small HTML helper matching how the browser displays the game's innerHTML strings.
//! Supports the tags the game uses: <br>, <p>, <center>, <b>, <button>.

use alloc::string::{String, ToString};
use alloc::vec::Vec;
use alloc::vec;

pub fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'&' {
            if let Some(semi) = s[i..].find(';') {
                let ent = &s[i + 1..i + semi];
                let rep: Option<&str> = match ent {
                    "nbsp" => Some("\u{00A0}"),
                    "emsp" => Some("\u{2003}"),
                    "ensp" => Some("\u{2002}"),
                    "amp" => Some("&"),
                    "lt" => Some("<"),
                    "gt" => Some(">"),
                    "quot" => Some("\""),
                    "apos" => Some("'"),
                    "hellip" => Some("…"),
                    _ => {
                        if let Some(num) = ent.strip_prefix('#') {
                            let code = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
                                u32::from_str_radix(hex, 16).ok()
                            } else {
                                num.parse::<u32>().ok()
                            };
                            if let Some(c) = code.and_then(char::from_u32) {
                                out.push(c);
                                i += semi + 1;
                                continue;
                            }
                        }
                        None
                    }
                };
                if let Some(r) = rep {
                    out.push_str(r);
                    i += semi + 1;
                    continue;
                }
            }
        }
        // copy one UTF-8 char
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Strip tags and decode entities (used for status / simple inline text).
pub fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ => {
                if !in_tag {
                    out.push(c);
                }
            }
        }
    }
    decode_entities(&out)
}

/// Strip tags, keep `<br>`/`<p>` as newlines, decode entities.
pub fn strip_tags_keep_breaks(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(rel) = s[i..].find('>') {
                let tag = &s[i + 1..i + rel];
                let t = tag.trim().to_ascii_lowercase();
                if t == "br" || t == "br/" || t == "br /" || t == "p" || t == "/p" {
                    out.push('\n');
                }
                i += rel + 1;
                continue;
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    decode_entities(&out)
}

/// Convert an innerHTML fragment (dialogue line etc.) into display lines.
/// `<br>` starts a new line, tags are stripped, entities are decoded.
pub fn to_display_lines(html: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let bytes = html.as_bytes();
    let mut cur = String::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(rel) = html[i..].find('>') {
                let tag = &html[i + 1..i + rel];
                let t = tag.trim().to_ascii_lowercase();
                if t == "br" || t == "br/" || t == "br /" {
                    lines.push(clean_line(&cur));
                    cur.clear();
                } else if t == "p" || t == "/p" {
                    if !cur.is_empty() {
                        lines.push(clean_line(&cur));
                        cur.clear();
                    }
                }
                i += rel + 1;
                continue;
            }
        }
        let ch = html[i..].chars().next().unwrap();
        cur.push(ch);
        i += ch.len_utf8();
    }
    lines.push(clean_line(&cur));
    lines
}

fn clean_line(s: &str) -> String {
    let decoded = decode_entities(s);
    decoded
}

/// A line inside a status box or miasma log.
#[derive(Clone)]
pub struct HtmlLine {
    pub text: String,
    pub center: bool,
    pub button: bool,
}

#[derive(Clone, Default)]
pub struct HtmlBlock {
    pub lines: Vec<HtmlLine>,
}

/// Parse status innerHTML (handles <center>, <br>, tags).
pub fn parse_status(html: &str) -> Vec<HtmlLine> {
    let blocks = parse_blocks(html);
    let mut out = Vec::new();
    for b in blocks {
        for l in b.lines {
            out.push(l);
        }
    }
    out
}

/// Parse the miasma log innerHTML into paragraphs of lines.
/// Paragraph breaks happen at <p>, </p>, and blank runs; <br> breaks a line.
pub fn parse_miasma(html: &str) -> Vec<HtmlBlock> {
    parse_blocks(html)
}

fn parse_blocks(html: &str) -> Vec<HtmlBlock> {
    let mut blocks: Vec<HtmlBlock> = Vec::new();
    let mut cur_block = HtmlBlock::default();
    let mut cur_line = HtmlLine { text: String::new(), center: false, button: false };
    let mut have_line_content = false;
    let mut center = false;

    let push_line = |blocks: &mut Vec<HtmlBlock>, cur_block: &mut HtmlBlock, cur_line: &mut HtmlLine, have: &mut bool, force: bool| {
        if *have || force {
            let line = core::mem::replace(cur_line, HtmlLine { text: String::new(), center: false, button: false });
            cur_block.lines.push(line);
        }
        *have = false;
    };
    let push_block = |blocks: &mut Vec<HtmlBlock>, cur_block: &mut HtmlBlock| {
        if !cur_block.lines.is_empty() {
            let b = core::mem::take(cur_block);
            blocks.push(b);
        }
    };

    let bytes = html.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if let Some(rel) = html[i..].find('>') {
                let tag_raw = &html[i + 1..i + rel];
                let tag = tag_raw.trim().to_ascii_lowercase();
                let tag_name = tag.split_whitespace().next().unwrap_or("");
                match tag_name {
                    "br" | "br/" => {
                        cur_line.center = center;
                        push_line(&mut blocks, &mut cur_block, &mut cur_line, &mut have_line_content, true);
                    }
                    "p" | "/p" => {
                        if have_line_content {
                            cur_line.center = center;
                            push_line(&mut blocks, &mut cur_block, &mut cur_line, &mut have_line_content, true);
                        }
                        push_block(&mut blocks, &mut cur_block);
                    }
                    "center" => {
                        center = true;
                    }
                    "/center" => {
                        center = false;
                    }
                    "button" => {
                        // find matching </button>
                        let content_start = i + rel + 1;
                        let label = if let Some(end_rel) = html[content_start..].find("</button>") {
                            let inner = &html[content_start..content_start + end_rel];
                            let res = strip_tags(inner);
                            i = content_start + end_rel + "</button>".len();
                            Some(res)
                        } else {
                            None
                        };
                        if let Some(lbl) = label {
                            if have_line_content {
                                cur_line.center = center;
                                push_line(&mut blocks, &mut cur_block, &mut cur_line, &mut have_line_content, true);
                            }
                            cur_line = HtmlLine { text: lbl, center: true, button: true };
                            have_line_content = true;
                            cur_line.center = true;
                            push_line(&mut blocks, &mut cur_block, &mut cur_line, &mut have_line_content, true);
                            push_block(&mut blocks, &mut cur_block);
                            continue;
                        }
                    }
                    _ => {}
                }
                i += rel + 1;
                continue;
            }
        }
        // accumulate text until next tag; decode entities per chunk
        let next_lt = html[i..].find('<').map(|x| i + x).unwrap_or(html.len());
        let chunk = &html[i..next_lt];
        let decoded = decode_entities(chunk);
        for ch in decoded.chars() {
            if ch == '\r' || ch == '\n' {
                cur_line.center = center;
                push_line(&mut blocks, &mut cur_block, &mut cur_line, &mut have_line_content, true);
            } else {
                cur_line.text.push(ch);
                have_line_content = true;
            }
        }
        i = next_lt;
    }
    if have_line_content {
        cur_line.center = center;
        push_line(&mut blocks, &mut cur_block, &mut cur_line, &mut have_line_content, true);
    }
    push_block(&mut blocks, &mut cur_block);
    // drop blocks that contain only whitespace text lines except keep button lines
    let mut out = Vec::new();
    for b in blocks {
        let has_btn = b.lines.iter().any(|l| l.button);
        let cleaned: Vec<HtmlLine> = b
            .lines
            .into_iter()
            .map(|mut l| {
                if !l.button {
                    l.text = l.text.trim().to_string();
                }
                l
            })
            .filter(|l| l.button || !l.text.is_empty())
            .collect();
        if !cleaned.is_empty() || has_btn {
            out.push(HtmlBlock { lines: cleaned });
        }
    }
    out
}

/// Split decoded text into wrapping tokens while keeping spaces attached.
/// Returns words split on regular spaces; non-breaking spaces stay in words.
pub fn words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in s.chars() {
        if ch == ' ' {
            if !cur.is_empty() {
                out.push(core::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn blank_blocks() -> Vec<HtmlBlock> {
    vec![]
}

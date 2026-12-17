//! Story file parser and line command parser.
//! This is a literal port of the regex-based command handling in the game's
//! original `code.js` (updateDialog), without needing a regex engine.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Split story.txt into chapters exactly like `parseStory()` in code.js:
/// `content.trim().split("###")`, then each block `trim().split("\n")`,
/// and the chapter title is the first line with \r and \n removed.
pub fn parse_story(content: &str) -> Vec<(String, Vec<String>)> {
    let trimmed = js_trim(content);
    let mut chapters = Vec::new();
    for block in trimmed.split("###") {
        let block_trimmed = js_trim(block);
        let lines: Vec<String> = block_trimmed.split('\n').map(|s| s.to_string()).collect();
        let title = lines[0].replace('\r', "").replace('\n', "");
        chapters.push((title, lines));
    }
    chapters
}

fn js_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn word_end(s: &str, start: usize) -> usize {
    let b = s.as_bytes();
    let mut i = start;
    while i < b.len() && is_word_byte(b[i]) {
        i += 1;
    }
    i
}

/// Leftmost match of /PREFIX\w*/, returning the full matched token.
fn find_word_prefix(s: &str, prefix: &str) -> Option<String> {
    let i = s.find(prefix)?;
    let end = word_end(s, i + prefix.len());
    Some(s[i..end].to_string())
}

/// Find `KEY:[text-without-colon]` (e.g. find_bracket(s, "STATUS:") for STATUS:[...]).
fn find_bracket(s: &str, key: &str) -> Option<String> {
    let mut pos = 0;
    while let Some(rel) = s[pos..].find(key) {
        let i = pos + rel;
        let open = i + key.len();
        let b = s.as_bytes();
        if b.get(open) == Some(&b'[') {
            let start = open + 1;
            let mut j = start;
            let mut depth = 1i32;
            while j < b.len() && depth > 0 {
                match b[j] {
                    b'[' => {
                        depth += 1;
                        j += 1;
                    }
                    b']' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                        j += 1;
                    }
                    b':' | b'\n' | b'\r' if depth == 1 => break,
                    _ => j += 1,
                }
            }
            if j < b.len() && b[j] == b']' {
                return Some(s[start..j].to_string());
            }
        }
        pos = i + key.len();
    }
    None
}

/// First match of /KEY(\w*)/ (e.g. GOTO:target).
fn find_kw_word(s: &str, key: &str) -> Option<String> {
    let i = s.find(key)?;
    let start = i + key.len();
    let end = word_end(s, start);
    Some(s[start..end].to_string())
}

/// Global matches of /KEY:(\w*):(\w*)[:(\w*)]*/ with `n` word fields.
fn scan_colon_words(s: &str, key: &str, n: usize) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(rel) = s[pos..].find(key) {
        let i = pos + rel;
        let mut idx = i + key.len();
        let mut parts: Vec<String> = Vec::new();
        let mut ok = true;
        for k in 0..n {
            let e = word_end(s, idx);
            parts.push(s[idx..e].to_string());
            idx = e;
            if k + 1 < n {
                if s.as_bytes().get(idx) == Some(&b':') {
                    idx += 1;
                } else {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            out.push(parts);
            pos = idx;
        } else {
            pos = i + key.len();
        }
    }
    out
}

fn scan_choices(s: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(rel) = s[pos..].find("CHOICE") {
        let i = pos + rel;
        let key_end = i + 6;
        let id_end = word_end(s, key_end);
        let id = &s[key_end..id_end];
        let rest = &s[id_end..];
        if let Some(r1) = rest.strip_prefix(":[") {
            if let Some(close) = r1.find(']') {
                let text = &r1[..close];
                if !text.contains(':') {
                    let after = &r1[close + 1..];
                    if let Some(a2) = after.strip_prefix(':') {
                        let dend = word_end(a2, 0);
                        out.push((id.to_string(), text.to_string(), a2[..dend].to_string()));
                        pos = id_end + 2 + close + 2 + dend;
                        continue;
                    }
                }
            }
        }
        pos = key_end;
    }
    out
}

fn scan_removes(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(rel) = s[pos..].find("REMOVE:[") {
        let i = pos + rel;
        let start = i + "REMOVE:[".len();
        let b = s.as_bytes();
        let mut j = start;
        while j < b.len() && b[j] != b']' && b[j] != b':' && b[j] != b'\n' && b[j] != b'\r' {
            j += 1;
        }
        if j < b.len() && b[j] == b']' {
            out.push(s[start..j].to_string());
            pos = j + 1;
        } else {
            pos = start;
        }
    }
    out
}

fn scan_miasma_tags(s: &str) -> bool {
    find_word_prefix(s, "MIASMALOG").is_some()
}

/// /(\w*)(?:!\ -\ )/ leftmost match: returns the word chars directly before the first "! - ".
fn find_chara(s: &str) -> Option<String> {
    let i = s.find("! - ")?;
    let b = s.as_bytes();
    let mut start = i;
    while start > 0 && is_word_byte(b[start - 1]) {
        start -= 1;
    }
    Some(s[start..i].to_string())
}

/// /\$(.*?)\$/: returns (full match, variable name).
pub fn find_variable_ref(s: &str) -> Option<(String, String)> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'$' {
            let mut j = i + 1;
            while j < b.len() && b[j] != b'$' && b[j] != b'\n' && b[j] != b'\r' {
                j += 1;
            }
            if j < b.len() && b[j] == b'$' {
                return Some((s[i..=j].to_string(), s[i + 1..j].to_string()));
            }
        }
        i += 1;
    }
    None
}

#[derive(Default, Clone)]
pub struct ParsedLine {
    pub raw: String,
    pub has_chara: bool,
    pub speaker: String,
    pub miasma_log: bool,
    pub miasma_num: Option<u32>,
    pub func: Option<String>,
    pub func_delay: Option<String>,
    pub theme: Option<String>,
    pub mus_vol: Option<String>,
    pub sfx_vol: Option<String>,
    pub mode: Option<String>,
    pub status: Option<String>,
    pub clear_status: bool,
    pub sets: Vec<(String, String)>,
    pub opps: Vec<(String, String, String)>,
    pub check: Option<(String, String, String, String, String)>,
    pub choices: Vec<(String, String, String)>,
    pub removes: Vec<String>,
    pub goto: Option<String>,
    pub bg: Option<String>,
    pub fg: Option<String>,
    pub mus: Option<String>,
    pub sfx: Option<String>,
    pub clear: bool,
    pub var_ref: Option<(String, String)>,
}

impl ParsedLine {
    pub fn parse(raw: &str) -> ParsedLine {
        let mut p = ParsedLine {
            raw: raw.to_string(),
            speaker: "narration".to_string(),
            ..Default::default()
        };

        // MIASMA LOG TAG (checked first; updateDialog returns immediately)
        if scan_miasma_tags(raw) {
            p.miasma_log = true;
            for n in 1..=9u32 {
                if raw.contains(&alloc::format!("MIASMALOG_{}", n)) {
                    p.miasma_num = Some(n);
                    break;
                }
            }
        }

        p.func = find_bracket(raw, "FUNC:");
        p.func_delay = find_bracket(raw, "FUNCDELAY:");
        p.theme = find_bracket(raw, "THEME:");
        p.mus_vol = find_bracket(raw, "MUSVOL:");
        p.sfx_vol = find_bracket(raw, "SFXVOL:");
        p.mode = find_kw_word(raw, "MODE:");
        p.status = find_bracket(raw, "STATUS:");
        p.clear_status = raw.contains("CLEARSTATUS");

        for parts in scan_colon_words(raw, "SET:", 2) {
            p.sets.push((parts[0].clone(), parts[1].clone()));
        }
        for parts in scan_colon_words(raw, "OPP:", 3) {
            p.opps.push((parts[0].clone(), parts[1].clone(), parts[2].clone()));
        }
        if let Some(parts) = scan_colon_words(raw, "CHECK:", 5).into_iter().next() {
            p.check = Some((
                parts[0].clone(),
                parts[1].clone(),
                parts[2].clone(),
                parts[3].clone(),
                parts[4].clone(),
            ));
        }
        p.choices = scan_choices(raw);
        p.removes = scan_removes(raw);
        p.goto = find_kw_word(raw, "GOTO:");
        p.bg = find_word_prefix(raw, "BG_");
        p.fg = find_word_prefix(raw, "FG_");
        p.mus = find_word_prefix(raw, "MUS_");
        p.sfx = find_word_prefix(raw, "SFX_");

        if let Some(chara_key) = find_chara(raw) {
            p.has_chara = true;
            // SPEAKERS lookup happens in the engine (needs assets); store the key here.
            p.speaker = chara_key;
        }

        p.clear = raw.contains("CLEARSCREEN");
        p.var_ref = find_variable_ref(raw);
        p
    }
}

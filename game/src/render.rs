//! Scene layout and rendering (CSS layout approximated at 1280x720).
//! Mirrors the DOM/CSS layout of index.html + stylesheet.css.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::engine::{Engine, Hit, HitRegion, Renderer, FONT_CONSOLA, FONT_MAIN};
use crate::html;

pub const W: f32 = 1280.0;
pub const H: f32 = 720.0;

fn vh(p: f32) -> f32 {
    H * p / 100.0
}
fn vw(p: f32) -> f32 {
    W * p / 100.0
}

const C_WHITE: u32 = 0xFFFFFFFF;
const C_TEXT: u32 = 0xF1F1F1FF;
const C_NARR: u32 = 0xFAF9F6FF;
const C_ABBI: u32 = 0xFA7FB9FF;
const C_ESTELLE: u32 = 0x78A8FAFF;
const C_ACCENT: u32 = 0x0086E6FF;
const C_RED: u32 = 0xE60017FF;
const C_MIASMA_BG: u32 = 0x3F3F3FFF;
const C_MIASMA_FG: u32 = 0xDCDCB6FF;

fn alpha_color(a: f32) -> u32 {
    let a = (a.clamp(0.0, 1.0) * 255.0) as u32;
    0xFFFFFF00 | a
}

// Black with the given opacity (#curtain / #curtain-2 background:#000).
fn black_color(a: f32) -> u32 {
    let a = (a.clamp(0.0, 1.0) * 255.0) as u32;
    0x00000000 | a
}

fn class_color(class: &str) -> u32 {
    match class {
        "abbi" => C_ABBI,
        "estelle" => C_ESTELLE,
        _ => C_NARR,
    }
}

fn border(r: &mut dyn Renderer, x: f32, y: f32, w: f32, h: f32, t: f32, color: u32) {
    r.rect(x, y, w, t, color);
    r.rect(x, y + h - t, w, t, color);
    r.rect(x, y + t, t, h - 2.0 * t, color);
    r.rect(x + w - t, y + t, t, h - 2.0 * t, color);
}

fn line_h(px: f32) -> f32 {
    px * 1.25
}

fn wrap_plain(
    r: &mut dyn Renderer,
    text: &str,
    px: f32,
    font: u32,
    spacing: f32,
    max_w: f32,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let words = html::words(text);
    if words.is_empty() {
        out.push(String::new());
        return out;
    }
    for w in words {
        if cur.is_empty() {
            cur = w;
        } else {
            let trial = format!("{} {}", cur, w);
            if r.text_width(&trial, px, font, spacing) > max_w {
                out.push(core::mem::replace(&mut cur, w));
            } else {
                cur = trial;
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

fn draw_wrapped(
    r: &mut dyn Renderer,
    text: &str,
    x: f32,
    y: f32,
    px: f32,
    color: u32,
    font: u32,
    spacing: f32,
    max_w: f32,
    align: u32,
    max_lines: usize,
) -> f32 {
    let mut lines = Vec::new();
    for sub in html::to_display_lines(text) {
        let mut ls = wrap_plain(r, &sub, px, font, spacing, max_w);
        lines.append(&mut ls);
    }
    let lh = line_h(px);
    let mut drawn = 0;
    for (i, line) in lines.iter().enumerate() {
        if i >= max_lines {
            break;
        }
        let lx = match align {
            1 => x + max_w * 0.5,
            2 => x + max_w,
            _ => x,
        };
        if !line.is_empty() {
            r.text(line, lx, y + i as f32 * lh, px, color, font, align, spacing);
        }
        drawn += 1;
    }
    drawn as f32 * lh
}

fn draw_image_cover(
    r: &mut dyn Renderer,
    path: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    align_left: bool,
    alpha: f32,
) {
    let (iw, ih) = r.image_size(path);
    if iw <= 0.0 || ih <= 0.0 {
        return;
    }
    let scale = (w / iw).max(h / ih);
    let sw = iw * scale;
    let sh = ih * scale;
    let ox = if align_left { x } else { x + (w - sw) / 2.0 };
    let oy = y + (h - sh) / 2.0;
    r.push_clip(x, y, w, h);
    r.image(path, ox, oy, sw, sh, 0.0, 0.0, 1.0, 1.0, alpha_color(alpha));
    r.pop_clip();
}

struct Line {
    tokens: Vec<(String, u32)>,
}

fn wrap_tokens(
    r: &mut dyn Renderer,
    tokens: &[(String, u32)],
    px: f32,
    font: u32,
    spacing: f32,
    max_w: f32,
    lines: &mut Vec<Line>,
) {
    let space_w = r.text_width(" ", px, font, spacing);
    if tokens.is_empty() {
        return;
    }
    // start a new line if the current one is empty
    let mut cur_tokens: Vec<(String, u32)> = Vec::new();
    let mut cur_w = 0.0f32;
    for (tok, color) in tokens {
        let tw = r.text_width(tok, px, font, spacing);
        let add = if cur_tokens.is_empty() { tw } else { space_w + tw };
        let hard_break = tok.starts_with('\n') || tok.starts_with('\u{000b}');
        if !cur_tokens.is_empty() && (cur_w + add > max_w || hard_break) {
            lines.push(Line {
                tokens: core::mem::take(&mut cur_tokens),
            });
            cur_w = 0.0;
        }
        cur_tokens.push((tok.clone(), *color));
        cur_w += if cur_tokens.len() == 1 { tw } else { space_w + tw };
    }
    if !cur_tokens.is_empty() {
        lines.push(Line { tokens: cur_tokens });
    }
}

fn draw_token_lines(
    r: &mut dyn Renderer,
    lines: &[Line],
    x: f32,
    top: f32,
    px: f32,
    font: u32,
    spacing: f32,
    scroll: f32,
    clip_h: f32,
    center: bool,
    max_w: f32,
) -> f32 {
    let space_w = r.text_width(" ", px, font, spacing);
    let lh = line_h(px);
    let mut y = top - scroll;
    for line in lines {
        if y + lh >= top - lh && y <= top + clip_h + lh {
            // measure
            let mut total = 0.0;
            for (i, (tok, _)) in line.tokens.iter().enumerate() {
                total += r.text_width(tok, px, font, spacing);
                if i > 0 {
                    total += space_w;
                }
            }
            let mut pen = if center { x + (max_w - total) * 0.5 } else { x };
            for (i, (tok, color)) in line.tokens.iter().enumerate() {
                if i > 0 {
                    pen += space_w;
                }
                r.text(tok, pen, y, px, *color, font, 0, spacing);
                pen += r.text_width(tok, px, font, spacing);
            }
        }
        y += lh;
    }
    lines.len() as f32 * lh
}

fn draw_scanlines(r: &mut dyn Renderer) {
    let mut y = 0.0;
    while y < H {
        r.rect(0.0, y, W, 1.0, 0x00000040);
        y += 2.0;
    }
}

pub fn render_scene(e: &mut Engine, r: &mut dyn Renderer) {
    // ------------------------------------------------------------------
    // Body background
    // ------------------------------------------------------------------
    if let Some(bg) = e.body_bg.clone() {
        draw_image_cover(r, &bg, 0.0, 0.0, W, H, false, 1.0);
    } else if e.body_standard {
        if let Some(bg) = e.assets.bg("BG_TITLE").and_then(|_| Some("images/BG_TEXTURE1.png".to_string())) {
            draw_image_cover(r, &bg, 0.0, 0.0, W, H, false, 1.0);
        }
    }

    // ------------------------------------------------------------------
    // #main: .bg + .sidebar
    // ------------------------------------------------------------------
    let main_h = vh(45.0);
    let bg_x = vh(2.0);
    let bg_y = vh(2.0);
    let bg_w = W - vw(30.0) - 2.0 * vh(2.0);
    let bg_h = main_h - vh(2.0);

    if !e.bg1_hidden {
        if let Some(path) = e.bg1_bg.clone() {
            let ix = bg_x + 2.0;
            let iy = bg_y + 2.0;
            let iw = bg_w - 4.0;
            let ih = bg_h - 4.0;
            // background-size: cover; background-position: left
            draw_image_cover(r, &path, ix, iy, iw, ih, true, 1.0);
            // foreground image (right, height 100%)
            if !e.fg_hidden {
                if let Some(fg) = e.fg_path.clone() {
                    if !fg.ends_with("blank.png") {
                        let (fw, fh) = r.image_size(&fg);
                        if fw > 0.0 && fh > 0.0 {
                            let scale = ih / fh;
                            let dw = fw * scale;
                            let dh = ih;
                            let dx = ix + iw - dw;
                            r.push_clip(ix, iy, iw, ih);
                            r.image(&fg, dx, iy, dw, dh, 0.0, 0.0, 1.0, 1.0, C_WHITE);
                            r.pop_clip();
                        }
                    }
                }
            }
            border(r, bg_x, bg_y, bg_w, bg_h, 2.0, C_WHITE);
        }
    }

    // Sidebar boxes
    let sidebar_x = W - vw(30.0);
    let mut box_y = vh(2.0);
    let box_w = vw(30.0) - vh(2.0);

    if e.status_visible {
        if let Some(html_text) = e.status_html.clone() {
            let pad = vh(2.0);
            let inner_w = box_w - 4.0 - 2.0 * pad;
            let parsed = html::parse_status(&html_text);
            let px = vh(2.0);
            let spacing = 0.0;
            let mut lines: Vec<(String, bool)> = Vec::new();
            for l in parsed {
                if l.button {
                    continue;
                }
                if l.text.is_empty() {
                    lines.push((String::new(), l.center));
                } else {
                    for wl in wrap_plain(r, &l.text, px, FONT_MAIN, spacing, inner_w) {
                        lines.push((wl, l.center));
                    }
                }
            }
            let lh = line_h(px);
            let total_h = lines.len() as f32 * lh;
            let box_h = total_h + 2.0 * pad + 4.0;
            r.rect(sidebar_x, box_y, box_w, box_h, 0x00000080);
            border(r, sidebar_x, box_y, box_w, box_h, 2.0, C_WHITE);
            let mut y = box_y + 2.0 + pad;
            for (line, center) in &lines {
                if !line.is_empty() {
                    if *center {
                        r.text(line, sidebar_x + 2.0 + pad + inner_w * 0.5, y, px, C_WHITE, FONT_MAIN, 1, spacing);
                    } else {
                        r.text(line, sidebar_x + 2.0 + pad, y, px, C_WHITE, FONT_MAIN, 0, spacing);
                    }
                }
                y += lh;
            }
            box_y += box_h + vh(2.0);
        }
    }

    if !e.choice_window_hidden && !e.choices.is_empty() {
        let pad = vh(2.0);
        let inner_w = box_w - 4.0 - 2.0 * pad;
        let px = vh(2.0);
        let spacing = 0.0;
        let lh = line_h(px);
        // Lay out each choice item
        let mut items: Vec<(usize, Vec<String>, f32)> = Vec::new();
        let mut total_h = 0.0;
        for (i, c) in e.choices.iter().enumerate() {
            let text_w = inner_w - 26.0;
            let wrapped = wrap_plain(r, &c.text, px, FONT_MAIN, spacing, text_w);
            let h = wrapped.len() as f32 * lh;
            items.push((i, wrapped, total_h));
            total_h += h;
        }
        let box_h = total_h + 2.0 * pad + 4.0;
        r.rect(sidebar_x, box_y, box_w, box_h, 0x00000080);
        border(r, sidebar_x, box_y, box_w, box_h, 2.0, C_WHITE);
        let base_x = sidebar_x + 2.0 + pad;
        let base_y = box_y + 2.0 + pad;
        for (i, wrapped, off) in &items {
            let item_y = base_y + *off;
            let selected = e.choice_focus == Some(*i);
            if selected {
                r.rect(sidebar_x + 2.0, item_y - 1.0, box_w - 4.0, wrapped.len() as f32 * lh + 2.0, 0x0086E655);
            }
            r.text(&format!("{}.", i + 1), base_x + 6.0, item_y, px, C_RED, FONT_MAIN, 0, spacing);
            for (li, line) in wrapped.iter().enumerate() {
                r.text(line, base_x + 26.0, item_y + li as f32 * lh, px, C_WHITE, FONT_MAIN, 0, spacing);
            }
            e.hits.push(HitRegion {
                kind: Hit::Choice(*i),
                x: sidebar_x,
                y: item_y,
                w: box_w,
                h: wrapped.len() as f32 * lh,
            });
        }
        box_y += box_h + vh(2.0);
    }

    // ------------------------------------------------------------------
    // #dial
    // ------------------------------------------------------------------
    let dial_x = vh(2.0);
    let dial_y = H - vh(8.0) - vh(45.0);
    let dial_w = W - 2.0 * vh(2.0);
    let dial_h = vh(45.0);

    if !e.dial_transparent {
        r.rect(dial_x, dial_y, dial_w, dial_h, 0x000000CC);
        border(r, dial_x, dial_y, dial_w, dial_h, 2.0, C_WHITE);
    }
    {
        r.push_clip(dial_x + 2.0, dial_y + 2.0, dial_w - 4.0, dial_h - 4.0);
        let px = vh(2.5);
        let spacing = 0.15 * px;
        let pad = vh(2.0);
        let row_h = (dial_h - 4.0) / 5.0;
        let total_inner_w = dial_w - 4.0 - 2.0 * pad;
        let lh = px * 1.15;
        for i in 0..5 {
            let row_y = dial_y + 2.0 + i as f32 * row_h;
            let row = &e.rows[i];
            let left_plain = html::strip_tags(&row.left_html);
            let left_w = if left_plain.is_empty() {
                0.0
            } else {
                r.text_width(&left_plain, px, FONT_MAIN, spacing)
            };
            let left_x = dial_x + 2.0 + pad;
            let ty = row_y + pad;
            if !left_plain.is_empty() && left_plain.chars().any(|c| c != ' ' && c != '\u{00A0}' && c != '\u{2003}') {
                let col = class_color(&row.left_class);
                r.text(&left_plain, left_x, ty, px, col, FONT_MAIN, 0, spacing);
            }
            let text_x = left_x + left_w + 4.0;
            let avail_w = (dial_x + dial_w - 2.0 - pad - text_x).max(40.0);
            if !row.text_html.is_empty() {
                let displayed = html::strip_tags_keep_breaks(&row.text_html);
                let mut lines: Vec<String> = Vec::new();
                for sub in displayed.split('\n') {
                    let mut ls = wrap_plain(r, sub, px, FONT_MAIN, spacing, avail_w);
                    lines.append(&mut ls);
                }
                for (li, line) in lines.iter().enumerate() {
                    if li >= 3 {
                        break;
                    }
                    if !line.is_empty() {
                        r.text(line, text_x, ty + li as f32 * lh, px, C_TEXT, FONT_MAIN, 0, spacing);
                    }
                }
            }
        }
        r.pop_clip();
    }

    // Hit regions for clicking dialog / background areas (before buttons overlay)
    e.hits.push(HitRegion {
        kind: Hit::Progress,
        x: dial_x,
        y: dial_y,
        w: dial_w,
        h: dial_h,
    });
    if !e.bg1_hidden {
        e.hits.push(HitRegion {
            kind: Hit::Progress,
            x: bg_x,
            y: bg_y,
            w: bg_w,
            h: bg_h,
        });
    }

    // ------------------------------------------------------------------
    // Bottom text buttons
    // ------------------------------------------------------------------
    let btn_px = vh(3.0);
    let btn_y = H - vh(4.0) - 22.0;
    let mut reg_btn = |e: &mut Engine, kind: Hit, x: f32, y: f32, w: f32, h: f32| {
        e.hits.push(HitRegion { kind, x: x - 4.0, y: y - 4.0, w: w + 8.0, h: h + 8.0 });
    };

    // history
    let hist_color = if e.log_open { C_ACCENT } else { C_WHITE };
    r.text("history", vh(2.0), btn_y, btn_px, hist_color, FONT_MAIN, 0, 0.0);
    let hist_w = r.text_width("history", btn_px, FONT_MAIN, 0.0);
    reg_btn(e, Hit::HistoryBtn, vh(2.0), btn_y, hist_w, 22.0);

    // autoplay (invisible unless active: .autoplayoff { color: transparent })
    if e.autoplay {
        r.text("auto", vh(15.0), btn_y, btn_px, C_ACCENT, FONT_MAIN, 0, 0.0);
    }
    let auto_w = r.text_width("auto", btn_px, FONT_MAIN, 0.0).max(30.0);
    reg_btn(e, Hit::AutoBtn, vh(15.0), btn_y, auto_w, 22.0);

    // settings
    let set_color = if e.settings_open { C_ACCENT } else { C_WHITE };
    r.text("settings", vh(24.0), btn_y, btn_px, set_color, FONT_MAIN, 0, 0.0);
    let set_w = r.text_width("settings", btn_px, FONT_MAIN, 0.0);
    reg_btn(e, Hit::SettingsBtn, vh(24.0), btn_y, set_w, 22.0);

    // quit
    let quit_color = if e.quit_open { C_ACCENT } else { C_WHITE };
    let quit_w = r.text_width("quit", btn_px, FONT_MAIN, 0.0);
    let quit_right = W - vh(7.0);
    r.text("quit", quit_right, btn_y, btn_px, quit_color, FONT_MAIN, 2, 0.0);
    reg_btn(e, Hit::QuitBtn, quit_right - quit_w, btn_y, quit_w, 22.0);

    // ------------------------------------------------------------------
    // CRT scanline overlay (body.crt::before)
    // ------------------------------------------------------------------
    draw_scanlines(r);

    // ------------------------------------------------------------------
    // History log (#messagecontainer)
    // ------------------------------------------------------------------
    if e.log_open {
        let x = 0.02 * W;
        let y = 0.02 * W;
        let w = 0.96 * W;
        let h = 0.86 * H;
        let pad = vh(2.0);
        r.rect(x, y, w, h, 0x000000E6);
        border(r, x, y, w, h, 2.0, C_WHITE);
        let ix = x + 2.0 + pad;
        let iy = y + 2.0 + pad;
        let iw = w - 4.0 - 2.0 * pad;
        let ih = h - 4.0 - 2.0 * pad;
        let px = vh(2.0);
        let spacing = 0.15 * px;
        let mut lines: Vec<Line> = Vec::new();
        for entry in e.log.iter() {
            let left_plain = html::strip_tags(&entry.left_html);
            let left_color = class_color(&entry.left_class);
            let mut tokens: Vec<(String, u32)> = Vec::new();
            if !left_plain.is_empty() {
                tokens.push((left_plain, left_color));
            }
            let text_plain = html::strip_tags_keep_breaks(&entry.text_html);
            let mut sub_lines = text_plain.split('\n').peekable();
            while let Some(sub) = sub_lines.next() {
                for wd in html::words(sub) {
                    tokens.push((wd, C_WHITE));
                }
                if sub_lines.peek().is_some() {
                    // force break
                    wrap_tokens(r, &tokens, px, FONT_MAIN, spacing, iw, &mut lines);
                    tokens.clear();
                }
            }
            wrap_tokens(r, &tokens, px, FONT_MAIN, spacing, iw, &mut lines);
        }
        let lh = line_h(px);
        let total_h = lines.len() as f32 * lh;
        let max_scroll = (total_h - ih).max(0.0);
        if e.log_scroll > max_scroll {
            e.log_scroll = max_scroll;
        }
        r.push_clip(ix, iy, iw, ih);
        draw_token_lines(r, &lines, ix, iy, px, FONT_MAIN, spacing, e.log_scroll, ih, false, iw);
        r.pop_clip();
        e.hits.push(HitRegion { kind: Hit::HistoryArea, x, y, w, h });
    }

    // ------------------------------------------------------------------
    // Miasma log (#MIASMA)
    // ------------------------------------------------------------------
    if e.miasma_open {
        let x = 0.02 * W;
        let y = 0.02 * W;
        let w = vh(133.5);
        let h = 0.86 * H;
        let pad = vh(2.0);
        r.rect(x, y, w, h, C_MIASMA_BG);
        border(r, x, y, w, h, 2.0, C_WHITE);
        let ix = x + 2.0 + pad;
        let iy = y + 2.0 + pad;
        let iw = w - 4.0 - 2.0 * pad;
        let ih = h - 4.0 - 2.0 * pad;
        let px = vh(2.0);
        let spacing = 0.15 * px;
        let lh = line_h(px);
        let html_text = e.miasma_html();
        let blocks = html::parse_miasma(&html_text);
        // layout entries
        enum Entry {
            TextLine(String, bool),
            Blank,
            Button(String, f32, f32), // label, w, h
        }
        let mut entries: Vec<Entry> = Vec::new();
        for (bi, block) in blocks.iter().enumerate() {
            if bi > 0 {
                entries.push(Entry::Blank);
            }
            for l in &block.lines {
                if l.button {
                    let label = l.text.clone();
                    let bw = r.text_width(&label, 16.0, FONT_CONSOLA, 0.15 * 16.0) + 32.0 + 4.0;
                    let bh = line_h(16.0) + 32.0 + 4.0;
                    entries.push(Entry::Button(label, bw, bh));
                    entries.push(Entry::Blank);
                } else {
                    for wl in wrap_plain(r, &l.text, px, FONT_CONSOLA, spacing, iw) {
                        entries.push(Entry::TextLine(wl, l.center));
                    }
                }
            }
        }
        // compute heights
        let mut total_h = 0.0;
        let mut ys: Vec<f32> = Vec::new();
        for ent in &entries {
            ys.push(total_h);
            total_h += match ent {
                Entry::TextLine(_, _) => lh,
                Entry::Blank => lh * 0.8,
                Entry::Button(_, _, bh) => *bh + 4.0,
            };
        }
        total_h += lh;
        let max_scroll = (total_h - ih).max(0.0);
        if e.miasma_scroll > max_scroll {
            e.miasma_scroll = max_scroll;
        }
        let scroll = e.miasma_scroll;
        r.push_clip(ix, iy, iw, ih);
        for (idx, ent) in entries.iter().enumerate() {
            let ey = iy + ys[idx] - scroll;
            let visible = ey + lh + 64.0 >= iy && ey <= iy + ih;
            if !visible {
                continue;
            }
            match ent {
                Entry::TextLine(line, center) => {
                    if !line.is_empty() {
                        if *center {
                            r.text(line, ix + iw * 0.5, ey, px, C_MIASMA_FG, FONT_CONSOLA, 1, spacing);
                        } else {
                            r.text(line, ix, ey, px, C_MIASMA_FG, FONT_CONSOLA, 0, spacing);
                        }
                    }
                }
                Entry::Blank => {}
                Entry::Button(label, bw, bh) => {
                    let bx = ix + (iw - *bw) * 0.5;
                    r.rect(bx, ey, *bw, *bh, 0x252525FF);
                    border(r, bx, ey, *bw, *bh, 2.0, C_WHITE);
                    let tsp = 0.15 * 16.0;
                    r.text(label, bx + *bw * 0.5, ey + 2.0 + 16.0, 16.0, C_MIASMA_FG, FONT_CONSOLA, 1, tsp);
                    if ey + *bh >= iy && ey <= iy + ih {
                        e.hits.push(HitRegion {
                            kind: Hit::EndLog,
                            x: bx,
                            y: ey,
                            w: *bw,
                            h: *bh,
                        });
                    }
                }
            }
        }
        r.pop_clip();
        e.hits.push(HitRegion { kind: Hit::MiasmaArea, x, y, w, h });
    }

    // ------------------------------------------------------------------
    // Settings window
    // ------------------------------------------------------------------
    if e.settings_open {
        let x = vw(35.0);
        let y = vh(20.0);
        let w = vw(30.0);
        let pad = vh(4.0);
        let ix = x + 2.0 + pad;
        let iw = w - 4.0 - 2.0 * pad;
        let px = vh(2.0);
        let lh = line_h(px);
        let top = y + 2.0 + pad;
        let block_h = 46.0;
        let close_y = top + 4.0 * block_h + 34.0;
        let h = (close_y + 20.0 + pad + 2.0) - y;
        r.rect(x, y, w, h, 0x000000E6);
        border(r, x, y, w, h, 2.0, C_WHITE);

        let labels = ["Music volume", "SFX volume", "Autoplay speed", "History length"];
        let fracs = [
            e.settings.music_volume.clamp(0.0, 1.0),
            e.settings.sfx_volume.clamp(0.0, 1.0),
            ((e.settings.autoplay_slider - 40) as f32 / 80.0).clamp(0.0, 1.0),
            ((e.settings.history_length as f32 - 10.0) / 30.0).clamp(0.0, 1.0),
        ];
        for i in 0..4 {
            let by = top + i as f32 * block_h;
            r.text(labels[i], ix, by, px, C_WHITE, FONT_MAIN, 0, 0.0);
            let tx = ix;
            let tw = iw * 0.96;
            let ty = by + lh + 6.0;
            let track_h = 6.0;
            r.rect(tx, ty, tw, track_h, 0x666666FF);
            r.rect(tx, ty, tw * fracs[i], track_h, C_WHITE);
            let thumb_x = tx + tw * fracs[i] - 4.0;
            r.rect(thumb_x.max(tx - 4.0), ty - 5.0, 8.0, 16.0, C_WHITE);
            if e.settings_focus == i {
                border(r, tx - 3.0, ty - 7.0, tw + 6.0, 20.0, 1.0, C_ACCENT);
            }
            e.hits.push(HitRegion {
                kind: Hit::Slider(i as u8),
                x: tx,
                y: ty - 8.0,
                w: tw,
                h: 22.0,
            });
        }
        let fs_y = top + 4.0 * block_h + 4.0;
        r.text("toggle fullscreen", ix, fs_y, vh(3.0), C_WHITE, FONT_MAIN, 0, 0.0);
        r.text("close settings", ix, close_y, px, C_WHITE, FONT_MAIN, 0, 0.0);
        let cw = r.text_width("close settings", px, FONT_MAIN, 0.0);
        e.hits.push(HitRegion {
            kind: Hit::SettingsClose,
            x: ix - 4.0,
            y: close_y - 4.0,
            w: cw + 8.0,
            h: lh + 4.0,
        });
    }

    // ------------------------------------------------------------------
    // Quit window
    // ------------------------------------------------------------------
    if e.quit_open {
        let x = vw(35.0);
        let y = vh(30.0);
        let w = vw(30.0);
        let pad = vh(4.0);
        let ix = x + 2.0 + pad;
        let iw = w - 4.0 - 2.0 * pad;
        let px = vh(2.0);
        let top = y + 2.0 + pad;
        let btn_px = vh(3.0);
        let btn_y = top + line_h(px) + 14.0;
        let h = (btn_y + line_h(btn_px) + pad + 2.0) - y;
        r.rect(x, y, w, h, 0x000000E6);
        border(r, x, y, w, h, 2.0, C_WHITE);
        r.text("are you sure you want to quit?", ix + iw * 0.5, top, px, C_WHITE, FONT_MAIN, 1, 0.0);
        let yes_w = r.text_width("yeah", btn_px, FONT_MAIN, 0.0);
        let no_w = r.text_width("no", btn_px, FONT_MAIN, 0.0);
        let gap = vw(3.0);
        let total = yes_w + gap + no_w;
        let sx = ix + (iw - total) * 0.5;
        let yes_col = if e.quit_choice == 0 { C_ACCENT } else { C_WHITE };
        let no_col = if e.quit_choice == 1 { C_ACCENT } else { C_WHITE };
        r.text("yeah", sx, btn_y, btn_px, yes_col, FONT_MAIN, 0, 0.0);
        r.text("no", sx + yes_w + gap, btn_y, btn_px, no_col, FONT_MAIN, 0, 0.0);
        e.hits.push(HitRegion {
            kind: Hit::QuitYes,
            x: sx - 6.0,
            y: btn_y - 4.0,
            w: yes_w + 12.0,
            h: line_h(btn_px),
        });
        e.hits.push(HitRegion {
            kind: Hit::QuitNo,
            x: sx + yes_w + gap - 6.0,
            y: btn_y - 4.0,
            w: no_w + 12.0,
            h: line_h(btn_px),
        });
    }

    // ------------------------------------------------------------------
    // Curtains (splash screens)
    // ------------------------------------------------------------------
    let show_c1 = !e.curtain1_clicked || e.curtain1_alpha > 0.0;
    let show_c2 = !e.curtain2_clicked || e.curtain2_alpha > 0.0;
    if e.curtain_stage < 2 {
        // curtain2 first (underneath)
        if show_c2 {
            let a = e.curtain2_alpha.clamp(0.0, 1.0);
            r.rect(0.0, 0.0, W, H, black_color(a));
            let bg = "images/logo_bg.png";
            {
                let (iw, ih) = r.image_size(bg);
                if iw > 0.0 && ih > 0.0 {
                    let scale = (W / iw).max(H / ih);
                    let sw = iw * scale;
                    let sh = ih * scale;
                    r.image(bg, (W - sw) * 0.5, (H - sh) * 0.5, sw, sh, 0.0, 0.0, 1.0, 1.0, alpha_color(a));
                }
            }
            let logo = "images/logo_front.png";
            let (lw, lh_img) = r.image_size(logo);
            if lw > 0.0 && lh_img > 0.0 {
                let mut dw = vw(40.0);
                let mut dh = dw * lh_img / lw;
                if dw < lw && false {
                    dw = lw;
                    dh = lh_img;
                }
                if dw > W * 0.9 {
                    dw = W * 0.9;
                    dh = dw * lh_img / lw;
                }
                let dx = (W - dw) * 0.5;
                let dy = (H - dh) * 0.5;
                r.image(logo, dx, dy, dw, dh, 0.0, 0.0, 1.0, 1.0, alpha_color(a));
            }
        }
        if show_c1 {
            let a = e.curtain1_alpha.clamp(0.0, 1.0);
            r.rect(0.0, 0.0, W, H, black_color(a));
            let c1 = 0xFFFFFF00 | ((a * 255.0) as u32);
            r.text("game by nadia nova", W * 0.5, vh(45.0), 40.0, c1, FONT_MAIN, 1, 0.0);
            r.text("2025", W * 0.5, vh(45.0) + 56.0, 32.0, c1, FONT_MAIN, 1, 0.0);
        }
        draw_scanlines(r);
    }
}

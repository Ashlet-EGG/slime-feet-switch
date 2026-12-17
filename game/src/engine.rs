//! Slime Feet game engine - literal Rust port of the original `code.js` logic.
//! All state transitions mirror the JavaScript engine (Videotome:ADV mods).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::assets::Assets;
use crate::input::*;
use crate::story::{parse_story, ParsedLine};

pub const FONT_MAIN: u32 = 0;
pub const FONT_CONSOLA: u32 = 1;

pub trait Platform {
    fn log(&mut self, msg: &str);
    fn load_file(&mut self, path: &str) -> Option<Vec<u8>>;
    fn now_ms(&mut self) -> u64;
    fn audio_stop_all(&mut self);
    fn audio_music(&mut self, path: &str, looping: bool);
    fn audio_sfx(&mut self, path: &str, volume: f32);
    fn audio_set_music_volume(&mut self, v: f32);
    fn audio_set_sfx_volume(&mut self, v: f32);
    fn save_get(&mut self, key: &str) -> Option<String>;
    fn save_set(&mut self, key: &str, value: &str);
    fn exit(&mut self) {}
}

pub trait Renderer {
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, rgba: u32);
    fn image(
        &mut self,
        path: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        u0: f32,
        v0: f32,
        u1: f32,
        v1: f32,
        rgba: u32,
    );
    fn image_size(&mut self, path: &str) -> (f32, f32);
    fn text_width(&mut self, text: &str, px: f32, font: u32, letter_spacing: f32) -> f32;
    fn text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        px: f32,
        rgba: u32,
        font: u32,
        align: u32,
        letter_spacing: f32,
    );
    fn push_clip(&mut self, x: f32, y: f32, w: f32, h: f32);
    fn pop_clip(&mut self);
}

#[derive(Clone)]
pub struct DialogRow {
    pub left_html: String,
    pub left_class: String,
    pub text_html: String,
}

impl DialogRow {
    fn empty() -> DialogRow {
        DialogRow {
            left_html: String::new(),
            left_class: String::new(),
            text_html: String::new(),
        }
    }
    fn narration_empty() -> DialogRow {
        DialogRow {
            left_html: "&emsp;&emsp;&emsp;&emsp;".to_string(),
            left_class: "narration".to_string(),
            text_html: String::new(),
        }
    }
}

#[derive(Clone)]
pub struct ChoiceItem {
    pub id: String,
    pub text: String,
    pub destination: String,
}

#[derive(Clone)]
pub struct HistoryEntry {
    pub left_html: String,
    pub left_class: String,
    pub text_html: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Curtain,
    Progress,
    HistoryBtn,
    AutoBtn,
    SettingsBtn,
    QuitBtn,
    Choice(usize),
    EndLog,
    SettingsClose,
    Slider(u8),
    QuitYes,
    QuitNo,
    HistoryArea,
    MiasmaArea,
}

#[derive(Clone, Copy)]
pub struct HitRegion {
    pub kind: Hit,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl HitRegion {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    None,
    Slider(u8),
    History,
    Miasma,
}

#[derive(Clone)]
pub struct Settings {
    pub music_volume: f32,
    pub sfx_volume: f32,
    pub autoplay_speed_str: String,
    pub autoplay_speed: f64,
    pub history_length: i32,
    pub autoplay_slider: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            music_volume: 0.4,
            sfx_volume: 0.7,
            autoplay_speed_str: "70".to_string(),
            autoplay_speed: 70.0,
            history_length: 20,
            autoplay_slider: 70,
        }
    }
}

pub const AUTOPLAY_LENGTH_OFFSET: f64 = 50.0;
const SAVE_CHAPTER: &str = "savedChapter";
const SAVE_VARS: &str = "allVariables";
const SAVE_MUS_VOL: &str = "settingsMusicVolume";
const SAVE_SFX_VOL: &str = "settingsSFXVolume";
const SAVE_AUTO_SPEED: &str = "settingsAutoplaySpeed";
const SAVE_HIST_LEN: &str = "settingsHistoryLength";

pub struct Engine {
    pub assets: Assets,
    pub chapters: Vec<(String, Vec<String>)>,
    pub miasma_logs: Vec<String>,

    // code.js globals
    pub cur_chapter: String,
    pub current: usize,
    pub goto: Option<String>,
    pub came_from_check: bool,
    pub input_cooldown: bool,
    pub cooldown_until_ms: u64,
    pub clear: bool,
    pub autoplay: bool,
    pub autoplay_deadline_ms: u64,
    pub background: String,
    pub outcome: Vec<(String, String)>,
    pub choice_status: bool,
    pub in_menu: bool,
    pub in_miasma: bool,
    pub pause_input: bool,
    pub current_sfx: Option<String>,
    pub current_mus: Option<String>,
    pub gameplay_mus_volume: f32,
    pub gameplay_sfx_volume: f32,
    pub func_delay: bool,
    pub delayed_function: String,

    // settings (localStorage values)
    pub settings: Settings,

    // DOM state replicated
    pub rows: [DialogRow; 5],
    pub choices: Vec<ChoiceItem>,
    pub choice_window_hidden: bool,
    pub status_html: Option<String>,
    pub status_visible: bool,
    pub log: Vec<HistoryEntry>,
    pub log_open: bool,
    pub log_scroll: f32,
    pub settings_open: bool,
    pub quit_open: bool,
    pub quit_choice: usize,
    pub miasma_open: bool,
    pub miasma_num: u32,
    pub miasma_scroll: f32,
    pub miasma_cache: Vec<(u32, String)>,

    // visuals
    pub bg1_bg: Option<String>,
    pub fg_path: Option<String>,
    pub fg_hidden: bool,
    pub bg1_hidden: bool,
    pub body_bg: Option<String>,
    pub body_fullbg: bool,
    pub body_standard: bool,
    pub dial_transparent: bool,
    pub curtain_stage: u8, // 0: curtain1, 1: curtain2, 2: game
    pub curtain1_clicked: bool,
    pub curtain2_clicked: bool,
    pub curtain1_alpha: f32,
    pub curtain2_alpha: f32,
    pub theme: Option<String>,

    // game variables
    pub vars: Vec<(String, String)>,

    // ui / input
    pub hits: Vec<HitRegion>,
    pub settings_focus: usize,
    pub choice_focus: Option<usize>,
    pub drag: Drag,
    pub drag_last_y: f32,
    pub scroll_repeat_at_ms: u64,
    pub now_ms: u64,
    pub last_update_ms: u64,
    pub exit_requested: bool,
    pub touched_progress_block: bool,
}

impl Engine {
    pub fn new(plat: &mut dyn Platform) -> Result<Engine, String> {
        let story_bytes = plat
            .load_file("story.txt")
            .ok_or_else(|| "romfs:/story.txt missing (run the extract step with your game copy)".to_string())?;
        let story = String::from_utf8_lossy(&story_bytes).to_string();
        let assets_bytes = plat
            .load_file("assets.txt")
            .ok_or_else(|| "romfs:/assets.txt missing".to_string())?;
        let assets = Assets::parse(&String::from_utf8_lossy(&assets_bytes));
        let chapters = parse_story(&story);

        let mut miasma_logs = Vec::new();
        for n in 1..=9u32 {
            let s = plat
                .load_file(&format!("miasma_{}.txt", n))
                .map(|b| String::from_utf8_lossy(&b).to_string())
                .unwrap_or_default();
            miasma_logs.push(s);
        }

        let mut settings = Settings::default();
        // --- setSettings() ---
        let mv = match plat.save_get(SAVE_MUS_VOL) {
            Some(v) => v,
            None => {
                plat.save_set(SAVE_MUS_VOL, "0.4");
                "0.4".to_string()
            }
        };
        settings.music_volume = mv.parse::<f32>().unwrap_or(0.4);
        // localStorage.getItem on the next run yields the string; keep normalised value
        if plat.save_get(SAVE_MUS_VOL).as_deref() != Some(mv.as_str()) {
            plat.save_set(SAVE_MUS_VOL, &fmt_num(settings.music_volume as f64));
        }

        let sv = match plat.save_get(SAVE_SFX_VOL) {
            Some(v) => v,
            None => {
                plat.save_set(SAVE_SFX_VOL, "0.7");
                "0.7".to_string()
            }
        };
        settings.sfx_volume = sv.parse::<f32>().unwrap_or(0.7);

        let astr = match plat.save_get(SAVE_AUTO_SPEED) {
            Some(v) => v,
            None => {
                plat.save_set(SAVE_AUTO_SPEED, "70");
                "70".to_string()
            }
        };
        settings.autoplay_speed_str = astr.clone();
        settings.autoplay_speed = astr.parse::<f64>().unwrap_or(70.0);
        settings.autoplay_slider = round_f64(20.0 + (settings.autoplay_speed - 120.0).abs()) as i32;

        let hl = match plat.save_get(SAVE_HIST_LEN) {
            Some(v) => v,
            None => {
                plat.save_set(SAVE_HIST_LEN, "20");
                "20".to_string()
            }
        };
        settings.history_length = hl.parse::<i32>().unwrap_or(20);

        // assets.js: load savedChapter & variables
        let cur_chapter = plat.save_get(SAVE_CHAPTER).unwrap_or_else(|| "START".to_string());
        let vars = match plat.save_get(SAVE_VARS) {
            Some(v) => decode_vars(&v),
            None => Vec::new(),
        };

        let bg_title = assets.bg("BG_TITLE");
        let fg_blank = assets.fg("FG_BLANK");
        let now = plat.now_ms();

        let mut rows: [DialogRow; 5] = [
            DialogRow::empty(),
            DialogRow::empty(),
            DialogRow::empty(),
            DialogRow::empty(),
            DialogRow::empty(),
        ];
        rows[1].text_html = "click to continue,<br> spacebar and enter works too".to_string();
        rows[2].text_html = "hold down space or enter to proceed fast".to_string();
        rows[3].text_html = "A for Automode".to_string();

        Ok(Engine {
            assets,
            chapters,
            miasma_logs,
            cur_chapter,
            current: 0,
            goto: None,
            came_from_check: false,
            input_cooldown: false,
            cooldown_until_ms: 0,
            clear: false,
            autoplay: false,
            autoplay_deadline_ms: 0,
            background: "bg1".to_string(),
            outcome: Vec::new(),
            choice_status: false,
            in_menu: false,
            in_miasma: false,
            pause_input: true,
            current_sfx: None,
            current_mus: None,
            gameplay_mus_volume: 1.0,
            gameplay_sfx_volume: 1.0,
            func_delay: false,
            delayed_function: String::new(),
            settings,
            rows,
            choices: Vec::new(),
            choice_window_hidden: true,
            status_html: None,
            status_visible: false,
            log: Vec::new(),
            log_open: false,
            log_scroll: 0.0,
            settings_open: false,
            quit_open: false,
            quit_choice: 1,
            miasma_open: false,
            miasma_num: 0,
            miasma_scroll: 0.0,
            miasma_cache: Vec::new(),
            bg1_bg: bg_title,
            fg_path: fg_blank,
            fg_hidden: false,
            bg1_hidden: false,
            body_bg: None,
            body_fullbg: false,
            body_standard: true,
            dial_transparent: false,
            curtain_stage: 0,
            curtain1_clicked: false,
            curtain2_clicked: false,
            curtain1_alpha: 1.0,
            curtain2_alpha: 1.0,
            theme: None,
            vars,
            hits: Vec::new(),
            settings_focus: 0,
            choice_focus: None,
            drag: Drag::None,
            drag_last_y: 0.0,
            scroll_repeat_at_ms: 0,
            now_ms: now,
            last_update_ms: now,
            exit_requested: false,
            touched_progress_block: false,
        })
    }

    // ------------------------------------------------------------------
    // Variables
    // ------------------------------------------------------------------
    pub fn var_get(&self, key: &str) -> Option<&str> {
        for (k, v) in &self.vars {
            if k == key {
                return Some(v.as_str());
            }
        }
        None
    }

    fn var_set(&mut self, key: &str, value: &str) {
        for kv in self.vars.iter_mut() {
            if kv.0 == key {
                kv.1 = value.to_string();
                return;
            }
        }
        self.vars.push((key.to_string(), value.to_string()));
    }

    fn save_vars(&mut self, plat: &mut dyn Platform) {
        let encoded = encode_vars(&self.vars);
        plat.save_set(SAVE_VARS, &encoded);
    }

    // ------------------------------------------------------------------
    // Audio helpers (musicPlayer / sfxPlayer)
    // ------------------------------------------------------------------
    pub fn music_player(&mut self, plat: &mut dyn Platform, track: &str) {
        let path = match self.assets.music_path(track) {
            Some(p) => p,
            None => {
                plat.log(&format!("musicPlayer: unknown track {}", track));
                return;
            }
        };
        plat.audio_stop_all();
        let looping = track.contains("MUS");
        plat.audio_music(&path, looping);
        let vol = self.settings.music_volume * self.gameplay_mus_volume;
        plat.audio_set_music_volume(vol);
        self.current_mus = Some(track.to_string());
    }

    pub fn sfx_player(&mut self, plat: &mut dyn Platform, track: &str) {
        let path = match self.assets.music_path(track) {
            Some(p) => p,
            None => {
                plat.log(&format!("sfxPlayer: unknown track {}", track));
                return;
            }
        };
        let vol;
        if track != "SFX_TEXT" {
            self.current_sfx = Some(track.to_string());
            vol = self.settings.sfx_volume * self.gameplay_sfx_volume;
        } else {
            vol = self.settings.sfx_volume;
        }
        plat.audio_sfx(&path, vol);
    }

    // ------------------------------------------------------------------
    // Settings side effects
    // ------------------------------------------------------------------
    fn apply_music_volume(&mut self, plat: &mut dyn Platform) {
        plat.save_set(SAVE_MUS_VOL, &fmt_num(self.settings.music_volume as f64));
        if self.current_mus.is_some() {
            let v = self.settings.music_volume * self.gameplay_mus_volume;
            plat.audio_set_music_volume(v);
        }
    }

    fn apply_sfx_volume(&mut self, plat: &mut dyn Platform) {
        plat.save_set(SAVE_SFX_VOL, &fmt_num(self.settings.sfx_volume as f64));
        if self.current_sfx.is_some() {
            let v = self.settings.sfx_volume * self.gameplay_sfx_volume;
            plat.audio_set_sfx_volume(v);
        }
    }

    pub fn set_slider_value(&mut self, plat: &mut dyn Platform, slider: u8, value: f32) {
        match slider {
            0 => {
                self.settings.music_volume = round_f32(value * 10.0) / 10.0;
                self.settings.music_volume = self.settings.music_volume.clamp(0.0, 1.0);
                self.apply_music_volume(plat);
            }
            1 => {
                self.settings.sfx_volume = round_f32(value * 10.0) / 10.0;
                self.settings.sfx_volume = self.settings.sfx_volume.clamp(0.0, 1.0);
                self.apply_sfx_volume(plat);
            }
            2 => {
                // slider range 40..120 step 10, stored inverted 20 + |slider-120|
                let v = (round_f32(value) / 10.0 * 10.0).clamp(40.0, 120.0) as i32;
                self.settings.autoplay_slider = v;
                let stored = 20 + (v - 120).abs();
                self.settings.autoplay_speed = stored as f64;
                self.settings.autoplay_speed_str = format!("{}", stored);
                plat.save_set(SAVE_AUTO_SPEED, &self.settings.autoplay_speed_str);
            }
            _ => {
                let v = (round_f32(value) / 2.0 * 2.0).clamp(10.0, 40.0) as i32;
                self.settings.history_length = v;
                plat.save_set(SAVE_HIST_LEN, &format!("{}", v));
            }
        }
    }

    fn adjust_slider_step(&mut self, plat: &mut dyn Platform, slider: u8, dir: i32) {
        match slider {
            0 => {
                let v = self.settings.music_volume + 0.1 * dir as f32;
                self.settings.music_volume = (round_f32(v * 10.0) / 10.0).clamp(0.0, 1.0);
                self.apply_music_volume(plat);
            }
            1 => {
                let v = self.settings.sfx_volume + 0.1 * dir as f32;
                self.settings.sfx_volume = (round_f32(v * 10.0) / 10.0).clamp(0.0, 1.0);
                self.apply_sfx_volume(plat);
            }
            2 => {
                let v = (self.settings.autoplay_slider + 10 * dir).clamp(40, 120);
                self.settings.autoplay_slider = v;
                let stored = 20 + (v - 120).abs();
                self.settings.autoplay_speed = stored as f64;
                self.settings.autoplay_speed_str = format!("{}", stored);
                plat.save_set(SAVE_AUTO_SPEED, &self.settings.autoplay_speed_str);
            }
            _ => {
                let v = (self.settings.history_length + 2 * dir).clamp(10, 40);
                self.settings.history_length = v;
                plat.save_set(SAVE_HIST_LEN, &format!("{}", v));
            }
        }
    }

    // ------------------------------------------------------------------
    // Autoplay timer - calcAutoSpeed()
    // ------------------------------------------------------------------
    pub fn calc_auto_speed(&self) -> u64 {
        let settings_speed = self.settings.autoplay_speed_str.clone();
        let text3_len = self.rows[2].text_html.chars().count() as f64;
        let half = text3_len * 0.5;
        // Intentional bug-for-bug parity with code.js calcAutoSpeed():
        // `settingsSpeed` is a string, so `settingsSpeed + (len * 0.5)` does
        // string concatenation ("70" + "42" = "7042"), not addition. The
        // result is then compared against settingsSpeed * 50. Do NOT "fix"
        // this into numeric addition; the autoplay timing depends on it.
        let combined = format!("{}{}", settings_speed, fmt_js_number(half));
        let mut speed = combined.parse::<f64>().unwrap_or(f64::NAN);
        let limit = self.settings.autoplay_speed * AUTOPLAY_LENGTH_OFFSET;
        if speed < limit {
            speed = limit;
        }
        if speed.is_nan() || speed < 0.0 {
            0
        } else {
            speed as u64
        }
    }

    pub fn toggle_autoplay(&mut self, now: u64) {
        if !self.autoplay {
            self.autoplay_deadline_ms = 0;
            self.autoplay = true;
            let delay = self.calc_auto_speed();
            self.autoplay_deadline_ms = now + delay;
        } else {
            self.autoplay_deadline_ms = 0;
            self.autoplay = false;
        }
    }

    // ------------------------------------------------------------------
    // Menus / toggles
    // ------------------------------------------------------------------
    pub fn toggle_history(&mut self) {
        if !self.quit_open && !self.settings_open {
            self.log_open = !self.log_open;
            self.fg_hidden = self.log_open;
            self.in_menu = !self.in_menu;
            if self.log_open {
                self.log_scroll = 0.0;
            }
        }
    }

    pub fn toggle_settings(&mut self) {
        if !self.quit_open && !self.log_open {
            self.settings_open = !self.settings_open;
            self.in_menu = self.settings_open;
            if self.settings_open {
                self.settings_focus = 0;
            }
        }
    }

    fn quit_click(&mut self) {
        if !self.quit_open {
            if !self.settings_open && !self.log_open {
                if self.in_miasma {
                    self.quit_open = true;
                }
                if self.pause_input || self.in_menu {
                    return;
                }
                self.in_menu = true;
                self.quit_open = true;
                self.quit_choice = 1;
            }
        } else {
            self.in_menu = false;
            self.quit_open = false;
        }
    }

    fn quit_no(&mut self) {
        self.in_menu = false;
        self.quit_open = false;
    }

    fn quit_yes(&mut self, plat: &mut dyn Platform) {
        self.clear_save(plat);
        self.exit_requested = true;
        plat.exit();
    }

    fn clear_save(&mut self, plat: &mut dyn Platform) {
        plat.save_set(SAVE_CHAPTER, "START");
        plat.save_set(SAVE_VARS, &encode_vars(&[]));
        self.vars.clear();
    }

    fn escape(&mut self) {
        self.quit_open = false;
        self.settings_open = false;
        self.log_open = false;
        self.fg_hidden = true;
        self.in_menu = false;
    }

    // ------------------------------------------------------------------
    // Dialog / chapter logic
    // ------------------------------------------------------------------
    pub fn change_chapter(&mut self, plat: &mut dyn Platform, target: &str, now: u64) {
        self.cur_chapter = target.to_string();
        self.current = 0;
        self.choice_status = false;
        self.choices.clear();
        self.choice_focus = None;
        if !self.came_from_check && !self.autoplay {
            self.progress(plat, now);
        } else {
            self.came_from_check = false;
        }
        self.choice_window_hidden = true;
    }

    pub fn progress(&mut self, plat: &mut dyn Platform, now: u64) {
        if self.input_cooldown {
            return;
        }
        self.input_cooldown = true;
        self.cooldown_until_ms = now + 300;

        if !self.choice_status && !self.in_menu {
            if self.func_delay {
                let code = core::mem::take(&mut self.delayed_function);
                self.func_delay = false;
                self.run_func(plat, &code, now);
            }
            let chapter = match self.chapters.iter().find(|(t, _)| *t == self.cur_chapter) {
                Some((_, lines)) => lines.clone(),
                None => {
                    plat.log("GOTO error: chapter does not exist");
                    return;
                }
            };
            if chapter.is_empty() {
                return;
            }
            if self.current != chapter.len() - 1 {
                self.current += 1;
                let line = chapter[self.current].clone();
                self.update_dialog(plat, &line, now);
            } else {
                plat.log("tried to progress but this block has ended. are you waiting on a choice?");
            }
        } else if self.autoplay && self.in_menu {
            let delay = self.calc_auto_speed();
            self.autoplay_deadline_ms = now + delay;
        } else {
            plat.log("failed to progress. are you reading the log or waiting on a choice?");
        }
    }

    fn log_message(&mut self, left_html: &str, left_class: &str, text_html: &str) {
        self.log.push(HistoryEntry {
            left_html: left_html.to_string(),
            left_class: left_class.to_string(),
            text_html: text_html.to_string(),
        });
        if (self.log.len() as i32) >= self.settings.history_length {
            if !self.log.is_empty() {
                self.log.remove(0);
            }
        }
    }

    fn update_dialog(&mut self, plat: &mut dyn Platform, raw: &str, now: u64) {
        let mut p = ParsedLine::parse(raw);

        // MIASMA LOG (returns early, before anything else happens)
        if p.miasma_log {
            let log_html = if let Some(n) = p.miasma_num {
                self.miasma_cache.clear();
                self.miasma_num = n;
                self.miasma_logs
                    .get((n - 1) as usize)
                    .cloned()
                    .unwrap_or_default()
            } else {
                String::new()
            };
            self.miasma_cache.push((self.miasma_num, log_html));
            if p.miasma_num == Some(1) {
                plat.log("achievement: miasma");
            } else if p.miasma_num == Some(8) {
                plat.log("achievement: slimefeet");
            }
            self.miasma_scroll = 0.0;
            self.miasma_open = true;
            self.in_menu = true;
            self.in_miasma = true;
            return;
        }

        // JS FUNCTION TAG
        if let Some(code) = &p.func {
            let code = code.clone();
            self.run_func(plat, &code, now);
        }
        if let Some(code) = &p.func_delay {
            self.delayed_function = code.clone();
            self.func_delay = true;
        }

        // THEME TAG
        if let Some(theme) = &p.theme {
            if theme.is_empty() {
                self.theme = None;
            } else {
                self.theme = Some(format!("theme/{}.css", theme));
            }
        }

        // VOLUME TAGS
        if let Some(v) = &p.mus_vol {
            self.gameplay_mus_volume = v.parse::<f32>().unwrap_or(f32::NAN);
            if self.current_mus.is_some() {
                let vol = self.settings.music_volume * self.gameplay_mus_volume;
                plat.audio_set_music_volume(vol);
            }
        }
        if let Some(v) = &p.sfx_vol {
            self.gameplay_sfx_volume = v.parse::<f32>().unwrap_or(f32::NAN);
        }

        // MODE TAG
        if let Some(mode) = &p.mode {
            self.set_mode(mode);
        }

        // STATUS TAG
        if let Some(text) = &p.status {
            self.status_html = Some(text.clone());
            self.status_visible = true;
        }
        if p.clear_status {
            self.status_html = None;
            self.status_visible = false;
        }

        // SET TAG
        if !p.sets.is_empty() {
            for (k, v) in p.sets.clone() {
                self.var_set(&k, &v);
            }
            self.save_vars(plat);
        }

        // OPP TAG
        // Parity note: code.js does NOT persist variables after an OPP tag
        // (only SET calls localStorage.setObject("allVariables", ...)).
        // OPP results therefore stay in memory until the next SET or exit.
        if !p.opps.is_empty() {
            for (target, op, value) in p.opps.clone() {
                let old = self.var_get(&target).unwrap_or("").to_string();
                let a = js_parse_float(&old);
                let b = js_parse_float(&value);
                let new_val = match op.as_str() {
                    "ADD" => a + b,
                    "SUB" => a - b,
                    "MUL" => a * b,
                    "DIV" => a / b,
                    _ => {
                        plat.log("OPP warning: Did not recognise opperation name");
                        continue;
                    }
                };
                self.var_set(&target, &fmt_js_number(new_val));
            }
        }

        // CHECK TAG
        // Parity: code.js toggles #choicewindow on CHECK and writes `goto`.
        // The jump runs at the end of updateDialog with cameFromCheck=true.
        if let Some((v1, v2, op, out1, out2)) = p.check.clone() {
            self.choice_window_hidden = !self.choice_window_hidden;
            // substitute variables when truthy (JS: if (GAMEVARS[x]))
            let a = self.js_truthy_var(&v1);
            let b = self.js_truthy_var(&v2);
            let result = js_compare(&a, &b, &op);
            self.goto = Some(if result { out1 } else { out2 });
        }

        // CHOICE TAG
        if !p.choices.is_empty() {
            for (id, text, dest) in p.choices.clone() {
                // choice[id] = text; outcome[id] = destination; updateChoices(...)
                self.outcome.push((id.clone(), dest.clone()));
                self.choices.push(ChoiceItem {
                    id,
                    text,
                    destination: dest,
                });
            }
            self.choice_window_hidden = false;
        }

        // REMOVE CHOICE TAG
        if !p.removes.is_empty() {
            for text in p.removes.clone() {
                match self.choices.iter().position(|c| c.text == text) {
                    Some(idx) => {
                        self.choices.remove(idx);
                        if let Some(f) = self.choice_focus {
                            if f >= self.choices.len() {
                                self.choice_focus = None;
                            }
                        }
                    }
                    None => {
                        plat.log("REMOVE error: choice text not found");
                        return;
                    }
                }
            }
            if self.choices.is_empty() {
                self.choice_window_hidden = true;
            }
        }

        // GOTO TAG
        // Parity: a plain GOTO overrides a CHECK result and also toggles
        // #choicewindow, exactly like code.js.
        if let Some(g) = &p.goto {
            self.goto = Some(g.clone());
            self.choice_window_hidden = !self.choice_window_hidden;
        }

        // BG IMAGE TAG
        if let Some(bg) = &p.bg {
            let path = self.assets.bg(bg);
            if self.background == "bg1" {
                self.bg1_bg = path;
            } else {
                self.body_bg = path;
            }
        }

        // FG IMAGE TAG
        if let Some(fg) = &p.fg {
            self.fg_path = self.assets.fg(fg);
        }

        // MUSIC TAG
        if let Some(mus) = &p.mus {
            self.music_player(plat, &mus);
        }

        // SFX TAG
        if let Some(sfx) = &p.sfx {
            self.sfx_player(plat, &sfx);
        }

        // CHARACTER SPEAKING TAG
        let speaker: String = if p.has_chara {
            match self.assets.speaker(&p.speaker) {
                Some(name) => name,
                None => p.speaker.clone(),
            }
        } else {
            "narration".to_string()
        };

        // CLEAR TAG
        self.clear = p.clear;

        // FIND VARIABLES IN STRING (before trim)
        let mut work: String = raw.to_string();
        if let Some((full, name)) = &p.var_ref {
            if let Some(val) = self.var_get(name) {
                let val = val.to_string();
                if let Some(pos) = work.find(full.as_str()) {
                    work.replace_range(pos..pos + full.len(), &val);
                }
            } else {
                plat.log("Variable warning: did not find variable in surrounding $ symbols");
            }
        }

        // TRIM COMMANDS FROM STRING: /(?<=\ \-\ ).*/ (stops before \r / \n)
        let mut text: String = if let Some(pos) = work.find(" - ") {
            let rest = &work[pos + 3..];
            match rest.find(|c| c == '\r' || c == '\n') {
                Some(e) => rest[..e].to_string(),
                None => rest.to_string(),
            }
        } else {
            work.clone()
        };

        // UPDATE DIALOG BOXES
        let newline5left: String;
        let newline5leftclass: String;
        if speaker != "narration" {
            text = format!("「&nbsp;{}&nbsp;」", text);
            newline5left = speaker.clone();
            newline5leftclass = speaker.clone();
        } else {
            newline5left = "&emsp;&emsp;&emsp;&emsp;".to_string();
            newline5leftclass = "narration".to_string();
        }

        if self.clear {
            // Parity with code.js: on CLEARSCREEN all older rows and the
            // message log are cleared. The current line always goes to the
            // last row (row 4); speaker/narration differ only in its left cell,
            // which is already computed above.
            for r in self.rows.iter_mut() {
                *r = DialogRow::narration_empty();
            }
            self.rows[4] = DialogRow {
                left_html: newline5left.clone(),
                left_class: newline5leftclass.clone(),
                text_html: text.clone(),
            };
            self.log.clear();
        } else {
            let old2 = self.rows[1].clone();
            let old3 = self.rows[2].clone();
            let old4 = self.rows[3].clone();
            let old5 = self.rows[4].clone();
            self.rows[0] = old2;
            self.rows[1] = old3;
            self.rows[2] = old4;
            self.rows[3] = old5;
            self.rows[4] = DialogRow {
                left_html: newline5left.clone(),
                left_class: newline5leftclass.clone(),
                text_html: text.clone(),
            };
        }
        let row5_left = newline5left.clone();
        let row5_class = newline5leftclass.clone();
        let row5_text = self.rows[4].text_html.clone();

        self.log_message(&row5_left, &row5_class, &row5_text);

        if self.autoplay {
            let delay = self.calc_auto_speed();
            self.autoplay_deadline_ms = now + delay;
        }

        self.sfx_player(plat, "SFX_TEXT");

        if let Some(g) = self.goto.take() {
            if g.ends_with("_SAVE") {
                plat.save_set(SAVE_CHAPTER, &g);
            }
            self.came_from_check = true;
            self.change_chapter(plat, &g, now);
        }
    }

    // ------------------------------------------------------------------
    // FUNC / FUNCDELAY: small safe subset of JS (no JS runtime on Switch)
    // ------------------------------------------------------------------
    fn run_func(&mut self, plat: &mut dyn Platform, code: &str, now: u64) {
        for stmt in split_js(code, false) {
            let stmt = stmt.trim();
            if stmt.is_empty() {
                continue;
            }
            if !self.run_func_stmt(plat, stmt, now) {
                plat.log(&format!("FUNC unsupported (no JS runtime): {}", stmt));
            }
        }
    }

    fn run_func_stmt(&mut self, plat: &mut dyn Platform, stmt: &str, now: u64) -> bool {
        // console.log(...) / console.warn(...)
        if let Some(rest) = stmt.strip_prefix("console.") {
            if let Some(open) = rest.find('(') {
                if rest.ends_with(')') {
                    let inner = &rest[open + 1..rest.len() - 1];
                    let args = split_js(inner, true);
                    let mut line = String::new();
                    for a in args {
                        let a = a.trim();
                        if a.is_empty() {
                            continue;
                        }
                        let v = self.eval_js_expr(plat, a).unwrap_or_else(|| a.to_string());
                        if !line.is_empty() {
                            line.push(' ');
                        }
                        line.push_str(&v);
                    }
                    plat.log(&line);
                    return true;
                }
            }
        }
        // localStorage.setItem(key, value) / removeItem(key)
        if let Some(rest) = stmt.strip_prefix("localStorage.") {
            if let Some(open) = rest.find('(') {
                if rest.ends_with(')') {
                    let name = rest[..open].trim();
                    let inner = &rest[open + 1..rest.len() - 1];
                    let args = split_js(inner, true);
                    match name {
                        "setItem" if args.len() == 2 => {
                            let k = self.eval_js_expr(plat, args[0].trim());
                            let v = self.eval_js_expr(plat, args[1].trim());
                            if let (Some(k), Some(v)) = (k, v) {
                                plat.save_set(&k, &v);
                                return true;
                            }
                        }
                        "removeItem" if args.len() == 1 => {
                            if let Some(k) = self.eval_js_expr(plat, args[0].trim()) {
                                plat.save_set(&k, "");
                                return true;
                            }
                        }
                        _ => {}
                    }
                }
            }
            return false;
        }
        // GAMEVARS.name = expr / GAMEVARS['name'] = expr
        if let Some(rest) = stmt.strip_prefix("GAMEVARS") {
            if let Some(eq) = rest.find('=') {
                if rest.as_bytes().get(eq + 1) != Some(&b'=') {
                    let lhs = rest[..eq].trim();
                    let rhs = rest[eq + 1..].trim();
                    let key = if let Some(k) = lhs.strip_prefix('.') {
                        Some(k.trim().to_string())
                    } else if lhs.starts_with('[') && lhs.ends_with(']') {
                        self.eval_js_expr(plat, &lhs[1..lhs.len() - 1])
                    } else {
                        None
                    };
                    if let (Some(key), Some(val)) = (key, self.eval_js_expr(plat, rhs)) {
                        self.var_set(&key, &val);
                        return true;
                    }
                }
            }
            return false;
        }
        // Function call: name(args)
        if let Some(open) = stmt.find('(') {
            if stmt.ends_with(')') {
                let name = stmt[..open].trim();
                let inner = &stmt[open + 1..stmt.len() - 1];
                let raw_args = split_js(inner, true);
                let mut args: Vec<String> = Vec::new();
                if !(raw_args.len() == 1 && raw_args[0].trim().is_empty()) {
                    for a in raw_args {
                        match self.eval_js_expr(plat, a.trim()) {
                            Some(v) => args.push(v),
                            None => return false,
                        }
                    }
                }
                match (name, args.len()) {
                    ("progress", 0) => {
                        self.progress(plat, now);
                        return true;
                    }
                    ("toggleAutoplay", 0) => {
                        self.toggle_autoplay(now);
                        return true;
                    }
                    ("toggleHistory", 0) | ("togglehistory", 0) => {
                        self.toggle_history();
                        return true;
                    }
                    ("toggleSettings", 0) => {
                        self.toggle_settings();
                        return true;
                    }
                    ("clearHistory", 0) => {
                        self.log.clear();
                        return true;
                    }
                    ("clearSave", 0) => {
                        self.clear_save(plat);
                        return true;
                    }
                    ("changeChapter", 1) => {
                        let a = args[0].clone();
                        self.change_chapter(plat, &a, now);
                        return true;
                    }
                    ("musicPlayer", 1) => {
                        let a = args[0].clone();
                        self.music_player(plat, &a);
                        return true;
                    }
                    ("sfxPlayer", 1) => {
                        let a = args[0].clone();
                        self.sfx_player(plat, &a);
                        return true;
                    }
                    ("displayStatus", 1) => {
                        self.status_html = Some(args[0].clone());
                        self.status_visible = true;
                        return true;
                    }
                    ("mode", 1) => {
                        let a = args[0].clone();
                        self.set_mode(&a);
                        return true;
                    }
                    _ => {}
                }
            }
        }
        false
    }

    fn eval_js_expr(&mut self, plat: &mut dyn Platform, expr: &str) -> Option<String> {
        let parts = split_plus(expr);
        if parts.is_empty() {
            return None;
        }
        let mut out = String::new();
        for part in parts {
            let part = part.trim();
            let v = if part.starts_with('\'') || part.starts_with('"') {
                parse_js_string(part)?
            } else if part == "true" || part == "false" || part == "null" || part == "undefined" {
                if part == "true" {
                    "true".to_string()
                } else if part == "false" {
                    "false".to_string()
                } else {
                    String::new()
                }
            } else if is_js_number_literal(part) {
                part.to_string()
            } else if let Some(rest) = part.strip_prefix("GAMEVARS.") {
                self.var_get(rest.trim()).unwrap_or("").to_string()
            } else if let Some(rest) = part.strip_prefix("GAMEVARS[") {
                if rest.ends_with(']') {
                    let k = self.eval_js_expr(plat, &rest[..rest.len() - 1])?;
                    self.var_get(&k).unwrap_or("").to_string()
                } else {
                    return None;
                }
            } else {
                let _ = plat;
                return None;
            };
            out.push_str(&v);
        }
        Some(out)
    }

    fn set_mode(&mut self, target: &str) {
        match target {
            "standard" => {
                self.background = "bg1".to_string();
                self.body_fullbg = false;
                self.body_standard = true;
                self.body_bg = None;
                self.bg1_hidden = false;
                self.dial_transparent = false;
            }
            "fullBG" => {
                self.background = "body".to_string();
                self.bg1_hidden = true;
                self.bg1_bg = Some("images/blank.png".to_string());
                self.body_fullbg = true;
            }
            "borderless" => {
                self.background = "bg1".to_string();
                self.bg1_hidden = true;
                self.dial_transparent = true;
            }
            "borderlessfullBG" => {
                self.background = "body".to_string();
                self.bg1_hidden = true;
                self.bg1_bg = Some("images/blank.png".to_string());
                self.dial_transparent = true;
                self.body_fullbg = true;
            }
            _ => {}
        }
    }

    fn js_truthy_var(&self, v: &str) -> String {
        if let Some(val) = self.var_get(v) {
            if is_js_truthy(val) {
                return val.to_string();
            }
        }
        v.to_string()
    }

    // ------------------------------------------------------------------
    // Miasma log close
    // ------------------------------------------------------------------
    fn close_miasma(&mut self, now: u64) {
        self.miasma_open = false;
        self.in_menu = false;
        self.in_miasma = false;
        self.toggle_autoplay(now);
        self.toggle_autoplay(now);
    }

    // ------------------------------------------------------------------
    // Hit handling (clicks / taps)
    // ------------------------------------------------------------------
    fn hit_at(&self, x: f32, y: f32) -> Option<HitRegion> {
        for h in self.hits.iter().rev() {
            if h.contains(x, y) {
                return Some(*h);
            }
        }
        None
    }

    fn activate(&mut self, plat: &mut dyn Platform, hit: Hit, now: u64) {
        match hit {
            Hit::Curtain => self.curtain_click(plat),
            Hit::Progress => self.progress_click(plat, now),
            Hit::HistoryBtn => {
                if self.pause_input {
                    return;
                }
                self.toggle_history();
            }
            Hit::AutoBtn => {
                if self.pause_input || self.in_menu {
                    return;
                }
                self.toggle_autoplay(now);
            }
            Hit::SettingsBtn => self.toggle_settings(),
            Hit::QuitBtn => self.quit_click(),
            Hit::Choice(i) => {
                if let Some(c) = self.choices.get(i).cloned() {
                    self.change_chapter(plat, &c.destination, now);
                }
            }
            Hit::EndLog => self.close_miasma(now),
            Hit::SettingsClose => self.toggle_settings(),
            Hit::QuitYes => self.quit_yes(plat),
            Hit::QuitNo => self.quit_no(),
            // Slider taps and drags are handled in `update` because they need
            // the touch x position; activate has no coordinates.
            Hit::Slider(_) => {}
            Hit::HistoryArea | Hit::MiasmaArea => {}
        }
    }

    fn progress_click(&mut self, plat: &mut dyn Platform, now: u64) {
        if !self.pause_input && !self.in_menu {
            if self.autoplay {
                self.toggle_autoplay(now);
            }
            self.progress(plat, now);
        }
    }

    fn curtain_click(&mut self, plat: &mut dyn Platform) {
        match self.curtain_stage {
            0 => {
                self.curtain_stage = 1;
                self.curtain1_clicked = true;
                self.music_player(plat, "MUS_PC");
                self.sfx_player(plat, "SFX_LOG");
            }
            1 => {
                self.curtain_stage = 2;
                self.curtain1_clicked = true;
                self.curtain2_clicked = true;
                self.pause_input = false;
                self.music_player(plat, "SFX_LOG");
            }
            _ => {}
        }
    }

    fn slider_hit_value(h: &HitRegion, x: f32, slider: u8) -> f32 {
        let frac = ((x - h.x) / h.w.max(1.0)).clamp(0.0, 1.0);
        match slider {
            0 | 1 => frac,
            2 => 40.0 + frac * 80.0,
            _ => 10.0 + frac * 30.0,
        }
    }

    // ------------------------------------------------------------------
    // Per-frame update
    // ------------------------------------------------------------------
    pub fn update(&mut self, plat: &mut dyn Platform, input: &Input) {
        let now = plat.now_ms();
        let dt = now.saturating_sub(self.last_update_ms) as f32;
        self.last_update_ms = now;
        self.now_ms = now;

        // cooldown timer (setTimeout(() => inputCooldown = false, 300))
        if self.input_cooldown && now >= self.cooldown_until_ms {
            self.input_cooldown = false;
        }
        // curtain opacity transitions (0.5s)
        if self.curtain1_clicked && self.curtain1_alpha > 0.0 {
            self.curtain1_alpha = (self.curtain1_alpha - dt / 500.0).max(0.0);
        }
        if self.curtain2_clicked && self.curtain2_alpha > 0.0 {
            self.curtain2_alpha = (self.curtain2_alpha - dt / 500.0).max(0.0);
        }

        // autoplay timer
        if self.autoplay && self.autoplay_deadline_ms != 0 && now >= self.autoplay_deadline_ms {
            self.autoplay_deadline_ms = 0;
            self.progress(plat, now);
        }

        // touch drag handling (before new taps)
        if input.touch_active && !input.touch_down {
            match self.drag {
                Drag::History => {
                    self.log_scroll = (self.log_scroll + (self.drag_last_y - input.touch_y)).max(0.0);
                    self.drag_last_y = input.touch_y;
                }
                Drag::Miasma => {
                    self.miasma_scroll =
                        (self.miasma_scroll + (self.drag_last_y - input.touch_y)).max(0.0);
                    self.drag_last_y = input.touch_y;
                }
                Drag::Slider(k) => {
                    if let Some(h) = self.hits.iter().find(|h| matches!(h.kind, Hit::Slider(v) if v == k)).copied() {
                        let v = Engine::slider_hit_value(&h, input.touch_x, k);
                        self.set_slider_value(plat, k, v);
                    }
                }
                Drag::None => {}
            }
        } else if !input.touch_active {
            self.drag = Drag::None;
        }

        // Curtains: any A press or touch tap advances.
        if self.curtain_stage < 2 {
            if (input.pressed & BTN_A) != 0 || input.touch_down {
                self.curtain_click(plat);
            }
            return;
        }

        // Touch tap handling
        if input.touch_down {
            if let Some(h) = self.hit_at(input.touch_x, input.touch_y) {
                match h.kind {
                    Hit::Slider(k) => {
                        let v = Engine::slider_hit_value(&h, input.touch_x, k);
                        self.set_slider_value(plat, k, v);
                        self.drag = Drag::Slider(k);
                    }
                    Hit::HistoryArea => {
                        self.drag = Drag::History;
                        self.drag_last_y = input.touch_y;
                    }
                    Hit::MiasmaArea => {
                        self.drag = Drag::Miasma;
                        self.drag_last_y = input.touch_y;
                    }
                    other => self.activate(plat, other, now),
                }
            } else if !self.pause_input && !self.in_menu && self.curtain_stage == 2 {
                // clicking empty space (body) does nothing in the browser
            }
        }

        // quit window takes priority for gamepad
        if self.quit_open {
            if (input.pressed & BTN_LEFT) != 0 {
                self.quit_choice = 0;
            }
            if (input.pressed & BTN_RIGHT) != 0 {
                self.quit_choice = 1;
            }
            if (input.pressed & BTN_A) != 0 {
                if self.quit_choice == 0 {
                    self.quit_yes(plat);
                } else {
                    self.quit_no();
                }
            }
            if (input.pressed & (BTN_B | BTN_MINUS)) != 0 {
                self.quit_no();
            }
            if (input.pressed & BTN_X) != 0 {
                // Escape behaviour
                self.escape();
            }
            return;
        }

        // miasma log
        if self.miasma_open {
            if (input.pressed & BTN_A) != 0 {
                self.close_miasma(now);
            }
            self.handle_scroll_input(input, true, now);
            return;
        }

        // history log
        if self.log_open {
            if (input.pressed & (BTN_X | BTN_B)) != 0 {
                self.toggle_history();
            }
            self.handle_scroll_input(input, false, now);
            return;
        }

        // settings window
        if self.settings_open {
            if (input.pressed & BTN_UP) != 0 && self.settings_focus > 0 {
                self.settings_focus -= 1;
            }
            if (input.pressed & BTN_DOWN) != 0 && self.settings_focus < 4 {
                self.settings_focus += 1;
            }
            if self.settings_focus < 4 {
                if (input.pressed & BTN_LEFT) != 0 {
                    self.adjust_slider_step(plat, self.settings_focus as u8, -1);
                }
                if (input.pressed & BTN_RIGHT) != 0 {
                    self.adjust_slider_step(plat, self.settings_focus as u8, 1);
                }
            }
            if (input.pressed & BTN_A) != 0 && self.settings_focus == 4 {
                self.toggle_settings();
            }
            if (input.pressed & (BTN_B | BTN_Y)) != 0 {
                self.toggle_settings();
            }
            if (input.pressed & BTN_MINUS) != 0 {
                // quit button is blocked while settings is open in the original
            }
            return;
        }

        // --- normal gameplay input ---
        if self.pause_input {
            return;
        }
        if (input.pressed & BTN_X) != 0 {
            self.toggle_history();
            return;
        }
        if (input.pressed & BTN_Y) != 0 {
            self.toggle_autoplay(now);
        }
        if (input.pressed & BTN_MINUS) != 0 {
            self.quit_click();
            return;
        }
        // choices selection
        if !self.choices.is_empty() && !self.choice_window_hidden {
            if (input.pressed & BTN_UP) != 0 {
                self.choice_focus = match self.choice_focus {
                    None => Some(self.choices.len() - 1),
                    Some(0) => Some(self.choices.len() - 1),
                    Some(i) => Some(i - 1),
                };
            }
            if (input.pressed & BTN_DOWN) != 0 {
                self.choice_focus = match self.choice_focus {
                    None => Some(0),
                    Some(i) if i + 1 >= self.choices.len() => None,
                    Some(i) => Some(i + 1),
                };
            }
            if (input.pressed & BTN_ZL) != 0 {
                if let Some(i) = self.choice_focus {
                    if let Some(c) = self.choices.get(i).cloned() {
                        self.change_chapter(plat, &c.destination, now);
                        return;
                    }
                }
            }
        }
        if (input.pressed & BTN_A) != 0 {
            if let Some(i) = self.choice_focus {
                if let Some(c) = self.choices.get(i).cloned() {
                    self.change_chapter(plat, &c.destination, now);
                    return;
                }
            }
            self.progress_click(plat, now);
        }
        if (input.pressed & BTN_B) != 0 {
            // B = autoplay toggle (secondary convenience)
            self.toggle_autoplay(now);
        }
    }

    fn handle_scroll_input(&mut self, input: &Input, miasma: bool, now: u64) {
        let mut dir = 0.0f32;
        if (input.held & BTN_UP) != 0 {
            dir -= 1.0;
        }
        if (input.held & BTN_DOWN) != 0 {
            dir += 1.0;
        }
        if (input.held & BTN_L) != 0 {
            self.scroll_by(miasma, -300.0);
        }
        if (input.held & BTN_R) != 0 {
            self.scroll_by(miasma, 300.0);
        }
        if dir != 0.0 {
            let first = (input.pressed & (BTN_UP | BTN_DOWN)) != 0;
            if first || now >= self.scroll_repeat_at_ms {
                self.scroll_by(miasma, dir * 64.0);
                self.scroll_repeat_at_ms = now + 70;
            }
        }
    }

    fn scroll_by(&mut self, miasma: bool, delta: f32) {
        if miasma {
            self.miasma_scroll = (self.miasma_scroll + delta).max(0.0);
        } else {
            self.log_scroll = (self.log_scroll + delta).max(0.0);
        }
    }

    pub fn miasma_html(&self) -> String {
        if let Some((n, html)) = self.miasma_cache.last() {
            if *n == self.miasma_num {
                return html.clone();
            }
        }
        self.miasma_logs
            .get(self.miasma_num.saturating_sub(1) as usize)
            .cloned()
            .unwrap_or_default()
    }

    // ------------------------------------------------------------------
    // Render entry
    // ------------------------------------------------------------------
    pub fn render(&mut self, r: &mut dyn Renderer) {
        self.hits.clear();
        crate::render::render_scene(self, r);
    }
}

fn is_js_truthy(v: &str) -> bool {
    // GAMEVARS values are strings or numbers. Empty string is falsy; "0" as a
    // string is truthy in JS; numeric 0 would be falsy. SET stores strings, OPP
    // stores numbers - we cannot distinguish, so only empty string is falsy.
    !v.is_empty()
}

fn js_parse_float(s: &str) -> f64 {
    let t = s.trim_start();
    let mut end = 0;
    let b = t.as_bytes();
    let mut seen_dot = false;
    let mut seen_e = false;
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_digit() {
            end = i + 1;
        } else if c == b'.' && !seen_dot && !seen_e {
            seen_dot = true;
            end = i + 1;
        } else if (c == b'e' || c == b'E') && !seen_e {
            seen_e = true;
            end = i + 1;
            if i + 1 < b.len() && (b[i + 1] == b'+' || b[i + 1] == b'-') {
                i += 1;
                end = i + 1;
            }
        } else {
            break;
        }
        i += 1;
    }
    t[..end].parse::<f64>().unwrap_or(f64::NAN)
}

fn js_compare(a: &str, b: &str, op: &str) -> bool {
    let an = parse_full_number(a);
    let bn = parse_full_number(b);
    let (x, y) = match (an, bn) {
        (Some(x), Some(y)) => (x, y),
        _ => match op {
            "eq" => return a == b,
            _ => {
                // JS string comparison for relational operators
                return match op {
                    "gt" => a > b,
                    "lt" => a < b,
                    "gte" => a >= b,
                    "lte" => a <= b,
                    _ => false,
                };
            }
        },
    };
    match op {
        "gt" => x > y,
        "lt" => x < y,
        "eq" => x == y,
        "gte" => x >= y,
        "lte" => x <= y,
        _ => false,
    }
}

fn parse_full_number(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return Some(0.0); // Number("") === 0, == with "" vs 0 is true in JS
    }
    t.parse::<f64>().ok()
}

// no_std has no f32::round/f64::round; these implementations cover the small
// values used for sliders and volumes.
fn round_f32(x: f32) -> f32 {
    if x >= 0.0 {
        (x + 0.5) as i64 as f32
    } else {
        -((-x + 0.5) as i64 as f32)
    }
}

fn round_f64(x: f64) -> f64 {
    if x >= 0.0 {
        (x + 0.5) as i64 as f64
    } else {
        -((-x + 0.5) as i64 as f64)
    }
}

pub fn fmt_js_number(x: f64) -> String {
    if x.is_nan() {
        return "NaN".to_string();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".to_string() } else { "-Infinity".to_string() };
    }
    if x == 0.0 {
        return "0".to_string();
    }
    if x.abs() < 1e15 && x == (x as i64 as f64) {
        return format!("{}", x as i64);
    }
    let s = format!("{}", x);
    s
}

fn fmt_num(x: f64) -> String {
    fmt_js_number(x)
}

fn encode_vars(vars: &[(String, String)]) -> String {
    let mut out = String::new();
    for (k, v) in vars {
        if !out.is_empty() {
            out.push(';');
        }
        out.push_str(&escape_kv(k));
        out.push('=');
        out.push_str(&escape_kv(v));
    }
    out
}

fn escape_kv(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '=' => out.push_str("\\="),
            ';' => out.push_str("\\;"),
            _ => out.push(c),
        }
    }
    out
}

fn decode_vars(s: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for part in split_unescaped(s, ';') {
        let mut kv = split_unescaped_once(&part, '=');
        if let Some((k, v)) = kv.take() {
            out.push((unescape_kv(&k), unescape_kv(&v)));
        }
    }
    out
}

fn split_unescaped(s: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut escaped = false;
    for c in s.chars() {
        if escaped {
            cur.push('\\');
            cur.push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == sep {
            out.push(core::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    if escaped {
        cur.push('\\');
    }
    out.push(cur);
    out
}

fn split_unescaped_once(s: &str, sep: char) -> Option<(String, String)> {
    let mut cur = String::new();
    let mut escaped = false;
    for (i, c) in s.char_indices() {
        if escaped {
            cur.push('\\');
            cur.push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == sep {
            let mut rest: String = s[i + c.len_utf8()..].to_string();
            if escaped {
                rest.insert(0, '\\');
            }
            return Some((cur, rest));
        } else {
            cur.push(c);
        }
    }
    None
}

fn unescape_kv(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(n) = chars.next() {
                out.push(n);
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn _dummy_vec() -> Vec<u8> {
    vec![]
}

/// Split JS source at top level (outside quotes and brackets).
/// `commas = false`: split statements on `;` and newlines.
/// `commas = true`: split a call argument list on `,`.
fn split_js(s: &str, commas: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut esc = false;
    let mut depth = 0i32;
    for c in s.chars() {
        if let Some(q) = quote {
            cur.push(c);
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '\'' | '"' => {
                quote = Some(c);
                cur.push(c);
            }
            '(' | '[' | '{' => {
                depth += 1;
                cur.push(c);
            }
            ')' | ']' | '}' => {
                depth -= 1;
                cur.push(c);
            }
            _ if depth == 0 && (if commas { c == ',' } else { c == ';' || c == '\n' }) => {
                out.push(core::mem::take(&mut cur));
            }
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/// Split an expression on top-level `+` (string/number concatenation).
fn split_plus(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut esc = false;
    let mut depth = 0i32;
    for c in s.chars() {
        if let Some(q) = quote {
            cur.push(c);
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '\'' | '"' => {
                quote = Some(c);
                cur.push(c);
            }
            '(' | '[' => {
                depth += 1;
                cur.push(c);
            }
            ')' | ']' => {
                depth -= 1;
                cur.push(c);
            }
            '+' if depth == 0 => out.push(core::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/// Parse a single quoted JS string literal (whole expression must be one literal).
fn parse_js_string(s: &str) -> Option<String> {
    let mut chars = s.trim().chars();
    let quote = chars.next()?;
    if quote != '\'' && quote != '"' {
        return None;
    }
    let mut out = String::new();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next()? {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                '0' => out.push('\0'),
                other => out.push(other),
            }
        } else if c == quote {
            // trailing whitespace only is allowed
            if chars.as_str().trim().is_empty() {
                return Some(out);
            }
            return None;
        } else {
            out.push(c);
        }
    }
    None
}

fn is_js_number_literal(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let b = s.as_bytes();
    let mut i = 0;
    if b[i] == b'+' || b[i] == b'-' {
        i += 1;
    }
    let mut digits = false;
    while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
        if b[i].is_ascii_digit() {
            digits = true;
        }
        i += 1;
    }
    if digits && i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let mut exp_digits = false;
        while i < b.len() && b[i].is_ascii_digit() {
            exp_digits = true;
            i += 1;
        }
        if !exp_digits {
            return false;
        }
    }
    digits && i == b.len() && s.parse::<f64>().is_ok()
}

#[cfg(test)]
mod func_tests {
    use super::*;
    use alloc::collections::BTreeMap;

    struct TestPlat {
        files: BTreeMap<String, Vec<u8>>,
        saves: BTreeMap<String, String>,
        logs: Vec<String>,
    }

    impl Platform for TestPlat {
        fn log(&mut self, msg: &str) {
            self.logs.push(msg.to_string());
        }
        fn load_file(&mut self, path: &str) -> Option<Vec<u8>> {
            self.files.get(path).cloned()
        }
        fn now_ms(&mut self) -> u64 {
            0
        }
        fn audio_stop_all(&mut self) {}
        fn audio_music(&mut self, _path: &str, _looping: bool) {}
        fn audio_sfx(&mut self, _path: &str, _volume: f32) {}
        fn audio_set_music_volume(&mut self, _v: f32) {}
        fn audio_set_sfx_volume(&mut self, _v: f32) {}
        fn save_get(&mut self, key: &str) -> Option<String> {
            self.saves.get(key).cloned()
        }
        fn save_set(&mut self, key: &str, value: &str) {
            self.saves.insert(key.to_string(), value.to_string());
        }
    }

    fn make_engine(plat: &mut TestPlat) -> Engine {
        plat.files.insert("story.txt".to_string(), b"START\r\nline one".to_vec());
        plat.files.insert("assets.txt".to_string(), b"SPEAKER\tA\tabbi\n".to_vec());
        Engine::new(plat).unwrap()
    }

    #[test]
    fn func_runs_engine_calls_and_vars() {
        let mut plat = TestPlat {
            files: BTreeMap::new(),
            saves: BTreeMap::new(),
            logs: Vec::new(),
        };
        let mut e = make_engine(&mut plat);
        e.update_dialog(
            &mut plat,
            "FUNC:[GAMEVARS.foo='bar'; GAMEVARS['n'] = 2; displayStatus('hi ' + GAMEVARS.foo); localStorage.setItem('k', 'v'); mode('fullBG'); bsg()] - hello",
            0,
        );
        assert_eq!(e.var_get("foo"), Some("bar"));
        assert_eq!(e.var_get("n"), Some("2"));
        assert_eq!(e.status_html.as_deref(), Some("hi bar"));
        assert_eq!(plat.saves.get("k").map(|s| s.as_str()), Some("v"));
        assert_eq!(e.background, "body");
        assert!(plat.logs.iter().any(|l| l.contains("FUNC unsupported") && l.contains("bsg()")));
        assert_eq!(e.rows[4].text_html, "hello");
    }

    #[test]
    fn func_delay_runs_on_next_progress() {
        let mut plat = TestPlat {
            files: BTreeMap::new(),
            saves: BTreeMap::new(),
            logs: Vec::new(),
        };
        let mut e = make_engine(&mut plat);
        e.update_dialog(&mut plat, "FUNCDELAY:[displayStatus('later')] - first", 0);
        assert!(e.func_delay);
        assert_eq!(e.status_html, None);
        e.update_dialog(&mut plat, "second", 0);
        e.progress(&mut plat, 1);
        assert!(!e.func_delay);
        assert_eq!(e.status_html.as_deref(), Some("later"));
    }
}

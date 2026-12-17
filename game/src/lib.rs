//! Slime Feet - static recompilation Switch port, Rust game core.
//! Built as a no_std + alloc staticlib for aarch64-unknown-none and linked into
//! the C++ libnx/deko3d shell. Tests run on the host with std.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod assets;
pub mod engine;
pub mod html;
pub mod input;
pub mod render;
pub mod story;

use alloc::boxed::Box;
use alloc::string::String;
use core::ptr::null_mut;

use crate::engine::{Engine, Platform, Renderer};
use crate::input::{Input, PlatInput};

// ---------------------------------------------------------------------------
// FFI to the C++ platform shell (native/source/platform.cpp + gfx.cpp)
// ---------------------------------------------------------------------------
extern "C" {
    fn plat_log(ptr: *const u8, len: usize);
    fn plat_load_file(path: *const u8, path_len: usize, out_len: *mut usize) -> *mut u8;
    fn plat_free(ptr: *mut u8);
    fn plat_now_ms() -> u64;
    fn plat_audio_stop_all();
    fn plat_audio_music(path: *const u8, len: usize, looping: i32);
    fn plat_audio_sfx(path: *const u8, len: usize, volume: f32);
    fn plat_audio_set_music_volume(v: f32);
    fn plat_audio_set_sfx_volume(v: f32);
    fn plat_save_get(key: *const u8, len: usize, out_len: *mut usize) -> *mut u8;
    fn plat_save_set(key: *const u8, key_len: usize, val: *const u8, val_len: usize);
    fn plat_exit();

    fn r_rect(x: f32, y: f32, w: f32, h: f32, rgba: u32);
    fn r_image(
        path: *const u8,
        path_len: usize,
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
    fn r_image_size(path: *const u8, path_len: usize, out_w: *mut f32, out_h: *mut f32);
    fn r_text_width(text: *const u8, len: usize, px: f32, font: u32, spacing: f32) -> f32;
    fn r_text(
        text: *const u8,
        len: usize,
        x: f32,
        y: f32,
        px: f32,
        rgba: u32,
        font: u32,
        align: u32,
        spacing: f32,
    );
    fn r_push_clip(x: f32, y: f32, w: f32, h: f32);
    fn r_pop_clip();
}

struct CPlatform;

impl Platform for CPlatform {
    fn log(&mut self, msg: &str) {
        unsafe { plat_log(msg.as_ptr(), msg.len()) }
    }
    fn load_file(&mut self, path: &str) -> Option<alloc::vec::Vec<u8>> {
        unsafe {
            let mut len: usize = 0;
            let p = plat_load_file(path.as_ptr(), path.len(), &mut len);
            if p.is_null() {
                return None;
            }
            let v = core::slice::from_raw_parts(p, len).to_vec();
            plat_free(p);
            Some(v)
        }
    }
    fn now_ms(&mut self) -> u64 {
        unsafe { plat_now_ms() }
    }
    fn audio_stop_all(&mut self) {
        unsafe { plat_audio_stop_all() }
    }
    fn audio_music(&mut self, path: &str, looping: bool) {
        unsafe { plat_audio_music(path.as_ptr(), path.len(), if looping { 1 } else { 0 }) }
    }
    fn audio_sfx(&mut self, path: &str, volume: f32) {
        unsafe { plat_audio_sfx(path.as_ptr(), path.len(), volume) }
    }
    fn audio_set_music_volume(&mut self, v: f32) {
        unsafe { plat_audio_set_music_volume(v) }
    }
    fn audio_set_sfx_volume(&mut self, v: f32) {
        unsafe { plat_audio_set_sfx_volume(v) }
    }
    fn save_get(&mut self, key: &str) -> Option<String> {
        unsafe {
            let mut len: usize = 0;
            let p = plat_save_get(key.as_ptr(), key.len(), &mut len);
            if p.is_null() {
                return None;
            }
            let v = core::slice::from_raw_parts(p, len).to_vec();
            plat_free(p);
            Some(String::from_utf8_lossy(&v).into_owned())
        }
    }
    fn save_set(&mut self, key: &str, value: &str) {
        unsafe { plat_save_set(key.as_ptr(), key.len(), value.as_ptr(), value.len()) }
    }
    fn exit(&mut self) {
        unsafe { plat_exit() }
    }
}

struct CRenderer;

impl Renderer for CRenderer {
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, rgba: u32) {
        unsafe { r_rect(x, y, w, h, rgba) }
    }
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
    ) {
        unsafe {
            r_image(path.as_ptr(), path.len(), x, y, w, h, u0, v0, u1, v1, rgba);
        }
    }
    fn image_size(&mut self, path: &str) -> (f32, f32) {
        unsafe {
            let mut w = 0.0f32;
            let mut h = 0.0f32;
            r_image_size(path.as_ptr(), path.len(), &mut w, &mut h);
            (w, h)
        }
    }
    fn text_width(&mut self, text: &str, px: f32, font: u32, letter_spacing: f32) -> f32 {
        unsafe { r_text_width(text.as_ptr(), text.len(), px, font, letter_spacing) }
    }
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
    ) {
        unsafe {
            r_text(
                text.as_ptr(),
                text.len(),
                x,
                y,
                px,
                rgba,
                font,
                align,
                letter_spacing,
            );
        }
    }
    fn push_clip(&mut self, x: f32, y: f32, w: f32, h: f32) {
        unsafe { r_push_clip(x, y, w, h) }
    }
    fn pop_clip(&mut self) {
        unsafe { r_pop_clip() }
    }
}

static mut ENGINE: *mut Engine = null_mut();

fn engine_mut() -> Option<&'static mut Engine> {
    unsafe {
        if ENGINE.is_null() {
            None
        } else {
            Some(&mut *ENGINE)
        }
    }
}

#[no_mangle]
pub extern "C" fn game_init() -> i32 {
    let mut plat = CPlatform;
    match Engine::new(&mut plat) {
        Ok(e) => {
            unsafe {
                if !ENGINE.is_null() {
                    drop(Box::from_raw(ENGINE));
                }
                ENGINE = Box::into_raw(Box::new(e));
            }
            0
        }
        Err(msg) => {
            let s = alloc::format!("game_init failed: {}", msg);
            plat.log(&s);
            1
        }
    }
}

#[no_mangle]
pub extern "C" fn game_update(raw: *const PlatInput) {
    let input = if raw.is_null() {
        Input::default()
    } else {
        Input::from_raw(unsafe { &*raw })
    };
    let mut plat = CPlatform;
    if let Some(e) = engine_mut() {
        e.update(&mut plat, &input);
    }
}

#[no_mangle]
pub extern "C" fn game_render() {
    let mut rend = CRenderer;
    if let Some(e) = engine_mut() {
        e.render(&mut rend);
    }
}

#[no_mangle]
pub extern "C" fn game_exit_requested() -> i32 {
    match engine_mut() {
        Some(e) => {
            if e.exit_requested {
                1
            } else {
                0
            }
        }
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn game_debug_curtain_stage() -> i32 {
    match engine_mut() {
        Some(e) => e.curtain_stage as i32,
        None => -1,
    }
}

// ---------------------------------------------------------------------------
// no_std runtime support (allocator backed by newlib malloc, panic handler)
// ---------------------------------------------------------------------------
#[cfg(not(test))]
mod rt {
    use core::alloc::{GlobalAlloc, Layout};
    use core::panic::PanicInfo;

    extern "C" {
        fn malloc(size: usize) -> *mut u8;
        fn free(p: *mut u8);
        fn realloc(p: *mut u8, size: usize) -> *mut u8;
        fn abort() -> !;
    }

    struct CAlloc;

    unsafe impl GlobalAlloc for CAlloc {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let align = layout.align();
            if align <= 16 {
                malloc(layout.size().max(1))
            } else {
                // aligned allocation via posix_memalign-like manual block
                let size = layout.size().max(1);
                let total = size + align + core::mem::size_of::<usize>();
                let raw = malloc(total);
                if raw.is_null() {
                    return raw;
                }
                let addr = raw as usize + core::mem::size_of::<usize>();
                let aligned = (addr + align - 1) & !(align - 1);
                let out = aligned as *mut u8;
                (out.sub(core::mem::size_of::<usize>()) as *mut usize).write(raw as usize);
                out
            }
        }
        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            if layout.align() <= 16 {
                free(ptr);
            } else {
                let raw = (ptr.sub(core::mem::size_of::<usize>()) as *const usize).read() as *mut u8;
                free(raw);
            }
        }
        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            if layout.align() <= 16 {
                realloc(ptr, new_size.max(1))
            } else {
                let new_layout = match Layout::from_size_align(new_size.max(1), layout.align()) {
                    Ok(l) => l,
                    Err(_) => return core::ptr::null_mut(),
                };
                let new_ptr = self.alloc(new_layout);
                if !new_ptr.is_null() {
                    core::ptr::copy_nonoverlapping(ptr, new_ptr, core::cmp::min(layout.size(), new_size));
                    self.dealloc(ptr, layout);
                }
                new_ptr
            }
        }
    }

    #[global_allocator]
    static ALLOC: CAlloc = CAlloc;

    #[panic_handler]
    fn panic(info: &PanicInfo) -> ! {
        let mut buf = [0u8; 160];
        let msg = b"RUST PANIC\n";
        unsafe {
            crate::plat_log(msg.as_ptr(), msg.len());
        }
        let _ = info;
        let _ = &mut buf;
        unsafe { abort() }
    }
}

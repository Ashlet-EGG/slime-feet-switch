//! Input constants shared with the C++ platform shell.

pub const BTN_A: u64 = 1 << 0;
pub const BTN_B: u64 = 1 << 1;
pub const BTN_X: u64 = 1 << 2;
pub const BTN_Y: u64 = 1 << 3;
pub const BTN_L: u64 = 1 << 4;
pub const BTN_R: u64 = 1 << 5;
pub const BTN_ZL: u64 = 1 << 6;
pub const BTN_ZR: u64 = 1 << 7;
pub const BTN_UP: u64 = 1 << 8;
pub const BTN_DOWN: u64 = 1 << 9;
pub const BTN_LEFT: u64 = 1 << 10;
pub const BTN_RIGHT: u64 = 1 << 11;
pub const BTN_MINUS: u64 = 1 << 12;
pub const BTN_PLUS: u64 = 1 << 13;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct PlatInput {
    pub pressed: u64,
    pub held: u64,
    pub touch_active: u8,
    pub touch_down: u8,
    pub _pad: [u8; 2],
    pub touch_x: f32,
    pub touch_y: f32,
}

impl Default for PlatInput {
    fn default() -> Self {
        PlatInput {
            pressed: 0,
            held: 0,
            touch_active: 0,
            touch_down: 0,
            _pad: [0; 2],
            touch_x: 0.0,
            touch_y: 0.0,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Input {
    pub pressed: u64,
    pub held: u64,
    pub touch_active: bool,
    pub touch_down: bool,
    pub touch_x: f32,
    pub touch_y: f32,
}

impl Input {
    pub fn from_raw(raw: &PlatInput) -> Input {
        Input {
            pressed: raw.pressed,
            held: raw.held,
            touch_active: raw.touch_active != 0,
            touch_down: raw.touch_down != 0,
            touch_x: raw.touch_x,
            touch_y: raw.touch_y,
        }
    }
}

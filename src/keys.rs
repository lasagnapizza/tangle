//! egui keys and modifiers to the Windows virtual-key codes and event flags CEF expects.

use egui::{Key, Modifiers};

pub const SHIFT: u32 = 1 << 1;
pub const CONTROL: u32 = 1 << 2;
pub const ALT: u32 = 1 << 3;
pub const LEFT_BUTTON: u32 = 1 << 4;
pub const MIDDLE_BUTTON: u32 = 1 << 5;
pub const RIGHT_BUTTON: u32 = 1 << 6;
pub const COMMAND: u32 = 1 << 7;

pub fn flags(m: &Modifiers) -> u32 {
    let mut f = 0;
    if m.shift {
        f |= SHIFT;
    }
    if m.ctrl {
        f |= CONTROL;
    }
    if m.alt {
        f |= ALT;
    }
    if m.mac_cmd {
        f |= COMMAND;
    }
    f
}

pub fn vk(key: Key) -> Option<i32> {
    use Key::*;
    let code = match key {
        ArrowDown => 0x28,
        ArrowLeft => 0x25,
        ArrowRight => 0x27,
        ArrowUp => 0x26,
        Escape => 0x1B,
        Tab => 0x09,
        Backspace => 0x08,
        Enter => 0x0D,
        Space => 0x20,
        Insert => 0x2D,
        Delete => 0x2E,
        Home => 0x24,
        End => 0x23,
        PageUp => 0x21,
        PageDown => 0x22,
        Comma => 0xBC,
        Period => 0xBE,
        Minus => 0xBD,
        Plus | Equals => 0xBB,
        Semicolon => 0xBA,
        Slash => 0xBF,
        Backslash => 0xDC,
        Backtick => 0xC0,
        OpenBracket => 0xDB,
        CloseBracket => 0xDD,
        Quote => 0xDE,
        Num0 => 0x30,
        Num1 => 0x31,
        Num2 => 0x32,
        Num3 => 0x33,
        Num4 => 0x34,
        Num5 => 0x35,
        Num6 => 0x36,
        Num7 => 0x37,
        Num8 => 0x38,
        Num9 => 0x39,
        A => 0x41,
        B => 0x42,
        C => 0x43,
        D => 0x44,
        E => 0x45,
        F => 0x46,
        G => 0x47,
        H => 0x48,
        I => 0x49,
        J => 0x4A,
        K => 0x4B,
        L => 0x4C,
        M => 0x4D,
        N => 0x4E,
        O => 0x4F,
        P => 0x50,
        Q => 0x51,
        R => 0x52,
        S => 0x53,
        T => 0x54,
        U => 0x55,
        V => 0x56,
        W => 0x57,
        X => 0x58,
        Y => 0x59,
        Z => 0x5A,
        F1 => 0x70,
        F2 => 0x71,
        F3 => 0x72,
        F4 => 0x73,
        F5 => 0x74,
        F6 => 0x75,
        F7 => 0x76,
        F8 => 0x77,
        F9 => 0x78,
        F10 => 0x79,
        F11 => 0x7A,
        F12 => 0x7B,
        _ => return None,
    };
    Some(code)
}

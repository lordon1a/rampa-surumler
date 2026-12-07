//! Gimzzy bin\bindings.ini dosyasını larp'ın PadControl → VK listesi biçiminde okur.

use std::fs;
use std::path::{Path, PathBuf};

use larp_core::pad::{
    PadControl, VK_BACK, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_TAB, VK_UP,
};

/// `LARP_MNK_BINDINGS`, `exe_dir\bindings.ini` veya `controls.ini` (resmi larp / çatallar) yolunu bulur.
pub fn find_bindings_file() -> Option<PathBuf> {
    if let Some(env_path) = std::env::var_os("LARP_MNK_BINDINGS") {
        let p = PathBuf::from(env_path);
        if p.is_file() {
            return Some(p);
        }
    }
    let exe = std::env::current_exe().ok()?;
    let bin = exe.parent()?;
    for candidate in [
        bin.join("bindings.ini"),
        bin.join("controls.ini"),
        bin.parent().map_or_else(|| bin.join("controls.ini"), |p| p.join("controls.ini")),
        bin.parent().map_or_else(|| bin.join("bindings.ini"), |p| p.join("bindings.ini")),
    ] {
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Dosyadan `PadControl → Vec<u8>` listesi okur. Dosya yoksa veya hiç bağ yoksa `None`.
pub fn load_file(path: &Path) -> Option<Vec<(PadControl, Vec<u8>)>> {
    let text = fs::read_to_string(path).ok()?;
    let parsed = parse_bindings(&text);
    (!parsed.is_empty()).then_some(parsed)
}

pub fn parse_bindings(text: &str) -> Vec<(PadControl, Vec<u8>)> {
    let mut out: Vec<(PadControl, Vec<u8>)> = Vec::new();
    for raw in text.trim_start_matches('\u{feff}').lines() {
        let line = raw.split(['#', ';']).next().unwrap_or("").trim();
        let Some((lhs, rhs)) = line.split_once('=') else {
            continue;
        };
        let Some(control) = parse_control(lhs.trim()) else {
            continue;
        };
        let keys: Vec<u8> = rhs
            .split(',')
            .filter_map(|part| parse_vk(part.trim()))
            .collect();
        if keys.is_empty() {
            continue;
        }
        if let Some((_, existing)) = out.iter_mut().find(|(c, _)| *c == control) {
            for k in keys {
                if !existing.contains(&k) {
                    existing.push(k);
                }
            }
        } else {
            out.push((control, keys));
        }
    }
    out
}

fn parse_control(name: &str) -> Option<PadControl> {
    use PadControl as C;
    match name.to_ascii_lowercase().as_str() {
        "a" | "confirm" => Some(C::A),
        "b" | "reload" | "cancel" => Some(C::B),
        "x" | "jump" | "melee" => Some(C::X),
        "y" | "enter_vehicle" => Some(C::Y),
        "lb" | "leftshoulder" | "left_shoulder" | "weapon_wheel" => Some(C::LeftShoulder),
        "rb" | "rightshoulder" | "right_shoulder" | "cover" => Some(C::RightShoulder),
        "ls" | "leftstick" | "left_stick" | "crouch" => Some(C::LeftStick),
        "rs" | "rightstick" | "right_stick" | "look_behind" => Some(C::RightStick),
        "lt" | "lefttrigger" | "left_trigger" | "aim_key" => Some(C::LeftTrigger),
        "rt" | "righttrigger" | "right_trigger" | "shoot_key" => Some(C::RightTrigger),
        "menu" | "start" | "pause" => Some(C::Menu),
        "view" | "back" | "select" => Some(C::View),
        "dpadup" | "dpad_up" | "up" => Some(C::Up),
        "dpaddown" | "dpad_down" | "down" => Some(C::Down),
        "dpadleft" | "dpad_left" | "left" => Some(C::Left),
        "dpadright" | "dpad_right" | "right" | "interact" => Some(C::Right),
        "moveup" | "move_up" | "leftstickup" => Some(C::LeftStickUp),
        "movedown" | "move_down" | "leftstickdown" => Some(C::LeftStickDown),
        "moveleft" | "move_left" | "leftstickleft" => Some(C::LeftStickLeft),
        "moveright" | "move_right" | "leftstickright" => Some(C::LeftStickRight),
        "lookup" | "look_up" | "rightstickup" => Some(C::RightStickUp),
        "lookdown" | "look_down" | "rightstickdown" => Some(C::RightStickDown),
        "lookleft" | "look_left" | "rightstickleft" => Some(C::RightStickLeft),
        "lookright" | "look_right" | "rightstickright" => Some(C::RightStickRight),
        _ => None,
    }
}

pub fn parse_vk(token: &str) -> Option<u8> {
    if token.is_empty() {
        return None;
    }
    if let Some(hex) = token.strip_prefix("0x").or_else(|| token.strip_prefix("0X")) {
        return u8::from_str_radix(hex, 16).ok().filter(|&v| v != 0);
    }
    if token.len() == 1 {
        let b = token.as_bytes()[0].to_ascii_uppercase();
        if b.is_ascii_uppercase() || b.is_ascii_digit() {
            return Some(b);
        }
    }
    match token.to_ascii_lowercase().as_str() {
        "mouse1" | "lmb" | "leftmouse" => Some(0x01),
        "mouse2" | "rmb" | "rightmouse" => Some(0x02),
        "mouse3" | "mmb" | "middlemouse" => Some(0x04),
        "mouse4" | "m4" | "xbutton1" => Some(0x05),
        "mouse5" | "m5" | "xbutton2" => Some(0x06),
        "backspace" | "back" => Some(VK_BACK),
        "tab" => Some(VK_TAB),
        "enter" | "return" => Some(VK_RETURN),
        "shift" | "lshift" | "rshift" => Some(0x10),
        "ctrl" | "control" | "lctrl" | "rctrl" => Some(0x11),
        "alt" | "lalt" | "ralt" => Some(0x12),
        "caps" | "capslock" => Some(0x14),
        "esc" | "escape" => Some(VK_ESCAPE),
        "space" | "spacebar" => Some(0x20),
        "pgup" | "pageup" => Some(0x21),
        "pgdn" | "pagedown" => Some(0x22),
        "end" => Some(0x23),
        "home" => Some(0x24),
        "left" => Some(VK_LEFT),
        "up" => Some(VK_UP),
        "right" => Some(VK_RIGHT),
        "down" => Some(VK_DOWN),
        "ins" | "insert" => Some(0x2D),
        "del" | "delete" => Some(0x2E),
        "f1" => Some(0x70),
        "f2" => Some(0x71),
        "f3" => Some(0x72),
        "f4" => Some(0x73),
        "f5" => Some(0x74),
        "f6" => Some(0x75),
        "f7" => Some(0x76),
        "f8" => Some(0x77),
        "f9" => Some(0x78),
        "f10" => Some(0x79),
        "f11" => Some(0x7A),
        "f12" => Some(0x7B),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gimzzy_bindings_ini() {
        let sample = "\
# yorum
MoveUp = W
RT = Mouse1
LT = Mouse2
Sprint = Shift
X = Space
Y = F
B = R
LB = Tab, WheelUp, WheelDown
LS = Ctrl, C
RS = Mouse3
A = Enter
B = Backspace
";
        let got = parse_bindings(sample);
        let find = |c: PadControl| got.iter().find(|(k, _)| *k == c).map(|(_, v)| v.clone());
        assert_eq!(find(PadControl::A), Some(vec![VK_RETURN]));
        assert_eq!(find(PadControl::Y), Some(vec![b'F']));
        assert_eq!(find(PadControl::X), Some(vec![0x20]));
        assert_eq!(find(PadControl::B), Some(vec![b'R', VK_BACK]));
        assert_eq!(find(PadControl::LeftShoulder), Some(vec![VK_TAB]));
        assert_eq!(find(PadControl::RightTrigger), Some(vec![0x01]));
        assert_eq!(find(PadControl::LeftTrigger), Some(vec![0x02]));
        assert_eq!(find(PadControl::RightStick), Some(vec![0x04]));
        assert_eq!(find(PadControl::LeftStick), Some(vec![0x11, b'C']));
        assert_eq!(find(PadControl::RightStickUp), None);
    }
}

//! Keyboard and mouse input sent to Windows (Alt+Tab, mouse mode).

use super::pad_mouse::{MouseButton, MouseOut};

pub const VK_TAB: u16 = 0x09;
pub const VK_LMENU: u16 = 0xA4;

/// Arrow key for a d-pad direction.
pub fn arrow_vk(dir: &str) -> Option<u16> {
    match dir {
        "left" => Some(0x25),
        "up" => Some(0x26),
        "right" => Some(0x27),
        "down" => Some(0x28),
        _ => None,
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
        MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
        MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEINPUT,
        MOUSE_EVENT_FLAGS, VIRTUAL_KEY,
    };

    fn send(inputs: &[INPUT]) {
        unsafe {
            SendInput(inputs, std::mem::size_of::<INPUT>() as i32);
        }
    }

    fn key_input(vk: u16, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    fn mouse_input(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: i32) -> INPUT {
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 },
            },
        }
    }

    pub fn key(vk: u16, up: bool) {
        send(&[key_input(vk, up)]);
    }

    pub fn tap(vk: u16) {
        send(&[key_input(vk, false), key_input(vk, true)]);
    }

    pub fn mouse(out: MouseOut) {
        let input = match out {
            MouseOut::Move(dx, dy) => mouse_input(MOUSEEVENTF_MOVE, dx, dy, 0),
            MouseOut::Wheel(d) => mouse_input(MOUSEEVENTF_WHEEL, 0, 0, d),
            MouseOut::HWheel(d) => mouse_input(MOUSEEVENTF_HWHEEL, 0, 0, d),
            MouseOut::Button(b, down) => {
                let flags = match (b, down) {
                    (MouseButton::Left, true) => MOUSEEVENTF_LEFTDOWN,
                    (MouseButton::Left, false) => MOUSEEVENTF_LEFTUP,
                    (MouseButton::Right, true) => MOUSEEVENTF_RIGHTDOWN,
                    (MouseButton::Right, false) => MOUSEEVENTF_RIGHTUP,
                    (MouseButton::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
                    (MouseButton::Middle, false) => MOUSEEVENTF_MIDDLEUP,
                };
                mouse_input(flags, 0, 0, 0)
            }
            MouseOut::Key(vk) => return tap(vk),
        };
        send(&[input]);
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;
    pub fn key(_vk: u16, _up: bool) {}
    pub fn tap(_vk: u16) {}
    pub fn mouse(_out: MouseOut) {}
}

pub use platform::{key, mouse, tap};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpad_directions_are_arrow_keys() {
        assert_eq!(arrow_vk("left"), Some(0x25));
        assert_eq!(arrow_vk("down"), Some(0x28));
        assert_eq!(arrow_vk("start"), None);
    }
}

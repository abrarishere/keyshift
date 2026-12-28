use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_NEXT,
    VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Output {
    Char(u16),
    Key(u16, u32),
}

impl Output {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "Enter" => Self::Key(VK_RETURN, 0),
            "Backspace" => Self::Key(VK_BACK, 0),
            "Escape" => Self::Key(VK_ESCAPE, 0),
            "Tab" => Self::Key(VK_TAB, 0),
            "Space" => Self::Key(VK_SPACE, 0),
            "Delete" => Self::Key(VK_DELETE, KEYEVENTF_EXTENDEDKEY),
            "Left" => Self::Key(VK_LEFT, KEYEVENTF_EXTENDEDKEY),
            "Right" => Self::Key(VK_RIGHT, KEYEVENTF_EXTENDEDKEY),
            "Up" => Self::Key(VK_UP, KEYEVENTF_EXTENDEDKEY),
            "Down" => Self::Key(VK_DOWN, KEYEVENTF_EXTENDEDKEY),
            "Home" => Self::Key(VK_HOME, KEYEVENTF_EXTENDEDKEY),
            "End" => Self::Key(VK_END, KEYEVENTF_EXTENDEDKEY),
            "PageUp" => Self::Key(VK_PRIOR, KEYEVENTF_EXTENDEDKEY),
            "PageDown" => Self::Key(VK_NEXT, KEYEVENTF_EXTENDEDKEY),
            _ => Self::Char(value.encode_utf16().next()?),
        })
    }

    // Layout: bits 0-15 code, bits 16-23 flags, bit 24 "is a character". Zero means unmapped.
    pub fn pack(self) -> u32 {
        match self {
            Self::Char(unit) => 1 << 24 | unit as u32,
            Self::Key(vk, flags) => flags << 16 | vk as u32,
        }
    }

    pub fn unpack(packed: u32) -> Option<Self> {
        let code = packed as u16;
        match packed {
            0 => None,
            p if p >> 24 == 1 => Some(Self::Char(code)),
            p => Some(Self::Key(code, p >> 16)),
        }
    }
}

fn event(vk: u16, scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

pub fn emit(output: Output) {
    let (vk, scan, flags) = match output {
        Output::Char(unit) => (0, unit, KEYEVENTF_UNICODE),
        Output::Key(vk, flags) => (vk, 0, flags),
    };
    let inputs = [
        event(vk, scan, flags),
        event(vk, scan, flags | KEYEVENTF_KEYUP),
    ];
    unsafe {
        SendInput(2, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32);
    }
}

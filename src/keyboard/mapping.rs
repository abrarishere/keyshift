use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_OEM_1, VK_OEM_2, VK_OEM_COMMA,
    VK_OEM_PERIOD, VK_RWIN, VK_SHIFT,
};

use super::input::Output;
use crate::config::Layer;

pub type KeyMap = [Option<Output>; 256];

fn virtual_key(key: &str) -> Option<u16> {
    Some(match *key.as_bytes().first()? {
        b if b.is_ascii_alphabetic() => b.to_ascii_uppercase() as u16,
        b';' => VK_OEM_1,
        b',' => VK_OEM_COMMA,
        b'.' => VK_OEM_PERIOD,
        b'/' => VK_OEM_2,
        _ => return None,
    })
}

pub fn virtual_key_map(layer: &Layer) -> KeyMap {
    let mut result: KeyMap = [None; 256];
    for (key, value) in layer {
        if let Some(vk) = virtual_key(key) {
            result[vk as usize] = Output::parse(value);
        }
    }
    result
}

pub fn is_modifier_down() -> bool {
    [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
        .iter()
        .any(|&vk| unsafe { GetAsyncKeyState(vk as i32) } < 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn punctuation_keys_are_mapped() {
        let layer: Layer = [";", ",", ".", "/"].iter().map(|k| (k.to_string(), "1".into())).collect();
        assert_eq!(virtual_key_map(&layer).iter().flatten().count(), 4);
    }
}

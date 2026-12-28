use windows_sys::Win32::{
    Foundation::HWND,
    UI::Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
        VK_F1, VK_SPACE,
    },
};

pub const TOGGLE: i32 = 1;
pub const NEXT_LAYER: i32 = 2;

/// Parses text such as "Ctrl+Alt+N" into (modifiers, virtual key).
pub fn parse(shortcut: &str) -> Result<(u32, u32), String> {
    let error = || format!("\"{shortcut}\" is not a valid shortcut. Example: Ctrl+Alt+N");
    let (mut modifiers, mut key) = (0, None);

    for part in shortcut.split('+').map(|p| p.trim().to_ascii_uppercase()) {
        match part.as_str() {
            "CTRL" | "CONTROL" => modifiers |= MOD_CONTROL,
            "ALT" => modifiers |= MOD_ALT,
            "SHIFT" => modifiers |= MOD_SHIFT,
            "WIN" => modifiers |= MOD_WIN,
            name => {
                let vk = match name.as_bytes() {
                    [b] if b.is_ascii_alphanumeric() => *b as u32,
                    _ if name == "SPACE" => VK_SPACE as u32,
                    _ => match name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
                        Some(n @ 1..=24) => VK_F1 as u32 + n - 1,
                        _ => return Err(error()),
                    },
                };
                if key.replace(vk).is_some() {
                    return Err(error());
                }
            }
        }
    }

    match key {
        Some(vk) if modifiers != 0 => Ok((modifiers, vk)),
        _ => Err(error()),
    }
}

/// Registers one hotkey. An empty string disables that shortcut.
pub fn register(hwnd: HWND, id: i32, shortcut: &str) -> Result<(), String> {
    if shortcut.trim().is_empty() {
        return Ok(());
    }
    let (modifiers, vk) = parse(shortcut)?;
    if unsafe { RegisterHotKey(hwnd, id, modifiers | MOD_NOREPEAT, vk) } == 0 {
        return Err(format!("{shortcut} is already used by another program."));
    }
    Ok(())
}

pub fn unregister_all(hwnd: HWND) {
    for id in [TOGGLE, NEXT_LAYER] {
        unsafe { UnregisterHotKey(hwnd, id) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shortcuts() {
        assert_eq!(parse("Ctrl + Alt + N"), Ok((MOD_CONTROL | MOD_ALT, b'N' as u32)));
        assert_eq!(parse("win+shift+f12"), Ok((MOD_WIN | MOD_SHIFT, VK_F1 as u32 + 11)));
        for bad in ["N", "Ctrl+Alt", "Ctrl+A+B", "Ctrl+F25", "Hyper+N"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}

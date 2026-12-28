use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};

use windows_sys::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::{
        CallNextHookEx, SetWindowsHookExW, UnhookWindowsHookEx, KBDLLHOOKSTRUCT, LLKHF_INJECTED,
        WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
    },
};

use super::{input, input::Output, mapping, mapping::KeyMap};

static ACTIVE: AtomicBool = AtomicBool::new(false);
static MAPPED_DOWN: [AtomicU32; 8] = [const { AtomicU32::new(0) }; 8];
/// One packed Output per virtual key, so the hook never takes a lock.
static MAP: [AtomicU32; 256] = [const { AtomicU32::new(0) }; 256];
static HOOK: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());

pub fn set_active(active: bool) {
    ACTIVE.store(active, Ordering::Release);
}

pub fn is_active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

/// Swaps the active layer without reinstalling the hook.
pub fn set_map(map: KeyMap) {
    for (slot, output) in MAP.iter().zip(map) {
        slot.store(output.map_or(0, Output::pack), Ordering::Release);
    }
}

pub fn install() -> Result<(), String> {
    let hook = unsafe {
        SetWindowsHookExW(
            WH_KEYBOARD_LL,
            Some(callback),
            GetModuleHandleW(std::ptr::null()),
            0,
        )
    };
    if hook.is_null() {
        return Err("Could not install the keyboard hook.".into());
    }
    HOOK.store(hook, Ordering::Release);
    Ok(())
}

pub fn uninstall() {
    let hook = HOOK.swap(std::ptr::null_mut(), Ordering::AcqRel);
    if !hook.is_null() {
        unsafe { UnhookWindowsHookEx(hook) };
    }
}

unsafe extern "system" fn callback(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let info = &*(lparam as *const KBDLLHOOKSTRUCT);
        let vk = info.vkCode as usize;

        if info.flags & LLKHF_INJECTED == 0 && vk < 256 {
            let msg = wparam as u32;
            let (word, bit) = (&MAPPED_DOWN[vk / 32], 1u32 << (vk % 32));

            if msg == WM_KEYUP || msg == WM_SYSKEYUP {
                if word.fetch_and(!bit, Ordering::AcqRel) & bit != 0 {
                    return 1;
                }
            } else if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
                if !is_active() {
                    // The app now sees this key go down, so it must also see it come up.
                    word.fetch_and(!bit, Ordering::AcqRel);
                } else if let Some(output) = Output::unpack(MAP[vk].load(Ordering::Acquire)) {
                    if word.load(Ordering::Acquire) & bit != 0 || !mapping::is_modifier_down() {
                        word.fetch_or(bit, Ordering::AcqRel);
                        input::emit(output);
                        return 1;
                    }
                }
            }
        }
    }

    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

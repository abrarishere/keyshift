use std::{
    ptr::{null, null_mut},
    sync::atomic::{AtomicU32, Ordering},
};

use windows_sys::Win32::{
    Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Shell::*, WindowsAndMessaging::*},
};

use crate::{app, keyboard::shortcuts, wide};

const TRAY_ID: u32 = 7;
const WM_TRAY: u32 = WM_APP + 7;
const CMD_TOGGLE: usize = 1;
const CMD_STARTUP: usize = 2;
const CMD_EDIT: usize = 3;
const CMD_RELOAD: usize = 4;
const CMD_EXIT: usize = 5;
const CMD_LAYOUT: usize = 6;
const CMD_LAYER: usize = 100;

/// Sent by Explorer when it restarts and every tray icon has to be added again.
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static LAST: std::cell::RefCell<(bool, String)> = Default::default();
}

pub struct Menu {
    pub layers: Vec<String>,
    pub current: usize,
    pub active: bool,
    pub pinned: bool,
    pub startup: bool,
    pub toggle_shortcut: String,
    pub layer_shortcut: String,
    pub layout_shortcut: String,
}

pub fn create(instance: HINSTANCE) -> Result<HWND, String> {
    unsafe {
        let class = wide("KeyshiftTrayWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            Ordering::Relaxed,
        );
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("Keyshift").as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return Err("Could not create the tray window.".into());
        }
        Ok(hwnd)
    }
}

/// Loads an icon embedded by build.rs: blue art when on, grey when off.
/// LR_SHARED makes Windows cache it, so there is nothing to destroy.
unsafe fn load_icon(active: bool) -> HICON {
    let size = GetSystemMetrics(SM_CXSMICON);
    let id: usize = if active { 1 } else { 2 };
    let icon = LoadImageW(
        GetModuleHandleW(null()),
        id as *const u16,
        IMAGE_ICON,
        size,
        size,
        LR_SHARED,
    );
    if icon.is_null() {
        LoadIconW(null_mut(), IDI_APPLICATION)
    } else {
        icon
    }
}

unsafe fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut data: NOTIFYICONDATAW = std::mem::zeroed();
    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = TRAY_ID;
    data
}

pub fn update(hwnd: HWND, active: bool, layer: &str) {
    LAST.with(|last| *last.borrow_mut() = (active, layer.to_owned()));
    unsafe {
        let mut data = data(hwnd);
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = load_icon(active);
        let mode = if active { layer } else { "QWERTY" };
        let tip = wide(&format!("Keyshift: {mode}"));
        let length = tip.len().min(data.szTip.len() - 1);
        data.szTip[..length].copy_from_slice(&tip[..length]);

        // Modify the existing icon; add it only if there is none yet.
        if Shell_NotifyIconW(NIM_MODIFY, &data) == 0 {
            Shell_NotifyIconW(NIM_ADD, &data);
        }
    }
}

unsafe fn item(menu: HMENU, id: usize, label: &str, shortcut: &str, checked: bool) {
    let text = if shortcut.trim().is_empty() {
        label.to_owned()
    } else {
        format!("{label}\t{shortcut}")
    };
    let flags = MF_STRING | if checked { MF_CHECKED } else { 0 };
    AppendMenuW(menu, flags, id, wide(&text).as_ptr());
}

unsafe fn separator(menu: HMENU) {
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
}

unsafe fn show_menu(hwnd: HWND) {
    let Some(model) = app::menu_model() else {
        return;
    };
    let menu = CreatePopupMenu();
    let name = &model.layers[model.current];

    let toggle = if model.active {
        "Switch to QWERTY".to_owned()
    } else {
        format!("Turn on {name}")
    };
    item(menu, CMD_TOGGLE, &toggle, &model.toggle_shortcut, false);

    if model.layers.len() > 1 {
        let layers = CreatePopupMenu();
        for (i, layer) in model.layers.iter().enumerate() {
            AppendMenuW(layers, MF_STRING, CMD_LAYER + i, wide(layer).as_ptr());
        }
        let current = (CMD_LAYER + model.current) as u32;
        CheckMenuRadioItem(
            layers,
            CMD_LAYER as u32,
            (CMD_LAYER + model.layers.len() - 1) as u32,
            current,
            MF_BYCOMMAND,
        );
        let label = if model.layer_shortcut.trim().is_empty() {
            format!("Layer: {name}")
        } else {
            format!("Layer: {name}\t{}", model.layer_shortcut)
        };
        AppendMenuW(menu, MF_POPUP, layers as usize, wide(&label).as_ptr());
    }
    item(
        menu,
        CMD_LAYOUT,
        "Pin layout on screen",
        &model.layout_shortcut,
        model.pinned,
    );
    separator(menu);
    item(menu, CMD_STARTUP, "Start with Windows", "", model.startup);
    item(menu, CMD_EDIT, "Edit settings", "", false);
    item(menu, CMD_RELOAD, "Reload settings", "", false);
    separator(menu);
    item(menu, CMD_EXIT, "Exit Keyshift", "", false);

    let mut point: POINT = std::mem::zeroed();
    GetCursorPos(&mut point);
    SetForegroundWindow(hwnd);
    let command = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_NONOTIFY,
        point.x,
        point.y,
        0,
        hwnd,
        null(),
    ) as usize;
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(menu);

    match command {
        CMD_TOGGLE => app::toggle_mode(),
        CMD_LAYOUT => app::toggle_layout(),
        CMD_STARTUP => app::toggle_startup(),
        CMD_EDIT => app::edit_settings(),
        CMD_RELOAD => app::reload(),
        CMD_EXIT => PostQuitMessage(0),
        c if c >= CMD_LAYER => app::select_layer(c - CMD_LAYER),
        _ => {}
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            match lp as u32 {
                WM_LBUTTONUP => app::toggle_mode(),
                WM_RBUTTONUP => show_menu(hwnd),
                _ => {}
            }
            0
        }
        WM_HOTKEY => {
            match wp as i32 {
                shortcuts::TOGGLE => app::toggle_mode(),
                shortcuts::NEXT_LAYER => app::next_layer(),
                shortcuts::SHOW_LAYOUT => app::toggle_layout(),
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            PostQuitMessage(0);
            0
        }
        m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            let (active, layer) = LAST.with(|last| last.borrow().clone());
            update(hwnd, active, &layer);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

pub fn destroy(hwnd: HWND) {
    unsafe {
        Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
        DestroyWindow(hwnd);
    }
}

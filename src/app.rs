use std::{cell::RefCell, ptr::null_mut};

use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND},
    System::{
        LibraryLoader::GetModuleHandleW,
        Threading::{CreateMutexW, GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST},
    },
    UI::{
        HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
        Shell::ShellExecuteW,
        WindowsAndMessaging::{
            DispatchMessageW, GetMessageW, TranslateMessage, MSG, SW_SHOWNORMAL,
        },
    },
};

use crate::{
    alert,
    config::{self, Config},
    keyboard::{hook, mapping, shortcuts},
    overlay::window::{self, View},
    startup, tray, wide,
};

struct State {
    config: Config,
    layer: String,
    pinned: bool,
    hwnd: HWND,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Borrows the state briefly. Never open a dialog or menu inside the closure:
/// their message loops re-enter this module.
fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|state| state.borrow_mut().as_mut().map(f))
}

impl State {
    fn view(&self) -> View {
        View {
            layer_name: title_case(&self.layer),
            keys: self.config.layers[&self.layer].clone(),
            active: hook::is_active(),
            pinned: self.pinned,
            hint: self.hint(),
            style: self.config.overlay.clone(),
        }
    }

    fn hint(&self) -> String {
        [
            (&self.config.toggle_shortcut, "on/off"),
            (&self.config.next_layer_shortcut, "next layer"),
            (&self.config.show_layout_shortcut, "pin"),
        ]
        .iter()
        .filter(|(shortcut, action)| {
            !shortcut.trim().is_empty() && (*action != "next layer" || self.config.layers.len() > 1)
        })
        .map(|(shortcut, action)| format!("{shortcut}  {action}"))
        .collect::<Vec<_>>()
        .join("     ")
    }

    /// Pushes the current layer and mode to the hook, tray and overlay.
    fn refresh(&self, announce: bool) {
        hook::set_map(mapping::virtual_key_map(&self.config.layers[&self.layer]));
        tray::update(self.hwnd, hook::is_active(), &title_case(&self.layer));
        // A pinned layout stays up even when popups are turned off.
        if self.pinned || (announce && self.config.overlay.enabled) {
            window::show(self.view());
        } else {
            window::hide();
        }
    }
}

pub fn title_case(name: &str) -> String {
    let mut chars = name.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

pub fn toggle_mode() {
    with(|s| {
        hook::set_active(!hook::is_active());
        s.refresh(true);
    });
}

pub fn select_layer(index: usize) {
    with(|s| {
        if let Some(name) = s.config.layers.keys().nth(index) {
            s.layer = name.clone();
            hook::set_active(true);
            s.refresh(true);
        }
    });
}

pub fn next_layer() {
    let next = with(|s| {
        let names: Vec<_> = s.config.layers.keys().collect();
        let current = names.iter().position(|n| **n == s.layer).unwrap_or(0);
        // While off, the first press turns the current layer on.
        if hook::is_active() {
            (current + 1) % names.len()
        } else {
            current
        }
    });
    if let Some(index) = next {
        select_layer(index);
    }
}

pub fn toggle_layout() {
    with(|s| {
        s.pinned = !s.pinned;
        s.refresh(false);
    });
}

pub fn toggle_startup() {
    if let Err(e) = startup::set_enabled(!startup::is_enabled()) {
        alert(&e);
    }
}

pub fn menu_model() -> Option<tray::Menu> {
    with(|s| tray::Menu {
        layers: s.config.layers.keys().map(|n| title_case(n)).collect(),
        current: s
            .config
            .layers
            .keys()
            .position(|n| *n == s.layer)
            .unwrap_or(0),
        active: hook::is_active(),
        pinned: s.pinned,
        startup: startup::is_enabled(),
        toggle_shortcut: s.config.toggle_shortcut.clone(),
        layer_shortcut: s.config.next_layer_shortcut.clone(),
        layout_shortcut: s.config.show_layout_shortcut.clone(),
    })
}

/// Opens keyshift.json, creating it from the defaults first if needed.
pub fn edit_settings() {
    let result = config::config_path().and_then(|path| {
        if !path.exists() {
            std::fs::write(&path, config::DEFAULT_CONFIG)
                .map_err(|e| format!("Cannot create {}: {e}", path.display()))?;
        }
        let file = wide(&format!("\"{}\"", path.display()));
        unsafe {
            ShellExecuteW(
                null_mut(),
                wide("open").as_ptr(),
                wide("notepad.exe").as_ptr(),
                file.as_ptr(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            );
        }
        Ok(())
    });
    if let Err(e) = result {
        alert(&e);
    }
}

fn register_shortcuts(hwnd: HWND, config: &Config) -> Vec<String> {
    [
        (shortcuts::TOGGLE, &config.toggle_shortcut),
        (shortcuts::NEXT_LAYER, &config.next_layer_shortcut),
        (shortcuts::SHOW_LAYOUT, &config.show_layout_shortcut),
    ]
    .into_iter()
    .filter_map(|(id, text)| shortcuts::register(hwnd, id, text).err())
    .collect()
}

/// Re-reads keyshift.json. A broken file leaves the running settings untouched.
pub fn reload() {
    let config = match Config::load() {
        Ok(config) => config,
        Err(e) => return alert(&e),
    };
    let problems = with(|s| {
        shortcuts::unregister_all(s.hwnd);
        let problems = register_shortcuts(s.hwnd, &config);
        if !config.layers.contains_key(&s.layer) {
            s.layer = config.active_layer.clone();
        }
        s.config = config;
        s.refresh(true);
        problems
    });
    if let Some(problems) = problems.filter(|p| !p.is_empty()) {
        alert(&problems.join("\n"));
    }
}

pub fn run() -> Result<(), String> {
    unsafe {
        CreateMutexW(
            std::ptr::null(),
            0,
            wide(r"Local\KeyshiftSingleInstance").as_ptr(),
        );
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Err(
                "Keyshift is already running. Look for its icon in the system tray.".into(),
            );
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let config = Config::load()?;
    let instance = unsafe { GetModuleHandleW(std::ptr::null()) };

    window::create(instance)?;
    let hwnd = tray::create(instance)?;
    hook::install()?;
    // Every keystroke waits on the hook, so keep it responsive when the PC is busy.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };

    let problems = register_shortcuts(hwnd, &config);

    STATE.with(|state| {
        *state.borrow_mut() = Some(State {
            layer: config.active_layer.clone(),
            pinned: false,
            hwnd,
            config,
        });
    });
    with(|s| s.refresh(false));

    // The tray menu still works, so a taken shortcut is a warning, not fatal.
    if !problems.is_empty() {
        alert(&problems.join("\n"));
    }

    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    shortcuts::unregister_all(hwnd);
    hook::uninstall();
    tray::destroy(hwnd);
    window::destroy();
    Ok(())
}

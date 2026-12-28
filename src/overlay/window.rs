//! The on-screen keyboard: a click-through popup that never takes focus.

use std::{
    cell::RefCell,
    ptr::{null, null_mut},
};

use windows_sys::Win32::{
    Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::*,
    System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD},
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::*,
    },
};

use crate::{
    config::{parse_color, Layer, OverlayConfig, COLOR_NAMES},
    wide,
};

const FADE_STEPS: u8 = 6;

/// Everything needed to draw one frame.
pub struct View {
    pub layer_name: String,
    pub keys: Layer,
    pub active: bool,
    pub pinned: bool,
    pub hint: String,
    pub style: OverlayConfig,
}

// Sizes are in 96-DPI units and scaled when drawn.
const KEY: i32 = 50;
const GAP: i32 = 6;
const PAD: i32 = 18;
const ROW_OFFSET: [i32; 3] = [0, 14, 30];
const ROWS: [&str; 3] = ["QWERTYUIOP", "ASDFGHJKL;", "ZXCVBNM,./"];
const BOARD: (i32, i32) = (PAD * 2 + ROW_OFFSET[2] + 10 * KEY + 9 * GAP, 262);
/// Shown when switching back to QWERTY: there is no layout worth displaying.
const PILL: (i32, i32) = (220, 52);

const TIMER_FADE_IN: usize = 1;
const TIMER_HOLD: usize = 2;
const TIMER_FADE_OUT: usize = 3;

struct Overlay {
    hwnd: HWND,
    view: Option<View>,
    step: u8,
    scale: f32,
}

thread_local! {
    static OVERLAY: RefCell<Overlay> =
        const { RefCell::new(Overlay { hwnd: null_mut(), view: None, step: 0, scale: 1.0 }) };
}

#[derive(Clone, Copy)]
struct Theme {
    background: u32,
    key: u32,
    number: u32,
    idle: u32,
    text: u32,
    muted: u32,
    accent: u32,
}

const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

const DARK: Theme = Theme {
    background: rgb(22, 24, 30),
    key: rgb(52, 56, 68),
    number: rgb(38, 86, 160),
    idle: rgb(32, 35, 43),
    text: rgb(245, 247, 250),
    muted: rgb(140, 148, 164),
    accent: rgb(79, 156, 255),
};

const LIGHT: Theme = Theme {
    background: rgb(243, 244, 247),
    key: rgb(255, 255, 255),
    number: rgb(208, 228, 255),
    idle: rgb(232, 234, 239),
    text: rgb(24, 27, 34),
    muted: rgb(105, 113, 128),
    accent: rgb(24, 104, 219),
};

fn alpha(step: u8, opacity: u8) -> u8 {
    (step.min(FADE_STEPS) as u32 * opacity as u32 * 255 / (FADE_STEPS as u32 * 100)) as u8
}

/// The base theme with any colours from the settings applied on top.
fn theme(style: &OverlayConfig) -> Theme {
    let light = style.theme == "light" || (style.theme == "auto" && windows_uses_light_theme());
    let mut t = if light { LIGHT } else { DARK };
    let slots = [
        &mut t.background,
        &mut t.key,
        &mut t.number,
        &mut t.idle,
        &mut t.text,
        &mut t.muted,
        &mut t.accent,
    ];
    for (name, slot) in COLOR_NAMES.iter().zip(slots) {
        if let Some(color) = style.colors.get(*name).and_then(|v| parse_color(v)) {
            *slot = color;
        }
    }
    t
}

fn windows_uses_light_theme() -> bool {
    let mut value: u32 = 0;
    let mut size = 4u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(),
            wide("AppsUseLightTheme").as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    };
    status == 0 && value == 1
}

pub fn create(instance: HINSTANCE) -> Result<(), String> {
    unsafe {
        let class = wide("KeyshiftOverlay");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            class.as_ptr(),
            wide("Keyshift").as_ptr(),
            WS_POPUP,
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
            return Err("Could not create the overlay window.".into());
        }
        OVERLAY.with(|o| o.borrow_mut().hwnd = hwnd);
        Ok(())
    }
}

/// Off and not pinned: a small "QWERTY" pill is enough.
fn compact(view: &View) -> bool {
    !view.active && !view.pinned
}

/// Places the window on the monitor you are working on and starts the fade.
pub fn show(view: View) {
    let (hwnd, visible) = OVERLAY.with(|o| {
        let hwnd = o.borrow().hwnd;
        (hwnd, unsafe { IsWindowVisible(hwnd) } != 0)
    });
    if hwnd.is_null() {
        return;
    }

    unsafe {
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut info);
        let area = info.rcWork;

        let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        let scale = dpi_x.max(96) as f32 / 96.0 * view.style.scale;
        let s = |v: i32| (v as f32 * scale).round() as i32;

        let (w, h) = if compact(&view) { PILL } else { BOARD };
        let (w, h, margin) = (s(w), s(h), s(20));
        let x = if view.style.position.ends_with("left") {
            area.left + margin
        } else if view.style.position.ends_with("center") {
            area.left + (area.right - area.left - w) / 2
        } else {
            area.right - w - margin
        };
        let y = if view.style.position.starts_with("top") {
            area.top + margin
        } else {
            area.bottom - h - margin
        };

        for timer in [TIMER_FADE_IN, TIMER_HOLD, TIMER_FADE_OUT] {
            KillTimer(hwnd, timer);
        }

        // An overlay that is already on screen updates without blinking.
        let step = if visible { FADE_STEPS } else { 0 };
        let opacity = view.style.opacity;
        OVERLAY.with(|o| {
            let mut o = o.borrow_mut();
            o.scale = scale;
            o.step = step;
            o.view = Some(view);
        });

        // The system owns the region after SetWindowRgn.
        SetWindowRgn(
            hwnd,
            CreateRoundRectRgn(0, 0, w + 1, h + 1, s(18), s(18)),
            0,
        );
        SetLayeredWindowAttributes(hwnd, 0, alpha(step, opacity), LWA_ALPHA);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            w,
            h,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        InvalidateRect(hwnd, null(), 0);
        SetTimer(hwnd, TIMER_FADE_IN, 16, None);
    }
}

pub fn hide() {
    let hwnd = OVERLAY.with(|o| o.borrow().hwnd);
    if !hwnd.is_null() {
        unsafe {
            for timer in [TIMER_FADE_IN, TIMER_HOLD, TIMER_FADE_OUT] {
                KillTimer(hwnd, timer);
            }
            ShowWindow(hwnd, SW_HIDE);
        }
    }
}

struct Canvas {
    dc: HDC,
    scale: f32,
    /// (size, weight, handle): each font is created once per paint.
    fonts: RefCell<Vec<(i32, u32, HFONT)>>,
}

impl Drop for Canvas {
    fn drop(&mut self) {
        for &(_, _, font) in self.fonts.borrow().iter() {
            unsafe { DeleteObject(font) };
        }
    }
}

impl Canvas {
    fn s(&self, v: i32) -> i32 {
        (v as f32 * self.scale).round() as i32
    }

    fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: self.s(x),
            top: self.s(y),
            right: self.s(x + w),
            bottom: self.s(y + h),
        }
    }

    unsafe fn round(&self, r: RECT, radius: i32, color: u32) {
        let brush = CreateSolidBrush(color);
        let old_brush = SelectObject(self.dc, brush);
        let old_pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
        let d = self.s(radius * 2);
        RoundRect(self.dc, r.left, r.top, r.right + 1, r.bottom + 1, d, d);
        SelectObject(self.dc, old_pen);
        SelectObject(self.dc, old_brush);
        DeleteObject(brush);
    }

    unsafe fn font(&self, size: i32, weight: u32) -> HFONT {
        let mut fonts = self.fonts.borrow_mut();
        if let Some(&(_, _, font)) = fonts.iter().find(|f| f.0 == size && f.1 == weight) {
            return font;
        }
        let font = CreateFontW(
            -self.s(size),
            0,
            0,
            0,
            weight as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            wide("Segoe UI").as_ptr(),
        );
        fonts.push((size, weight, font));
        font
    }

    unsafe fn text(
        &self,
        mut r: RECT,
        value: &str,
        size: i32,
        weight: u32,
        color: u32,
        align: u32,
    ) {
        let old = SelectObject(self.dc, self.font(size, weight));
        SetTextColor(self.dc, color);
        let text = wide(value);
        DrawTextW(
            self.dc,
            text.as_ptr(),
            -1,
            &mut r,
            align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        SelectObject(self.dc, old);
    }
}

fn label(output: &str) -> &str {
    match output {
        "Backspace" => "Bksp",
        "Escape" => "Esc",
        "Delete" => "Del",
        "Left" => "\u{2190}",
        "Up" => "\u{2191}",
        "Right" => "\u{2192}",
        "Down" => "\u{2193}",
        "PageUp" => "PgUp",
        "PageDown" => "PgDn",
        other => other,
    }
}

unsafe fn draw(canvas: &Canvas, view: &View) {
    let t = theme(&view.style);
    let dot = if view.active { t.accent } else { t.muted };
    let (w, h) = if compact(view) { PILL } else { BOARD };

    let background = CreateSolidBrush(t.background);
    FillRect(canvas.dc, &canvas.rect(0, 0, w, h), background);
    DeleteObject(background);
    SetBkMode(canvas.dc, TRANSPARENT as i32);

    if compact(view) {
        canvas.round(canvas.rect(26, 21, 10, 10), 5, dot);
        canvas.text(
            canvas.rect(48, 0, w - 60, h),
            "QWERTY",
            18,
            FW_SEMIBOLD,
            t.text,
            DT_LEFT,
        );
        return;
    }

    canvas.text(
        canvas.rect(PAD, 12, 200, 30),
        "KEYSHIFT",
        13,
        FW_BOLD,
        t.muted,
        DT_LEFT,
    );
    let status = if view.active {
        view.layer_name.clone()
    } else {
        format!("{} (off)", view.layer_name)
    };
    canvas.text(
        canvas.rect(w - PAD - 250, 12, 250, 30),
        &status,
        18,
        FW_SEMIBOLD,
        dot,
        DT_RIGHT,
    );

    for (row, keys) in ROWS.iter().enumerate() {
        for (column, key) in keys.chars().enumerate() {
            let x = PAD + ROW_OFFSET[row] + column as i32 * (KEY + GAP);
            let y = 52 + row as i32 * (KEY + GAP);
            let r = canvas.rect(x, y, KEY, KEY);
            let name = key.to_string();

            match view.keys.get(&name) {
                Some(output) => {
                    let digit = output.len() == 1 && output.as_bytes()[0].is_ascii_digit();
                    canvas.round(r, 8, if digit { t.number } else { t.key });
                    canvas.text(
                        canvas.rect(x + 6, y + 2, 20, 16),
                        &name,
                        11,
                        FW_NORMAL,
                        t.muted,
                        DT_LEFT,
                    );
                    let output = label(output);
                    let size = if output.chars().count() > 1 { 13 } else { 23 };
                    canvas.text(
                        canvas.rect(x, y + 10, KEY, KEY - 10),
                        output,
                        size,
                        FW_SEMIBOLD,
                        t.text,
                        DT_CENTER,
                    );
                }
                None => {
                    canvas.round(r, 8, t.idle);
                    canvas.text(r, &name, 14, FW_NORMAL, t.muted, DT_CENTER);
                }
            }
        }
    }

    canvas.text(
        canvas.rect(PAD, 225, w - PAD * 2, 24),
        &view.hint,
        12,
        FW_NORMAL,
        t.muted,
        DT_CENTER,
    );
}

/// Draws off screen first so updates never flicker.
unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let screen = BeginPaint(hwnd, &mut ps);
    let mut client: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut client);

    let dc = CreateCompatibleDC(screen);
    let bitmap = CreateCompatibleBitmap(screen, client.right, client.bottom);
    let old = SelectObject(dc, bitmap);

    OVERLAY.with(|o| {
        let o = o.borrow();
        if let Some(view) = &o.view {
            draw(
                &Canvas {
                    dc,
                    scale: o.scale,
                    fonts: Default::default(),
                },
                view,
            );
        }
    });

    BitBlt(screen, 0, 0, client.right, client.bottom, dc, 0, 0, SRCCOPY);
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
    EndPaint(hwnd, &ps);
}

/// Moves the fade by `delta`; returns the new step and window alpha.
fn advance(delta: i8) -> (u8, u8) {
    OVERLAY.with(|o| {
        let mut o = o.borrow_mut();
        o.step = o.step.saturating_add_signed(delta).min(FADE_STEPS);
        let opacity = o.view.as_ref().map_or(100, |v| v.style.opacity);
        (o.step, alpha(o.step, opacity))
    })
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            match wp {
                TIMER_FADE_IN => {
                    let (step, alpha) = advance(1);
                    SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA);
                    if step >= FADE_STEPS {
                        KillTimer(hwnd, TIMER_FADE_IN);
                        // A pinned layout gets no hold timer, so it never fades.
                        let hold = OVERLAY.with(|o| {
                            let o = o.borrow();
                            o.view
                                .as_ref()
                                .filter(|v| !v.pinned)
                                .map(|v| v.style.duration_ms)
                        });
                        if let Some(duration) = hold {
                            SetTimer(hwnd, TIMER_HOLD, duration, None);
                        }
                    }
                }
                TIMER_HOLD => {
                    KillTimer(hwnd, TIMER_HOLD);
                    SetTimer(hwnd, TIMER_FADE_OUT, 16, None);
                }
                TIMER_FADE_OUT => {
                    let (step, alpha) = advance(-1);
                    SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA);
                    if step == 0 {
                        KillTimer(hwnd, TIMER_FADE_OUT);
                        ShowWindow(hwnd, SW_HIDE);
                    }
                }
                _ => {}
            }
            0
        }
        WM_PAINT => {
            paint(hwnd);
            0
        }
        WM_ERASEBKGND => 1,
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

pub fn destroy() {
    let hwnd = OVERLAY.with(|o| std::mem::replace(&mut o.borrow_mut().hwnd, null_mut()));
    if !hwnd.is_null() {
        unsafe { DestroyWindow(hwnd) };
    }
}

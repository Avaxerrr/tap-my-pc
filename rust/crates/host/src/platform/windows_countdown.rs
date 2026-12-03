//! Short-lived, non-activating native rendering of the WPF feedback card.
//! Fonts and GDI resources exist only while a notice/countdown is visible.
use windows::{
    Win32::{
        Foundation::{COLORREF, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::DRAWITEMSTRUCT,
            HiDpi::{GetDpiForSystem, GetDpiForWindow},
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, w},
};
#[derive(Clone)]
pub struct State {
    pub id: uuid::Uuid,
    pub action: String,
    pub seconds: i128,
    pub appearance: tapmypc_core::preferences::Appearance,
    pub notice: Option<Notice>,
}
#[derive(Clone)]
pub struct Notice {
    pub message: String,
    pub phase: String,
}
pub type Cancel = std::sync::Arc<dyn Fn(uuid::Uuid) -> bool + Send + Sync>;
struct Context {
    state: State,
    cancel: Cancel,
    fonts: Vec<HFONT>,
    resources: Vec<HANDLE>,
    dpi: i32,
    started: std::time::Instant,
}
pub struct Window {
    window: HWND,
    button: HWND,
    class: Vec<u16>,
    context: Box<Context>,
}
impl Context {
    fn scale(&self, value: i32) -> i32 {
        (value * self.dpi + 48) / 96
    }
    fn font(&mut self, size: f32, face: &str) -> Result<(), String> {
        let mut font = LOGFONTW {
            lfHeight: -(size * self.dpi as f32 / 96.).round() as i32,
            lfQuality: ANTIALIASED_QUALITY,
            ..Default::default()
        };
        for (slot, value) in font.lfFaceName.iter_mut().zip(face.encode_utf16()) {
            *slot = value;
        }
        let handle = unsafe { CreateFontIndirectW(&font) };
        if handle.is_invalid() {
            return Err("Feedback font unavailable".into());
        }
        self.fonts.push(handle);
        Ok(())
    }
    fn height(&self, dc: HDC) -> i32 {
        let message = self
            .state
            .notice
            .as_ref()
            .map_or("Power action starting soon", |n| n.message.as_str());
        let mut bounds = RECT {
            left: 0,
            top: 0,
            right: self.scale(280),
            bottom: 0,
        };
        unsafe {
            let old = SelectObject(dc, self.fonts[2]);
            let mut text: Vec<_> = message.encode_utf16().collect();
            DrawTextW(
                dc,
                &mut text,
                &mut bounds,
                DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX,
            );
            SelectObject(dc, old);
        }
        let content = self.scale(36).max(self.scale(20) + bounds.bottom);
        self.scale(40) + content + self.scale(if self.state.notice.is_some() { 16 } else { 88 })
    }
}
impl Window {
    pub fn new(state: &State, cancel: Cancel, visible: bool) -> Result<Self, String> {
        unsafe {
            let instance = GetModuleHandleW(None).map_err(|_| "Feedback module unavailable")?;
            let mut context = Box::new(Context {
                state: state.clone(),
                cancel,
                fonts: Vec::new(),
                resources: Vec::new(),
                dpi: GetDpiForSystem().max(96) as i32,
                started: std::time::Instant::now(),
            });
            for bytes in [
                include_bytes!("../../../../../assets/desktop/fonts/Inter_18pt-Regular.ttf")
                    .as_slice(),
                include_bytes!("../../../../../assets/desktop/fonts/Inter_18pt-SemiBold.ttf")
                    .as_slice(),
            ] {
                let mut count = 0;
                let handle = AddFontMemResourceEx(
                    bytes.as_ptr().cast(),
                    bytes.len() as u32,
                    None,
                    &raw mut count,
                );
                if handle.is_invalid() {
                    return Err("Feedback font resource unavailable".into());
                }
                context.resources.push(handle);
            }
            for (size, face) in [
                (10., "Inter 18pt SemiBold"),
                (13.5, "Inter 18pt SemiBold"),
                (12., "Inter 18pt"),
                (22., "Inter 18pt SemiBold"),
                (12., "Inter 18pt SemiBold"),
                (16., "Segoe MDL2 Assets"),
            ] {
                context.font(size, face)?;
            }
            let class: Vec<_> = format!("TapMyPCFeedback-{}", uuid::Uuid::new_v4())
                .encode_utf16()
                .chain(Some(0))
                .collect();
            let registration = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: instance.into(),
                lpszClassName: PCWSTR(class.as_ptr()),
                ..Default::default()
            };
            if RegisterClassW(&registration) == 0 {
                return Err("Feedback class unavailable".into());
            }
            let window = match CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED,
                PCWSTR(class.as_ptr()),
                if state.notice.is_some() {
                    w!("TapMyPC notification")
                } else {
                    w!("TapMyPC power countdown")
                },
                WS_POPUP,
                0,
                0,
                context.scale(360),
                context.scale(165),
                None,
                None,
                instance,
                Some((&mut *context as *mut Context).cast()),
            ) {
                Ok(window) => window,
                Err(_) => {
                    let _ = UnregisterClassW(PCWSTR(class.as_ptr()), instance);
                    return Err("Feedback window unavailable".into());
                }
            };
            let mut owned = Self {
                window,
                button: HWND::default(),
                class,
                context,
            };
            // Recreate fonts if this monitor uses a different DPI from the system default.
            let dpi = GetDpiForWindow(window).max(96) as i32;
            if dpi != owned.context.dpi {
                for font in owned.context.fonts.drain(..) {
                    let _ = DeleteObject(font);
                }
                owned.context.dpi = dpi;
                for (size, face) in [
                    (10., "Inter 18pt SemiBold"),
                    (13.5, "Inter 18pt SemiBold"),
                    (12., "Inter 18pt"),
                    (22., "Inter 18pt SemiBold"),
                    (12., "Inter 18pt SemiBold"),
                    (16., "Segoe MDL2 Assets"),
                ] {
                    owned.context.font(size, face)?;
                }
            }
            owned.button = CreateWindowExW(
                WS_EX_NOACTIVATE,
                w!("BUTTON"),
                w!("Cancel action"),
                WS_CHILD | WINDOW_STYLE(BS_OWNERDRAW as u32),
                0,
                0,
                0,
                0,
                window,
                HMENU(std::ptr::without_provenance_mut(1)),
                instance,
                None,
            )
            .map_err(|_| "Feedback cancel unavailable")?;
            owned.update(state)?;
            SetLayeredWindowAttributes(
                window,
                COLORREF(0),
                if visible { 0 } else { 255 },
                LWA_ALPHA,
            )
            .map_err(|_| "Feedback opacity unavailable")?;
            if visible {
                let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                if SetTimer(window, 2, 16, None) == 0 {
                    let _ = SetLayeredWindowAttributes(window, COLORREF(0), 255, LWA_ALPHA);
                }
            }
            Ok(owned)
        }
    }
    pub fn update(&mut self, state: &State) -> Result<(), String> {
        unsafe {
            self.context.state = state.clone();
            let c = &self.context;
            let dc = GetDC(self.window);
            let height = c.height(dc);
            let _ = ReleaseDC(self.window, dc);
            let mut work = RECT::default();
            let _ = SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some((&mut work as *mut RECT).cast()),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            );
            SetWindowPos(
                self.window,
                None,
                (work.right - c.scale(360) - c.scale(24)).max(work.left),
                (work.bottom - height - c.scale(24)).max(work.top),
                c.scale(360),
                height,
                SWP_NOACTIVATE | SWP_NOZORDER,
            )
            .map_err(|_| "Feedback position unavailable")?;
            let region =
                CreateRoundRectRgn(0, 0, c.scale(360) + 1, height + 1, c.scale(20), c.scale(20));
            if !region.is_invalid() && SetWindowRgn(self.window, region, true) == 0 {
                let _ = DeleteObject(region);
            }
            let button_y = height - c.scale(16 + 3 + 12 + 40) + c.scale(4);
            SetWindowPos(
                self.button,
                None,
                c.scale(238),
                button_y,
                c.scale(106),
                c.scale(33),
                SWP_NOACTIVATE | SWP_NOZORDER,
            )
            .map_err(|_| "Feedback button position unavailable")?;
            let _ = ShowWindow(
                self.button,
                if state.notice.is_some() {
                    SW_HIDE
                } else {
                    SW_SHOWNOACTIVATE
                },
            );
            let _ = InvalidateRect(self.window, None, true);
            Ok(())
        }
    }
}
fn rgb(value: u32) -> COLORREF {
    COLORREF((value >> 16) | (value & 0x00ff00) | ((value & 255) << 16))
}
// Exact DesktopTheme/AppearanceViewModel tokens; no GUI runtime in the host.
fn colors(state: &State) -> [COLORREF; 9] {
    use tapmypc_core::preferences::{Accent, Theme};
    let light = matches!(state.appearance.theme, Theme::Light);
    let (card, text, secondary, detail) = match state.appearance.theme {
        Theme::Dark => (0x16181D, 0xF5F5F7, 0x98989D, 0xB6BBC5),
        Theme::Light => (0xFFFFFF, 0x192438, 0x43536B, 0x384961),
        Theme::Midnight => (0x14213A, 0xEFF5FF, 0xB0C1DB, 0xC8D7EF),
        Theme::Forest => (0x16271F, 0xF0F8F3, 0xAEC6B7, 0xC7DACD),
        Theme::Plum => (0x291C32, 0xFBF2FF, 0xCDBAD7, 0xDFCEE8),
    };
    let (accent, soft, border, accent_text, foreground) = match (light, &state.appearance.accent) {
        (false, Accent::Blue) => (0x0875DF, 0x122338, 0x25466A, 0x8EC6FF, 0xFFFFFF),
        (false, Accent::Mint) => (0xB8E593, 0x1C2B20, 0x3E5940, 0xC8EDAC, 0x132110),
        (false, Accent::Purple) => (0xAC8CFF, 0x261F38, 0x4E3C6B, 0xC8B3FF, 0x1B102D),
        (false, Accent::Teal) => (0x42D3C4, 0x142C2B, 0x285752, 0x8BE4DA, 0x092523),
        (false, Accent::Amber) => (0xF0B454, 0x302719, 0x65502C, 0xF5CB86, 0x291B07),
        (true, Accent::Blue) => (0x1265B9, 0xE1EFFF, 0xA1BDE5, 0x155496, 0xFFFFFF),
        (true, Accent::Mint) => (0x387323, 0xE6F4DD, 0x9FBE8A, 0x305E21, 0xFFFFFF),
        (true, Accent::Purple) => (0x7143A8, 0xF1E8FC, 0xC6ACDF, 0x5C3587, 0xFFFFFF),
        (true, Accent::Teal) => (0x09736B, 0xDDF5EF, 0x93C6BB, 0x086057, 0xFFFFFF),
        (true, Accent::Amber) => (0x8A5314, 0xFFF0D7, 0xD7AD75, 0x77460E, 0xFFFFFF),
    };
    if state.notice.as_ref().is_some_and(|n| n.phase == "Failed") {
        [
            card,
            text,
            secondary,
            detail,
            if light { 0x972A28 } else { 0xFFB4AB },
            if light { 0xFBE9E7 } else { 0x342124 },
            if light { 0xCF9490 } else { 0x694047 },
            foreground,
            if light { 0x972A28 } else { 0xFFB4AB },
        ]
        .map(rgb)
    } else {
        [
            card,
            text,
            secondary,
            detail,
            accent,
            soft,
            border,
            foreground,
            accent_text,
        ]
        .map(rgb)
    }
}
unsafe fn label(
    dc: HDC,
    font: HFONT,
    color: COLORREF,
    text: &str,
    mut rect: RECT,
    flags: DRAW_TEXT_FORMAT,
) {
    unsafe {
        let old = SelectObject(dc, font);
        SetTextColor(dc, color);
        SetBkMode(dc, TRANSPARENT);
        let mut text: Vec<_> = text.encode_utf16().collect();
        DrawTextW(dc, &mut text, &mut rect, flags | DT_NOPREFIX);
        SelectObject(dc, old);
    }
}
unsafe fn round(dc: HDC, rect: RECT, color: COLORREF, border: COLORREF, radius: i32) {
    unsafe {
        let brush = CreateSolidBrush(color);
        let pen = CreatePen(PS_SOLID, 1, border);
        let oldb = SelectObject(dc, brush);
        let oldp = SelectObject(dc, pen);
        let _ = RoundRect(
            dc,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            radius,
            radius,
        );
        SelectObject(dc, oldb);
        SelectObject(dc, oldp);
        let _ = DeleteObject(brush);
        let _ = DeleteObject(pen);
    }
}
unsafe fn paint(window: HWND, dc: HDC, c: &Context) {
    unsafe {
        let [
            card,
            text,
            secondary,
            detail,
            accent,
            soft,
            border,
            _,
            accent_text,
        ] = colors(&c.state);
        let mut bounds = RECT::default();
        let _ = GetClientRect(window, &mut bounds);
        round(dc, bounds, card, border, c.scale(20));
        let rect = |x, y, w, h| RECT {
            left: c.scale(x),
            top: c.scale(y),
            right: c.scale(x + w),
            bottom: c.scale(y + h),
        };
        label(
            dc,
            c.fonts[0],
            secondary,
            "TAPMYPC",
            rect(16, 16, 120, 12),
            DT_SINGLELINE,
        );
        let phase = if let Some(notice) = &c.state.notice {
            match notice.phase.as_str() {
                "Running" => "Sending",
                "Succeeded" => "Done",
                other => other,
            }
        } else {
            "Starting soon"
        };
        label(
            dc,
            c.fonts[0],
            accent_text,
            phase,
            rect(160, 16, 184, 12),
            DT_SINGLELINE | DT_RIGHT,
        );
        round(dc, rect(16, 40, 36, 36), soft, soft, c.scale(16));
        let failed = c.state.notice.as_ref().is_some_and(|n| n.phase == "Failed");
        let icon = if failed {
            "\u{e783}"
        } else if c.state.notice.is_none() {
            "\u{e823}"
        } else {
            match c.state.action.as_str() {
                "Audio output" | "Audio" => "\u{e767}",
                "Monitor brightness" => "\u{e706}",
                "Monitor power" | "Displays" => "\u{e7f4}",
                "Shortcut" => "\u{e8a7}",
                "Bluetooth" => "\u{e702}",
                "Media" => "\u{e768}",
                _ => "\u{e73e}",
            }
        };
        label(
            dc,
            c.fonts[5],
            accent_text,
            icon,
            rect(16, 40, 36, 36),
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        label(
            dc,
            c.fonts[1],
            text,
            &c.state.action,
            rect(64, 40, 280, 18),
            DT_SINGLELINE,
        );
        let message = c
            .state
            .notice
            .as_ref()
            .map_or("Power action starting soon", |n| n.message.as_str());
        label(
            dc,
            c.fonts[2],
            detail,
            message,
            RECT {
                left: c.scale(64),
                top: c.scale(60),
                right: c.scale(344),
                bottom: bounds.bottom - c.scale(16),
            },
            DT_WORDBREAK,
        );
        if c.state.notice.is_none() {
            let y = bounds.bottom - c.scale(16 + 3 + 12 + 40);
            label(
                dc,
                c.fonts[0],
                secondary,
                "STARTS IN",
                RECT {
                    left: c.scale(16),
                    top: y,
                    right: c.scale(150),
                    bottom: y + c.scale(12),
                },
                DT_SINGLELINE,
            );
            label(
                dc,
                c.fonts[3],
                accent_text,
                &format!("{}s", c.state.seconds.max(0)),
                RECT {
                    left: c.scale(16),
                    top: y + c.scale(15),
                    right: c.scale(160),
                    bottom: y + c.scale(42),
                },
                DT_SINGLELINE,
            );
            let track = RECT {
                left: c.scale(16),
                top: bounds.bottom - c.scale(19),
                right: c.scale(344),
                bottom: bounds.bottom - c.scale(16),
            };
            let brush = CreateSolidBrush(soft);
            FillRect(dc, &track, brush);
            let _ = DeleteObject(brush);
            let bar = RECT {
                right: track.left
                    + (((track.right - track.left) as i128 * c.state.seconds.clamp(0, 10)) / 10)
                        as i32,
                ..track
            };
            let brush = CreateSolidBrush(accent);
            FillRect(dc, &bar, brush);
            let _ = DeleteObject(brush);
        }
    }
}
impl Drop for Context {
    fn drop(&mut self) {
        unsafe {
            for font in self.fonts.drain(..) {
                let _ = DeleteObject(font);
            }
            for resource in self.resources.drain(..) {
                let _ = RemoveFontMemResourceEx(resource);
            }
        }
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.window);
            if let Ok(instance) = GetModuleHandleW(None) {
                let _ = UnregisterClassW(PCWSTR(self.class.as_ptr()), instance);
            }
        }
    }
}
unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        if message == WM_NCCREATE {
            let create = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(window, GWLP_USERDATA, create.lpCreateParams as isize);
        }
        let context = GetWindowLongPtrW(window, GWLP_USERDATA) as *const Context;
        if !context.is_null() {
            let c = &*context;
            if message == WM_PAINT {
                let mut paint_struct = PAINTSTRUCT::default();
                let dc = BeginPaint(window, &mut paint_struct);
                paint(window, dc, c);
                let _ = EndPaint(window, &paint_struct);
                return LRESULT(0);
            }
            if message == WM_PRINTCLIENT {
                paint(window, HDC(wparam.0 as *mut _), c);
                return LRESULT(0);
            }
            if message == WM_ERASEBKGND {
                return LRESULT(1);
            }
            if message == WM_TIMER && wparam.0 == 2 {
                let elapsed = c.started.elapsed().as_millis().min(160) as f32 / 160.0;
                let alpha = ((1. - (1. - elapsed).powi(3)) * 255.) as u8;
                let _ = SetLayeredWindowAttributes(window, COLORREF(0), alpha, LWA_ALPHA);
                if elapsed >= 1. {
                    let _ = KillTimer(window, 2);
                }
                return LRESULT(0);
            }
            if message == WM_DRAWITEM && wparam.0 == 1 {
                let draw = &*(lparam.0 as *const DRAWITEMSTRUCT);
                let colors = colors(&c.state);
                let background = CreateSolidBrush(colors[0]);
                FillRect(draw.hDC, &draw.rcItem, background);
                let _ = DeleteObject(background);
                round(draw.hDC, draw.rcItem, colors[4], colors[4], c.scale(12));
                label(
                    draw.hDC,
                    c.fonts[4],
                    colors[7],
                    "Cancel action",
                    draw.rcItem,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                return LRESULT(1);
            }
            if message == WM_COMMAND && wparam.0 & 0xffff == 1 {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    (c.cancel)(c.state.id)
                }));
                return LRESULT(0);
            }
        }
        if message == WM_MOUSEACTIVATE {
            return LRESULT(MA_NOACTIVATE as isize);
        }
        if message == WM_CLOSE {
            let _ = ShowWindow(window, SW_HIDE);
            return LRESULT(0);
        }
        DefWindowProcW(window, message, wparam, lparam)
    }
}

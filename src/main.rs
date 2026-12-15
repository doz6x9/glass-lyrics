//! Glass Lyrics: synced lyrics for whatever is playing, in a glass bar on the desktop.
#![windows_subsystem = "windows"]

mod draw;
mod lrclib;
mod matching;
mod media;
mod settings;

use draw::{Painter, Scene};
use media::Lyrics;
use settings::Settings;
use std::cell::RefCell;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use windows::core::{s, w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CHANGED: u32 = WM_APP; // from the media thread
const TRAY: u32 = WM_APP + 1;
const SHOW_AGAIN: u32 = WM_APP + 2; // from a second launch

const TIMER: usize = 1;
const SLIDE: f32 = 0.2; // seconds
const LINGER: Duration = Duration::from_secs(15); // stay this long after pausing
const WELCOME: Duration = Duration::from_secs(12);

const SHOWN: usize = 1;
const EARLIER: usize = 2;
const LATER: usize = 3;
const IN_TIME: usize = 4;
const LARGER: usize = 5;
const SMALLER: usize = 6;
const STARTUP: usize = 7;
const PLACE: usize = 8;
const EXIT: usize = 9;

struct App {
    window: HWND,
    icon: HICON,
    tip: String,
    painter: Painter,
    settings: Settings,
    glass: bool,
    visible: bool,
    active: Option<usize>,
    slide_from: f32,
    slide_at: Option<Instant>,
    step: f32,
    paused_at: Option<Instant>,
    welcome_until: Option<Instant>,
    taskbar_created: u32,
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });

/// Runs `f` on the app, unless it is already busy further up the call stack.
fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|app| app.try_borrow_mut().ok().and_then(|mut app| app.as_mut().map(f)))
}

fn dpi(window: HWND) -> i32 {
    unsafe { GetDpiForWindow(window).max(96) as i32 }
}

impl App {
    fn welcome(&self) -> bool {
        self.welcome_until.is_some_and(|until| Instant::now() < until)
    }

    /// Brings the window in line with the music, and sets an alarm for the next change.
    /// Between alarms the app sleeps.
    fn refresh(&mut self) {
        let state = media::state();
        let time = state.now() - self.settings.offset(&state.key()) as f64 / 1000.0;
        let active = matching::active_line(&state.lines, time);
        let found = state.lyrics == Lyrics::Found;

        if state.playing {
            self.paused_at = None;
        } else if self.paused_at.is_none() {
            self.paused_at = Some(Instant::now());
        }
        let lingering = self.paused_at.map_or(true, |at| at.elapsed() < LINGER);
        // After the last line the bar leaves with the song's outro.
        let over = state.lines.last().is_some_and(|last| time > last.time + 12.0);
        let visible = self.settings.shown && if found { lingering && !over } else { self.welcome() };

        let mut wait = None;
        if visible && found && state.playing {
            let next = state.lines.get(active.map_or(0, |i| i + 1));
            let until = next.map_or(12.5, |line| line.time - time);
            wait = Some(Duration::from_secs_f64(until.clamp(0.01, 600.0)));
        } else if visible {
            wait = Some(LINGER.min(WELCOME) / 4);
        }
        drop(state);

        if active != self.active {
            let next_one = active.is_some() && self.active.map(|i| i + 1) == active;
            self.slide_from = if next_one && self.visible { self.step } else { 0.0 };
            self.slide_at = (self.slide_from > 0.0).then(Instant::now);
            self.active = active;
        }
        if self.slide_at.is_some() && visible {
            wait = Some(Duration::from_millis(15));
        }
        unsafe {
            if visible != self.visible {
                self.visible = visible;
                let _ = ShowWindow(self.window, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
                if !visible {
                    self.slide_at = None;
                    self.painter.rest();
                }
            }
            match wait {
                Some(wait) => {
                    SetTimer(self.window, TIMER, wait.as_millis() as u32 + 1, None);
                }
                None => {
                    let _ = KillTimer(self.window, TIMER);
                }
            }
            if visible {
                let _ = InvalidateRect(self.window, None, false);
            }
        }
    }

    fn paint(&mut self) {
        let progress = self.slide_at.map_or(1.0, |at| (at.elapsed().as_secs_f32() / SLIDE).min(1.0));
        if progress >= 1.0 {
            self.slide_at = None;
        }
        let greeting = self.greeting();
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(self.window, &mut paint);
            let mut area = RECT::default();
            let _ = GetClientRect(self.window, &mut area);
            if area.right > 0 && area.bottom > 0 {
                let state = media::state();
                let scene = Scene {
                    lines: &state.lines,
                    active: self.active,
                    slide: self.slide_from * (1.0 - progress).powi(3),
                    message: (state.lyrics != Lyrics::Found).then_some(greeting.as_str()),
                    font: (self.settings.font * dpi(self.window)) as f32 / 96.0,
                    tint: if self.glass { 0.15 } else { 0.9 },
                };
                if let Ok(step) = self.painter.paint(dc, area.right, area.bottom, &scene) {
                    self.step = step;
                }
            }
            let _ = EndPaint(self.window, &paint);
        }
    }

    /// What the bar says for a moment after the user opens the app.
    fn greeting(&self) -> String {
        let state = media::state();
        match state.lyrics {
            Lyrics::Searching => format!("Finding lyrics for\n{}", state.title),
            Lyrics::Missing => format!("No synced lyrics found for\n{}", state.title),
            Lyrics::Offline => "Can't reach the lyrics service.\nTrying again soon.".to_string(),
            Lyrics::Nothing | Lyrics::Found => {
                "Play a song and its lyrics appear here.\nDrag to move, right-click for options.".to_string()
            }
        }
    }

    fn status(&self) -> String {
        let state = media::state();
        match state.lyrics {
            _ if !self.settings.shown => "Glass Lyrics (off)".to_string(),
            Lyrics::Nothing => "Glass Lyrics".to_string(),
            Lyrics::Searching => format!("Finding lyrics: {}", state.title),
            Lyrics::Found => state.title.clone(),
            Lyrics::Missing => format!("No synced lyrics: {}", state.title),
            Lyrics::Offline => "Can't reach the lyrics service. Trying again soon.".to_string(),
        }
    }

    fn tray(&mut self, action: NOTIFY_ICON_MESSAGE) {
        let tip = self.status();
        if action == NIM_MODIFY && tip == self.tip {
            return;
        }
        if self.welcome() {
            self.welcome_until = Some(Instant::now() + WELCOME); // there is news: leave time to read it
        }
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: self.icon,
            ..Default::default()
        };
        let last = data.szTip.len() - 1; // keep the closing zero
        for (to, from) in data.szTip[..last].iter_mut().zip(tip.encode_utf16()) {
            *to = from;
        }
        unsafe {
            let _ = Shell_NotifyIconW(action, &data);
        }
        self.tip = tip;
    }

    fn command(&mut self, command: usize) {
        match command {
            SHOWN => {
                self.settings.shown = !self.settings.shown;
                media::ENABLED.store(self.settings.shown, Ordering::Relaxed);
            }
            EARLIER | LATER | IN_TIME => {
                let song = media::state().key();
                let ms = match command {
                    EARLIER => self.settings.offset(&song) - 500,
                    LATER => self.settings.offset(&song) + 500,
                    _ => 0,
                };
                self.settings.set_offset(&song, ms);
            }
            LARGER => self.settings.font = (self.settings.font + 2).min(64),
            SMALLER => self.settings.font = (self.settings.font - 2).max(12),
            STARTUP => {
                settings::set_start_with_windows(!settings::starts_with_windows());
            }
            PLACE => {
                self.settings.place = None;
                place(self.window, None);
            }
            _ => return,
        }
        self.settings.save();
        self.tray(NIM_MODIFY);
        self.refresh();
    }
}

/// Puts the window where it was, or at the bottom centre if that screen is gone.
fn place(window: HWND, saved: Option<[i32; 4]>) {
    unsafe {
        let saved = saved.map(|[left, top, right, bottom]| RECT { left, top, right, bottom });
        let saved = saved.filter(|rect| !MonitorFromRect(rect, MONITOR_DEFAULTTONULL).is_invalid());
        let rect = saved.unwrap_or_else(|| {
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
            let _ = GetMonitorInfoW(monitor, &mut info);
            let (mut dpi, mut unused) = (96, 96);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused);
            let px = |size: i32| size * dpi as i32 / 96;
            let work = info.rcWork;
            let width = px(640).min(work.right - work.left);
            let left = (work.left + work.right - width) / 2;
            RECT { left, top: work.bottom - px(150 + 24), right: left + width, bottom: work.bottom - px(24) }
        });
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
        let _ = SetWindowPos(window, HWND_TOPMOST, rect.left, rect.top, width, height, SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

/// Blurs what is behind the window. False on versions of Windows without it.
fn make_glass(window: HWND) -> bool {
    #[repr(C)]
    struct Accent {
        state: u32,
        flags: u32,
        tint: u32, // 0xAABBGGRR
        animation: u32,
    }
    #[repr(C)]
    struct Attribute {
        kind: u32,
        data: *mut Accent,
        size: usize,
    }
    const ACRYLIC: u32 = 4;
    const ACCENT_POLICY: u32 = 19;
    unsafe {
        let set = |attribute, value: u32| {
            let _ = DwmSetWindowAttribute(window, attribute, (&raw const value).cast(), 4);
        };
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
        set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0 as u32);
        // Otherwise people with coloured title bars get a coloured strip across the glass.
        set(DWMWA_CAPTION_COLOR, DWMWA_COLOR_NONE);
        set(DWMWA_BORDER_COLOR, 0x0060_5048);
        // The documented backdrop can't be made this clear, and Windows 10 doesn't have it.
        let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else { return false };
        let Some(function) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else { return false };
        let set_attribute: extern "system" fn(HWND, *mut Attribute) -> BOOL = std::mem::transmute(function);
        let mut accent = Accent { state: ACRYLIC, flags: 0, tint: 0x8018_1210, animation: 0 };
        let mut attribute = Attribute { kind: ACCENT_POLICY, data: &mut accent, size: size_of::<Accent>() };
        set_attribute(window, &mut attribute).as_bool()
    }
}

fn menu(window: HWND) {
    // The menu runs its own message loop, so the app must not stay borrowed meanwhile.
    let Some((shown, offset, has_song)) = with(|app| {
        let state = media::state();
        (app.settings.shown, app.settings.offset(&state.key()), state.lyrics == Lyrics::Found)
    }) else {
        return;
    };
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let add = |id: usize, text: &str, checked: bool, usable: bool| {
            let check = if checked { MF_CHECKED } else { MF_UNCHECKED };
            let state = if usable { MF_ENABLED } else { MF_GRAYED };
            let _ = AppendMenuW(menu, MF_STRING | check | state, id, &HSTRING::from(text));
        };
        let line = || {
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        };
        add(SHOWN, "Show lyrics", shown, true);
        line();
        add(EARLIER, "Lyrics 0.5 s earlier", false, has_song);
        add(LATER, "Lyrics 0.5 s later", false, has_song);
        add(IN_TIME, &format!("Reset timing ({:+.1} s)", offset as f32 / 1000.0), false, has_song && offset != 0);
        line();
        add(LARGER, "Larger text", false, true);
        add(SMALLER, "Smaller text", false, true);
        add(PLACE, "Reset position", false, true);
        line();
        add(STARTUP, "Start with Windows", settings::starts_with_windows(), true);
        add(EXIT, "Exit", false, true);
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let _ = SetForegroundWindow(window); // without this the menu won't close on an outside click
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, flags, at.x, at.y, 0, window, None).0 as usize;
        let _ = DestroyMenu(menu);
        match chosen {
            0 => {}
            EXIT => {
                let _ = DestroyWindow(window);
            }
            chosen => {
                with(|app| app.command(chosen));
            }
        }
    }
}

unsafe extern "system" fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        CHANGED => {
            with(|app| {
                app.refresh();
                app.tray(NIM_MODIFY);
            });
        }
        WM_TIMER => {
            with(App::refresh);
        }
        WM_PAINT => {
            // The window must always be marked as painted, or Windows asks again forever.
            if with(App::paint).is_none() {
                let _ = ValidateRect(window, None);
            }
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_NCCALCSIZE if wparam.0 != 0 => {} // no title bar or border, but still resizable
        // Glass turns flat grey on inactive windows, and this one is never active.
        WM_NCACTIVATE => return DefWindowProcW(window, message, WPARAM(1), LPARAM(-1)),
        WM_NCHITTEST => {
            let mut area = RECT::default();
            let _ = GetWindowRect(window, &mut area);
            let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
            let edge = 8 * dpi(window) / 96;
            let side = |at: i32, low: i32, high: i32| (at >= low + edge) as usize + (at >= high - edge) as usize;
            let hit = [
                [HTTOPLEFT, HTTOP, HTTOPRIGHT],
                [HTLEFT, HTCAPTION, HTRIGHT],
                [HTBOTTOMLEFT, HTBOTTOM, HTBOTTOMRIGHT],
            ];
            return LRESULT(hit[side(y, area.top, area.bottom)][side(x, area.left, area.right)] as isize);
        }
        WM_NCLBUTTONDBLCLK => {} // would maximise
        WM_NCRBUTTONUP | WM_CONTEXTMENU => menu(window),
        TRAY => match lparam.0 as u32 {
            WM_RBUTTONUP => menu(window),
            WM_LBUTTONUP => {
                with(|app| app.command(SHOWN));
            }
            _ => {}
        },
        SHOW_AGAIN => {
            with(|app| {
                app.welcome_until = Some(Instant::now() + WELCOME);
                if app.settings.shown {
                    app.refresh();
                } else {
                    app.command(SHOWN);
                }
            });
        }
        WM_SIZE => {
            let _ = InvalidateRect(window, None, false);
        }
        WM_GETMINMAXINFO => {
            let info = &mut *(lparam.0 as *mut MINMAXINFO);
            info.ptMinTrackSize = POINT { x: 240 * dpi(window) / 96, y: 56 * dpi(window) / 96 };
        }
        WM_EXITSIZEMOVE => {
            let mut area = RECT::default();
            let _ = GetWindowRect(window, &mut area);
            with(|app| {
                app.settings.set_place(area);
                app.settings.save();
            });
        }
        WM_DPICHANGED => {
            let area = &*(lparam.0 as *const RECT);
            let (width, height) = (area.right - area.left, area.bottom - area.top);
            let _ = SetWindowPos(window, None, area.left, area.top, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        WM_DISPLAYCHANGE => {
            let saved = with(|app| app.settings.place).flatten();
            place(window, saved);
        }
        WM_DESTROY => {
            with(|app| app.tray(NIM_DELETE));
            PostQuitMessage(0);
        }
        // Explorer restarted and lost the icon.
        _ if with(|app| app.taskbar_created == message) == Some(true) => {
            with(|app| app.tray(NIM_ADD));
        }
        _ => return DefWindowProcW(window, message, wparam, lparam),
    }
    LRESULT(0)
}

fn run() -> Result<()> {
    unsafe {
        let class = w!("GlassLyricsWindow");
        let _only = CreateMutexW(None, false, w!("Local\\GlassLyricsRunning"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(running) = FindWindowW(class, PCWSTR::null()) {
                let _ = PostMessageW(running, SHOW_AGAIN, WPARAM(0), LPARAM(0));
            }
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let mut settings = Settings::load();
        if settings.first_run || settings::starts_with_windows() {
            settings::set_start_with_windows(true);
        }
        let opened_by_user = !std::env::args().any(|arg| arg == settings::STARTUP_FLAG);
        settings.shown |= opened_by_user; // someone who opens the app wants to see it
        let _ = settings::update_start_menu(&mut settings); // the app works without it
        settings.save();

        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: instance,
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
        let extra = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let style = WS_POPUP | WS_THICKFRAME;
        let window = CreateWindowExW(extra, class, w!("Glass Lyrics"), style, 0, 0, 640, 150, None, None, instance, None)?;
        let glass = make_glass(window);
        place(window, settings.place);
        media::ENABLED.store(settings.shown, Ordering::Relaxed);

        let png = include_bytes!("../assets/icon32.png");
        let app = App {
            window,
            icon: CreateIconFromResourceEx(png, true, 0x0003_0000, 32, 32, LR_DEFAULTCOLOR)?,
            tip: String::new(),
            painter: Painter::new()?,
            glass,
            visible: false,
            active: None,
            slide_from: 0.0,
            slide_at: None,
            step: 0.0,
            paused_at: None,
            welcome_until: opened_by_user.then(|| Instant::now() + WELCOME),
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            settings,
        };
        APP.with(|slot| *slot.borrow_mut() = Some(app));
        with(|app| {
            app.tray(NIM_ADD);
            app.refresh();
        });
        SendMessageW(window, WM_NCACTIVATE, WPARAM(1), LPARAM(-1)); // draw the glass as if active

        let address = window.0 as isize;
        media::start(move || {
            let _ = PostMessageW(HWND(address as *mut _), CHANGED, WPARAM(0), LPARAM(0));
        });

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        let text = HSTRING::from(format!("Glass Lyrics couldn't start.\n\n{error}"));
        unsafe {
            MessageBoxW(None, &text, w!("Glass Lyrics"), MB_ICONERROR);
        }
    }
}

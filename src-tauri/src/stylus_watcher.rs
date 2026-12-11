use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};

pub struct WatcherConfig {
    pub auto_show_stylus: AtomicBool,
    pub auto_hide_outside: AtomicBool,
    pub is_minimized: AtomicBool,
    pub dock_mode: Mutex<String>,
}

impl WatcherConfig {
    pub fn new(auto_show_stylus: bool, auto_hide_outside: bool, dock_mode: String) -> Self {
        Self {
            auto_show_stylus: AtomicBool::new(auto_show_stylus),
            auto_hide_outside: AtomicBool::new(auto_hide_outside),
            is_minimized: AtomicBool::new(false),
            dock_mode: Mutex::new(dock_mode),
        }
    }

    pub fn update(&self, auto_show_stylus: bool, auto_hide_outside: bool, dock_mode: String) {
        self.auto_show_stylus
            .store(auto_show_stylus, Ordering::Relaxed);
        self.auto_hide_outside
            .store(auto_hide_outside, Ordering::Relaxed);
        if let Ok(mut guard) = self.dock_mode.lock() {
            *guard = dock_mode;
        }
    }

    pub fn set_minimized(&self, minimized: bool) {
        self.is_minimized.store(minimized, Ordering::Relaxed);
    }
}

#[cfg(windows)]
pub fn start_stylus_watcher(app: AppHandle, config: Arc<WatcherConfig>) {
    use std::sync::mpsc;
    use std::sync::OnceLock;
    use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationValuePattern, UIA_ComboBoxControlTypeId,
        UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_TextPatternId, UIA_ValuePatternId,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetMessageW, SetWindowsHookExW, UnhookWindowsHookEx, MSG, MSLLHOOKSTRUCT,
        WH_MOUSE_LL, WM_LBUTTONDOWN,
    };

    // Official Microsoft Win32 signature identifying Pen/Touch input from Windows Ink / Huion.
    const MI_WP_SIGNATURE: usize = 0xFF51_5700;
    const SIGNATURE_MASK: usize = 0xFFFF_FF00;

    #[derive(Clone, Copy)]
    struct PointerTap {
        x: i32,
        y: i32,
        is_pen: bool,
    }

    static TX: OnceLock<mpsc::SyncSender<PointerTap>> = OnceLock::new();
    let (tx, rx) = mpsc::sync_channel::<PointerTap>(16);
    let _ = TX.set(tx);

    unsafe extern "system" fn mouse_hook_proc(
        n_code: i32,
        w_param: WPARAM,
        l_param: LPARAM,
    ) -> LRESULT {
        if n_code >= 0 && w_param.0 as u32 == WM_LBUTTONDOWN {
            let info = &*(l_param.0 as *const MSLLHOOKSTRUCT);
            let is_pen = (info.dwExtraInfo & SIGNATURE_MASK) == MI_WP_SIGNATURE;
            if let Some(sender) = TX.get() {
                let _ = sender.try_send(PointerTap {
                    x: info.pt.x,
                    y: info.pt.y,
                    is_pen,
                });
            }
        }
        CallNextHookEx(None, n_code, w_param, l_param)
    }

    let fg_app = app.clone();

    // Worker thread: inspects UI Automation element under tapped point & toggles overlay.
    std::thread::spawn(move || {
        // SAFETY: Initializing COM in MTA mode for UI Automation on this worker thread.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let uia: Option<IUIAutomation> =
            unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok() };

        while let Ok(tap) = rx.recv() {
            let Some(win) = app.get_webview_window("main") else {
                continue;
            };
            let Ok(raw_hwnd) = win.hwnd() else {
                continue;
            };
            let hwnd = crate::win_overlay::hwnd_from_raw(raw_hwnd.0 as isize);

            // Ignore taps inside our own overlay window.
            if crate::win_overlay::is_point_inside_window(hwnd, tap.x, tap.y) {
                continue;
            }

            // Record the external foreground window right after an outside tap.
            std::thread::sleep(std::time::Duration::from_millis(55));
            crate::win_overlay::remember_foreground_if_external(hwnd);

            let is_visible = win.is_visible().unwrap_or(false);
            let is_minimized = config.is_minimized.load(Ordering::Relaxed);
            let auto_show = config.auto_show_stylus.load(Ordering::Relaxed);
            let auto_hide = config.auto_hide_outside.load(Ordering::Relaxed);

            if tap.is_pen && auto_show {
                let is_editable = uia
                    .as_ref()
                    .map(|automation| is_point_editable(automation, tap.x, tap.y))
                    .unwrap_or(false);

                if is_editable {
                    if is_minimized {
                        config.set_minimized(false);
                        let _ = win.emit("restore-from-pill", ());
                        std::thread::sleep(std::time::Duration::from_millis(35));
                    }
                    let dock = config
                        .dock_mode
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_else(|_| "cursor".to_string());
                    crate::win_overlay::position_overlay(hwnd, tap.x, tap.y, &dock);
                    crate::win_overlay::show_without_focus(hwnd);
                } else if is_visible && !is_minimized && auto_hide {
                    let _ = win.hide();
                }
            } else if is_visible && !is_minimized && auto_hide {
                let _ = win.hide();
            }
        }

        fn is_point_editable(uia: &IUIAutomation, x: i32, y: i32) -> bool {
            // SAFETY: Calling standard COM UI Automation methods on initialized `IUIAutomation`.
            unsafe {
                let Ok(elem) = uia.ElementFromPoint(POINT { x, y }) else {
                    return false;
                };
                if elem.CurrentIsEnabled().map(|b| !b.as_bool()).unwrap_or(false) {
                    return false;
                }
                if let Ok(ct) = elem.CurrentControlType() {
                    if ct == UIA_EditControlTypeId
                        || ct == UIA_DocumentControlTypeId
                        || ct == UIA_ComboBoxControlTypeId
                    {
                        return true;
                    }
                }
                if let Ok(pat_unk) = elem.GetCurrentPattern(UIA_ValuePatternId) {
                    if let Ok(val_pat) = windows::core::Interface::cast::<IUIAutomationValuePattern>(&pat_unk) {
                        if val_pat.CurrentIsReadOnly().map(|b| !b.as_bool()).unwrap_or(false) {
                            return true;
                        }
                    }
                }
                elem.GetCurrentPattern(UIA_TextPatternId).is_ok()
            }
        }
    });

    // Lightweight background foreground tracker so LAST_TARGET_HWND stays accurate
    // even when switching windows with Alt+Tab or keyboard shortcuts.
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(350));
        if let Some(win) = fg_app.get_webview_window("main") {
            if let Ok(raw_hwnd) = win.hwnd() {
                crate::win_overlay::remember_foreground_if_external(
                    crate::win_overlay::hwnd_from_raw(raw_hwnd.0 as isize),
                );
            }
        }
    });

    // Dedicated message-pump thread for the low-level mouse/pen hook.
    std::thread::spawn(move || {
        // SAFETY: Standard Win32 low-level mouse hook with message pump on its own thread.
        unsafe {
            let Ok(hook) = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), None, 0) else {
                return;
            };
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
            let _ = UnhookWindowsHookEx(hook);
        }
    });
}

#[cfg(not(windows))]
pub fn start_stylus_watcher(_app: AppHandle, _config: Arc<WatcherConfig>) {}

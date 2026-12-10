#[cfg(windows)]
use std::sync::atomic::{AtomicIsize, Ordering};
#[cfg(windows)]
use windows::Win32::Foundation::{HWND, POINT, RECT};

#[cfg(windows)]
static LAST_TARGET_HWND: AtomicIsize = AtomicIsize::new(0);

#[cfg(windows)]
pub fn hwnd_from_raw(raw: isize) -> HWND {
    HWND(raw as *mut core::ffi::c_void)
}

#[cfg(windows)]
fn is_same_or_child_of(candidate: HWND, owner: HWND) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GA_ROOT};
    if candidate.0.is_null() || owner.0.is_null() {
        return false;
    }
    if candidate == owner {
        return true;
    }
    // SAFETY: `GetAncestor` safely checks the root window of any valid HWND.
    unsafe { GetAncestor(candidate, GA_ROOT) == owner }
}

/// Records the current foreground window if it is NOT Lápiz a Texto itself.
#[cfg(windows)]
pub fn remember_foreground_if_external(lapiz_hwnd: HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindow};

    // SAFETY: Standard Win32 query of current foreground HWND.
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.0.is_null() && IsWindow(fg).as_bool() && !is_same_or_child_of(fg, lapiz_hwnd) {
            LAST_TARGET_HWND.store(fg.0 as isize, Ordering::Relaxed);
        }
    }
}

/// Ensures keyboard focus is on the target external window before calling `SendInput`.
/// Returns `true` if Lápiz a Texto had to be temporarily hidden to yield focus (so caller can re-show it).
#[cfg(windows)]
pub fn ensure_target_focused(lapiz_hwnd: HWND) -> bool {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, IsWindow, SetForegroundWindow, ShowWindow,
        SW_HIDE,
    };

    // SAFETY: Standard Win32 foreground/focus transfer calls with handle validation.
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.0.is_null() && !is_same_or_child_of(fg, lapiz_hwnd) {
            // Focus is ALREADY on the external target window — zero flicker!
            LAST_TARGET_HWND.store(fg.0 as isize, Ordering::Relaxed);
            return false;
        }

        // WebView2 or user interaction activated our window: restore focus to last target.
        let target_raw = LAST_TARGET_HWND.load(Ordering::Relaxed);
        if target_raw != 0 {
            let target = hwnd_from_raw(target_raw);
            if IsWindow(target).as_bool() && !is_same_or_child_of(target, lapiz_hwnd) {
                let our_tid = GetCurrentThreadId();
                let target_tid = GetWindowThreadProcessId(target, None);
                if target_tid != 0 && target_tid != our_tid {
                    let _ = AttachThreadInput(our_tid, target_tid, true);
                    let _ = SetForegroundWindow(target);
                    let _ = AttachThreadInput(our_tid, target_tid, false);
                } else {
                    let _ = SetForegroundWindow(target);
                }
                std::thread::sleep(std::time::Duration::from_millis(45));
                let new_fg = GetForegroundWindow();
                if !new_fg.0.is_null() && !is_same_or_child_of(new_fg, lapiz_hwnd) {
                    return false;
                }
            }
        }

        // Fallback: hide briefly so Windows hands focus back to the previous app.
        let _ = ShowWindow(lapiz_hwnd, SW_HIDE);
        std::thread::sleep(std::time::Duration::from_millis(100));
        true
    }
}

/// Applies frameless floating overlay styling:
/// - `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW` so touching the canvas avoids stealing focus.
/// - Windows 11 rounded corners + transient Acrylic backdrop (gracefully ignored on Win10).
#[cfg(windows)]
pub fn apply_overlay_chrome(hwnd: HWND) {
    use std::mem::size_of;
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, HWND_TOPMOST,
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW,
    };

    // SAFETY: `hwnd` is a valid top-level window handle created by Tauri.
    unsafe {
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let new_style = ex_style | (WS_EX_NOACTIVATE.0 as isize) | (WS_EX_TOOLWINDOW.0 as isize);
        let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_style);

        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );

        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const core::ffi::c_void,
            size_of::<i32>() as u32,
        );
    }
}

/// Shows the overlay without stealing keyboard focus from the target application.
#[cfg(windows)]
pub fn show_without_focus(hwnd: HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SW_SHOWNOACTIVATE,
    };

    remember_foreground_if_external(hwnd);

    // SAFETY: `hwnd` is a valid top-level window handle.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// Positions the overlay either near `(x, y)` (below the tapped text field, or above if near bottom)
/// or docked neatly at the bottom of the monitor containing `(x, y)`.
#[cfg(windows)]
pub fn position_overlay(hwnd: HWND, x: i32, y: i32, dock_mode: &str) {
    use std::mem::size_of;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOSIZE,
    };

    // SAFETY: Win32 structs are properly initialized with `cbSize`.
    unsafe {
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return;
        }
        let win_w = (rect.right - rect.left).max(460);
        let win_h = (rect.bottom - rect.top).max(210);

        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut mi).as_bool() {
            return;
        }
        let work = mi.rcWork;
        let margin = 14;

        let (target_x, target_y) = if dock_mode == "bottom" {
            let cx = work.left + ((work.right - work.left) - win_w) / 2;
            let by = work.bottom - win_h - 24;
            (cx, by)
        } else {
            let mut tx = x - win_w / 2;
            tx = tx.clamp(
                work.left + margin,
                (work.right - win_w - margin).max(work.left + margin),
            );

            let below_y = y + 34;
            let above_y = y - win_h - 34;
            let ty = if below_y + win_h <= work.bottom - margin {
                below_y
            } else if above_y >= work.top + margin {
                above_y
            } else {
                (work.bottom - win_h - margin).max(work.top + margin)
            };
            (tx, ty)
        };

        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            target_x,
            target_y,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// Returns whether screen coordinates `(x, y)` fall inside `hwnd`.
#[cfg(windows)]
pub fn is_point_inside_window(hwnd: HWND, x: i32, y: i32) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

    // SAFETY: `hwnd` is a valid top-level window handle.
    unsafe {
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return false;
        }
        x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom
    }
}

/// Gets the top-left screen coordinates (physical pixels) of `hwnd`.
#[cfg(windows)]
pub fn get_window_pos(hwnd: HWND) -> Option<(i32, i32)> {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

    // SAFETY: `hwnd` is a valid top-level window handle.
    unsafe {
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_ok() {
            Some((rect.left, rect.top))
        } else {
            None
        }
    }
}

/// Moves `hwnd` to physical screen coordinates `(x, y)` without activating or stealing focus.
#[cfg(windows)]
pub fn set_window_pos_no_activate(hwnd: HWND, x: i32, y: i32) {
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOSIZE,
    };

    // SAFETY: `hwnd` is a valid top-level window handle.
    unsafe {
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Gets the physical width and height of `hwnd`.
#[cfg(windows)]
pub fn get_window_size(hwnd: HWND) -> Option<(i32, i32)> {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

    // SAFETY: `hwnd` is a valid top-level window handle.
    unsafe {
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_ok() {
            Some((rect.right - rect.left, rect.bottom - rect.top))
        } else {
            None
        }
    }
}

/// Smoothly resizes `hwnd` in physical pixels without stealing focus or moving its top-left corner.
#[cfg(windows)]
pub fn set_window_size_no_activate(hwnd: HWND, w: i32, h: i32) {
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
    };

    let clamped_w = w.clamp(480, 2400);
    let clamped_h = h.clamp(235, 1400);

    // SAFETY: `hwnd` is a valid top-level window handle.
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            clamped_w,
            clamped_h,
            SWP_NOMOVE | SWP_NOACTIVATE,
        );
    }
}

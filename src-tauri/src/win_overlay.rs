#[cfg(windows)]
use windows::Win32::Foundation::{HWND, POINT, RECT};

#[cfg(windows)]
pub fn hwnd_from_raw(raw: isize) -> HWND {
    HWND(raw as *mut core::ffi::c_void)
}

/// Applies frameless floating overlay styling:
/// - `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW` so touching the canvas never steals focus
///   from the active application (zero-flicker live text injection).
/// - Windows 11 rounded corners + transient Acrylic backdrop (gracefully ignored on Win10).
#[cfg(windows)]
pub fn apply_overlay_chrome(hwnd: HWND) {
    use std::mem::size_of;
    use windows::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_WINDOW_CORNER_PREFERENCE,
        DWMSBT_TRANSIENTWINDOW, DWMWCP_ROUND,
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

        let backdrop = DWMSBT_TRANSIENTWINDOW;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop as *const _ as *const core::ffi::c_void,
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
        let win_h = (rect.bottom - rect.top).max(175);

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
            tx = tx.clamp(work.left + margin, (work.right - win_w - margin).max(work.left + margin));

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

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
    use windows::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetWindowThreadProcessId, GA_ROOT,
    };
    if candidate.0.is_null() || owner.0.is_null() {
        return false;
    }
    if candidate == owner {
        return true;
    }
    // SAFETY: Checking process ID and root ancestor of valid HWNDs.
    unsafe {
        let mut cand_pid: u32 = 0;
        GetWindowThreadProcessId(candidate, Some(&mut cand_pid));
        if cand_pid == std::process::id() {
            return true;
        }
        GetAncestor(candidate, GA_ROOT) == owner
    }
}

/// Returns true for Windows taskbar/desktop/shell chrome windows that should never
/// overwrite the last real application window target.
#[cfg(windows)]
fn is_ignored_shell_window(hwnd: HWND) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GetClassNameW;

    let mut buf = [0u16; 128];
    // SAFETY: `buf` is a valid stack buffer passed to `GetClassNameW`.
    let len = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    if len == 0 {
        return false;
    }
    let class_name = String::from_utf16_lossy(&buf[..len]);
    matches!(
        class_name.as_str(),
        "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Progman"
            | "WorkerW"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
    )
}

/// Records the current foreground window if it is a real external application window.
#[cfg(windows)]
pub fn remember_foreground_if_external(lapiz_hwnd: HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindow, IsWindowVisible};

    // SAFETY: Standard Win32 query of current foreground HWND.
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.0.is_null()
            && IsWindow(fg).as_bool()
            && IsWindowVisible(fg).as_bool()
            && !is_same_or_child_of(fg, lapiz_hwnd)
            && !is_ignored_shell_window(fg)
        {
            LAST_TARGET_HWND.store(fg.0 as isize, Ordering::Relaxed);
        }
    }
}

/// Ensures keyboard focus is on the target external window before calling `SendInput`.
/// Works across multiple/extended monitors by attaching the current foreground thread
/// (not just the worker thread) to the target window's thread before `SetForegroundWindow`.
/// Returns `true` if Lápiz a Texto had to be temporarily hidden to yield focus.
#[cfg(windows)]
pub fn ensure_target_focused(lapiz_hwnd: HWND) -> bool {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, IsWindow, IsWindowVisible,
        SetForegroundWindow, ShowWindow, SW_HIDE,
    };

    // SAFETY: Standard Win32 foreground/focus transfer calls with handle validation.
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.0.is_null()
            && !is_same_or_child_of(fg, lapiz_hwnd)
            && !is_ignored_shell_window(fg)
        {
            // Focus is ALREADY on the external target window — zero flicker!
            LAST_TARGET_HWND.store(fg.0 as isize, Ordering::Relaxed);
            return false;
        }

        let target_raw = LAST_TARGET_HWND.load(Ordering::Relaxed);
        if target_raw != 0 {
            let target = hwnd_from_raw(target_raw);
            if IsWindow(target).as_bool()
                && IsWindowVisible(target).as_bool()
                && !is_same_or_child_of(target, lapiz_hwnd)
            {
                let our_tid = GetCurrentThreadId();
                let fg_tid = if !fg.0.is_null() {
                    GetWindowThreadProcessId(fg, None)
                } else {
                    0
                };
                let lapiz_tid = GetWindowThreadProcessId(lapiz_hwnd, None);
                let target_tid = GetWindowThreadProcessId(target, None);

                let attach_fg = fg_tid != 0 && fg_tid != our_tid;
                let attach_lapiz = lapiz_tid != 0 && lapiz_tid != our_tid && lapiz_tid != fg_tid;
                let attach_target =
                    target_tid != 0 && target_tid != our_tid && target_tid != fg_tid && target_tid != lapiz_tid;

                if attach_fg {
                    let _ = AttachThreadInput(our_tid, fg_tid, true);
                }
                if attach_lapiz {
                    let _ = AttachThreadInput(our_tid, lapiz_tid, true);
                }
                if attach_target {
                    let _ = AttachThreadInput(our_tid, target_tid, true);
                }

                let _ = SetForegroundWindow(target);

                if attach_target {
                    let _ = AttachThreadInput(our_tid, target_tid, false);
                }
                if attach_lapiz {
                    let _ = AttachThreadInput(our_tid, lapiz_tid, false);
                }
                if attach_fg {
                    let _ = AttachThreadInput(our_tid, fg_tid, false);
                }

                std::thread::sleep(std::time::Duration::from_millis(55));
                let new_fg = GetForegroundWindow();
                if !new_fg.0.is_null()
                    && !is_same_or_child_of(new_fg, lapiz_hwnd)
                    && !is_ignored_shell_window(new_fg)
                {
                    return false;
                }
            }
        }

        // Fallback: hide briefly and explicitly re-focus the saved target window.
        let _ = ShowWindow(lapiz_hwnd, SW_HIDE);
        std::thread::sleep(std::time::Duration::from_millis(60));
        if target_raw != 0 {
            let target = hwnd_from_raw(target_raw);
            if IsWindow(target).as_bool() && !is_same_or_child_of(target, lapiz_hwnd) {
                let _ = SetForegroundWindow(target);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(70));
        true
    }
}

/// Excludes or includes `hwnd` from screenshots and screen capture (Flameshot, Lightshot, etc.)
/// using Win32 `SetWindowDisplayAffinity` (`WDA_EXCLUDEFROMCAPTURE`).
#[cfg(windows)]
pub fn set_exclude_from_capture(hwnd: HWND, exclude: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    };

    // SAFETY: `hwnd` is a valid top-level window handle belonging to this process.
    unsafe {
        let affinity = if exclude {
            WDA_EXCLUDEFROMCAPTURE
        } else {
            WDA_NONE
        };
        let _ = SetWindowDisplayAffinity(hwnd, affinity);
    }
}

/// Applies frameless floating overlay styling:
/// - `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW` so touching the canvas avoids stealing focus.
/// - Windows 11 rounded corners (gracefully ignored on Win10).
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
        let win_h = (rect.bottom - rect.top).max(235);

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

/// Restores `hwnd` to saved physical coordinates `(x, y)` clamped safely inside
/// the nearest currently connected monitor's work area (handles disconnected displays).
#[cfg(windows)]
pub fn restore_window_pos_clamped(hwnd: HWND, x: i32, y: i32) {
    use std::mem::size_of;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOSIZE,
    };

    // SAFETY: Standard Win32 monitor/rect queries with initialized structs.
    unsafe {
        let mut rect = RECT::default();
        let (win_w, win_h) = if GetWindowRect(hwnd, &mut rect).is_ok() {
            ((rect.right - rect.left).max(100), (rect.bottom - rect.top).max(38))
        } else {
            (680, 275)
        };

        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut mi).as_bool() {
            return;
        }
        let work = mi.rcWork;
        let clamped_x = x.clamp(work.left, (work.right - win_w).max(work.left));
        let clamped_y = y.clamp(work.top, (work.bottom - win_h).max(work.top));

        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            clamped_x,
            clamped_y,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE,
        );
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

    let clamped_w = w.clamp(80, 2400);
    let clamped_h = h.clamp(32, 1400);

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

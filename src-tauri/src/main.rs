#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
fn acquire_single_instance_mutex() -> Option<windows::Win32::Foundation::HANDLE> {
    use windows::core::w;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;

    // SAFETY: Standard Win32 named mutex to prevent duplicate instances fighting over focus/hooks.
    unsafe {
        let handle = CreateMutexW(None, false, w!("Local\\LapizTextoWin_SingleInstance")).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = windows::Win32::Foundation::CloseHandle(handle);
            return None;
        }
        Some(handle)
    }
}

fn main() {
    #[cfg(windows)]
    let _instance_guard = match acquire_single_instance_mutex() {
        Some(h) => h,
        None => return,
    };

    lapiz_texto_win_lib::run();
}

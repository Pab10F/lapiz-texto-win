use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RemoteKey {
    Backspace,
    Tab,
    Enter,
    Left,
    Right,
    Escape,
}

pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| format!("No se pudo abrir portapapeles: {e}"))?;
    clipboard
        .set_text(text.to_string())
        .map_err(|e| format!("No se pudo copiar al portapapeles: {e}"))
}

#[cfg(windows)]
pub fn send_unicode_text(text: &str) -> Result<(), String> {
    use std::mem::size_of;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
        VIRTUAL_KEY, VK_RETURN,
    };

    let mut inputs: Vec<INPUT> = Vec::with_capacity(text.len() * 2);

    for ch in text.chars() {
        if ch == '\n' {
            inputs.push(make_vk_input(VK_RETURN, false));
            inputs.push(make_vk_input(VK_RETURN, true));
            continue;
        }
        if ch == '\r' {
            continue;
        }

        let mut utf16 = [0u16; 2];
        for unit in ch.encode_utf16(&mut utf16).iter().copied() {
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0),
                        wScan: unit,
                        dwFlags: KEYEVENTF_UNICODE,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0),
                        wScan: unit,
                        dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
        }
    }

    if inputs.is_empty() {
        return Ok(());
    }

    // SAFETY: `inputs` is a valid, contiguous slice of initialized `INPUT` structs and
    // `cbSize` matches `size_of::<INPUT>() as i32` as required by Win32 `SendInput`.
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    if sent == 0 {
        return Err("SendInput no pudo inyectar el texto (posible ventana elevada)".to_string());
    }
    Ok(())
}

#[cfg(windows)]
pub fn send_remote_key(key: RemoteKey) -> Result<(), String> {
    use std::mem::size_of;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, VK_BACK, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_TAB,
    };

    let vk = match key {
        RemoteKey::Backspace => VK_BACK,
        RemoteKey::Tab => VK_TAB,
        RemoteKey::Enter => VK_RETURN,
        RemoteKey::Left => VK_LEFT,
        RemoteKey::Right => VK_RIGHT,
        RemoteKey::Escape => VK_ESCAPE,
    };

    let inputs = [make_vk_input(vk, false), make_vk_input(vk, true)];
    // SAFETY: `inputs` is a valid 2-element stack array of initialized `INPUT` structs.
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    if sent == 0 {
        return Err("SendInput no pudo enviar la tecla".to_string());
    }
    Ok(())
}

#[cfg(windows)]
fn make_vk_input(
    vk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY,
    key_up: bool,
) -> windows::Win32::UI::Input::KeyboardAndMouse::INPUT {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
    };

    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if key_up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

#[cfg(windows)]
pub fn send_backspaces_and_text(delete_chars: usize, replacement: &str) -> Result<(), String> {
    use std::mem::size_of;
    use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, VK_BACK};

    let count = delete_chars.min(256);
    if count > 0 {
        let mut bs_inputs: Vec<INPUT> = Vec::with_capacity(count * 2);
        for _ in 0..count {
            bs_inputs.push(make_vk_input(VK_BACK, false));
            bs_inputs.push(make_vk_input(VK_BACK, true));
        }
        // SAFETY: `bs_inputs` is a contiguous initialized slice of Win32 `INPUT` structs.
        let sent = unsafe { SendInput(&bs_inputs, size_of::<INPUT>() as i32) };
        if sent == 0 {
            return Err("SendInput no pudo borrar la palabra anterior".to_string());
        }
        if !replacement.is_empty() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    if !replacement.is_empty() {
        send_unicode_text(replacement)?;
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn send_backspaces_and_text(_delete_chars: usize, _replacement: &str) -> Result<(), String> {
    Err("Inyección Win32 disponible solo en Windows".to_string())
}

#[cfg(not(windows))]
pub fn send_unicode_text(_text: &str) -> Result<(), String> {
    Err("Inyección Win32 disponible solo en Windows".to_string())
}

#[cfg(not(windows))]
pub fn send_remote_key(_key: RemoteKey) -> Result<(), String> {
    Err("Inyección Win32 disponible solo en Windows".to_string())
}

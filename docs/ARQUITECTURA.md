# Arquitectura — Lápiz a Texto (Windows)

## Visión general

La aplicación sigue una arquitectura **Rust-first sobre Tauri v2**: toda la lógica de sistema, red, OCR offline, normalización de texto e inyección Win32 vive en Rust (`src-tauri/src/`), mientras que la interfaz (`ui/`) utiliza HTML5 Canvas + CSS + JS vanilla sin bundlers para arranque instantáneo y captura nativa de presión del lápiz vía **Pointer Events** (Windows Ink).

```mermaid
flowchart LR
    UI["UI WebView2 (ui/)<br/>PointerEvent.pressure + Canvas"] -->|IPC invoke| LIB["Tauri Core (lib.rs)<br/>Tray + Ctrl+Alt+W"]
    LIB --> REC["recognize.rs<br/>Google Input Tools"]
    REC -->|sin conexión| PNG["Render PNG en memoria<br/>(image crate)"]
    PNG --> OLLAMA["Ollama local<br/>127.0.0.1:11434"]
    OLLAMA -->|no disponible| TESS["Tesseract OCR"]
    LIB --> TXT["text_utils.rs<br/>Aa + gesto ←"]
    LIB --> INJ["injector.rs<br/>Win32 SendInput + arboard"]
    LIB --> STATE["state.rs<br/>%APPDATA%/LapizTexto/state.json"]
```

---

## Estructura de archivos

| Ruta | Responsabilidad |
| :--- | :--- |
| `src-tauri/src/main.rs` | Punto de entrada Windows (`windows_subsystem = "windows"`). |
| `src-tauri/src/lib.rs` | Configuración de Tauri v2, bandeja del sistema (`TrayIconBuilder`), atajo global `Ctrl+Alt+W`, cierre a segundo plano y comandos IPC. |
| `src-tauri/src/win_overlay.rs` | Estilo Win32 `WS_EX_NOACTIVATE \| WS_EX_TOOLWINDOW`, esquinas redondeadas + Acrylic DWM de Windows 11 y posicionamiento inteligente multi-monitor (`MonitorFromPoint`). |
| `src-tauri/src/stylus_watcher.rs` | Hook `WH_MOUSE_LL` que filtra toques de lápiz (`MI_WP_SIGNATURE`) y consulta `IUIAutomation::ElementFromPoint` en un hilo MTA para mostrar/ocultar la barra automáticamente. |
| `src-tauri/src/injector.rs` | Inyección nativa Win32 en vivo con `SendInput` (`KEYEVENTF_UNICODE` para UTF-16 completo y teclas virtuales `VK_*`) sin ocultar la ventana + respaldo en portapapeles (`arboard`). |
| `src-tauri/src/recognize.rs` | Cliente HTTP `reqwest` para Google Input Tools (`es-t-i0-handwrit` / `en-t-i0-handwrit`), rasterizador PNG con presión y fallback automático a Ollama visión / Tesseract. |
| `src-tauri/src/text_utils.rs` | Normalización a formato oración (`normalize_sentence_case`) preservando siglas y detección geométrica/temporal del gesto rápido `←` (`is_swipe_left_delete_gesture`), con pruebas unitarias. |
| `src-tauri/src/state.rs` | Carga, validación (`sanitize`) y persistencia de preferencias, tamaños de ventana, historial (máx. 10) y plantillas (máx. 20) en `%APPDATA%\LapizTexto\state.json`. |
| `ui/index.html`, `ui/styles.css`, `ui/app.js` | Interfaz oscura inspirada en Libadwaita, lienzo con guías de cuaderno, curvas cuadráticas suavizadas con grosor por presión y flujo `Auto +`. |
| `install.ps1` / `uninstall.ps1` | Instalación y desinstalación rápida para el usuario actual (Menú Inicio y arranque automático). |

---

## Flujo de inyección de texto en Windows

1. El usuario pulsa **Enviar** (`Ctrl+Enter`) o **Enviar + ↵** (`Ctrl+Shift+Enter`).
2. `inject_text` copia el texto al portapapeles (`arboard`) como respaldo inmediato.
3. Oculta la ventana de **Lápiz a Texto** para que Windows devuelva el foco automáticamente a la ventana previamente activa.
4. Tras una breve espera (`110 ms`) para completar el cambio de foco, `send_unicode_text` construye un arreglo contiguo de estructuras Win32 `INPUT` usando `KEYEVENTF_UNICODE` (soportando pares sustitutos UTF-16, tildes, `ñ`, `¿`, `¡` y saltos de línea vía `VK_RETURN`) y lo despacha con `SendInput`.
5. Si el modo **Fijo** (`keep_open`) está activo, vuelve a mostrar y enfocar el panel tras `90 ms`.

> **Nota sobre seguridad Win32 (UIPI):** por diseño de Windows, un proceso sin privilegios de administrador no puede inyectar eventos `SendInput` en ventanas ejecutadas *como Administrador*. En ese caso, el texto queda igualmente copiado en el portapapeles listo para pegar con `Ctrl + V`.

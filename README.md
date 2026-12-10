# Lápiz a Texto (Windows)

Aplicación nativa para **Windows 10/11** construida en **Rust + Tauri v2** para convertir **escritura a mano con lápiz óptico (*stylus*) en texto** en todo el sistema. Port con paridad completa de [Lápiz a Texto v4](https://github.com/Pab10F/Lapizatexto), diseñada especialmente para tabletas gráficas con pantalla como la **Huion Kamvas 13**.

---

## Características principales (v2.0)

- **Aparición automática por intención del lápiz (Windows UI Automation):** al tocar con el lápiz óptico (`MI_WP_SIGNATURE`) cualquier campo editable (`Edit`, `Document`, chats, barras de búsqueda, Obsidian), la barra flotante aparece automáticamente justo debajo del campo (o anclada en el borde inferior del monitor activo) y se oculta al tocar fuera.
- **Overlay flotante translúcido sin bordes (`Acrylic` + `Ghost`):** barra compacta (~680×235 px) con efecto Acrylic de Windows 11, bordes redondeados, menú plegable **`⋯`** y auto-transparencia (*Ghost*) tras 3 segundos de reposo para leer lo que hay detrás.
- **Escritura en vivo sin robar foco ni parpadear (`WS_EX_NOACTIVATE`):** la ventana nunca quita el foco a tu aplicación destino; en modo **`⚡ En vivo`**, cada palabra que terminas entra directamente en el campo activo vía Win32 `SendInput` (`KEYEVENTF_UNICODE`) con soporte completo de español (`áéíóúüñ¿¡`) y copia al portapapeles.
- **Sensibilidad de presión real (Windows Ink / Huion):** captura nativa de `PointerEvent.pressure` + `getCoalescedEvents()` sobre lienzo HTML5 acelerado con curvas cuadráticas suavizadas y grosor variable.
- **Frases y párrafos largos (`Auto +`):** barra de cuenta regresiva configurable (`0.8s` / `1.2s` / `1.8s`) que añade el texto reconocido al cuadro superior y limpia el lienzo automáticamente para escribir de corrido.
- **Formato oración inteligente (`Aa`):** corrige mayúsculas aleatorias al escribir en imprenta, preservando siglas comunes (`OK`, `PDF`, `USB`, `IA`, `RUT`, `DNI`, `API`, etc.).
- **Gesto rápido para borrar (`←`):** un trazo recto y rápido de derecha a izquierda sobre el lienzo vacío borra al instante la última palabra del cuadro de texto.
- **`Enviar` y `Enviar + ↵`:** inyecta el texto en la ventana previamente activa y, opcionalmente, pulsa `Enter` automáticamente.
- **Teclas directas (`Teclas`):** envía `⌫`, `⇥ Tab`, `↵ Enter`, `←`, `→` o `Esc` directamente a la ventana en segundo plano.
- **Frases rápidas (`★`), Historial (`🕒`), Zoom (`A14–A26`) y Modo compacto:** con persistencia automática en `%APPDATA%\LapizTexto\state.json`.
- **Respaldo automático 100 % offline:** si no hay conexión a internet, renderiza los trazos a PNG en memoria y usa un modelo de visión local en **Ollama** (`127.0.0.1:11434`) o **Tesseract OCR**.
- **Ligera y siempre lista:** binario nativo compilado en Rust (~4.7 MB), vive en la bandeja del sistema y aparece al instante con **`Ctrl + Alt + W`**.

---

## Requisitos

- **Windows 10 / 11 (x64)** con **WebView2 Runtime** (preinstalado en Windows 11 y Windows 10 actualizado).
- **Opcional (respaldo 100 % offline):**
  - **Ollama** corriendo en `http://127.0.0.1:11434` con un modelo de visión (`llava`, `gemma3`, `minicpm-v`, `moondream`, `pixtral`, `*-vl`, etc.), o
  - **Tesseract OCR** en el `PATH` (`winget install UB-Mannheim.TesseractOCR`).
- **Solo para compilar desde fuente:** Rust 1.75+, MSVC Build Tools (Visual Studio) y Node.js 18+.

---

## Instalación rápida

### Opción A — Compilar e instalar con `install.ps1` (Menú Inicio + arranque automático)

```powershell
git clone https://github.com/Pab10F/lapiz-texto-win.git
cd lapiz-texto-win
npm install
npm run build
.\install.ps1
```

Esto copia `lapiz-texto-win.exe` a `%LOCALAPPDATA%\LapizTexto\`, crea el acceso directo en el **Menú Inicio** y lo agrega al inicio automático de Windows *(usa `.\install.ps1 -NoAutostart` si no quieres inicio automático)*.

### Opción B — Instalador Windows (NSIS `.exe`)

Al ejecutar `npm run build`, Tauri también genera el instalador gráfico de Windows en:

```text
src-tauri/target/release/bundle/nsis/
```

---

## Atajos y gestos

| Acción | Atajo / Gesto |
| :--- | :--- |
| Mostrar u ocultar **Lápiz a Texto** | `Ctrl + Alt + W` *(o botón mapeado en tu tableta)* |
| Borrar última palabra del cuadro de texto | Trazo rápido recto `←` (derecha a izquierda) sobre el lienzo vacío |
| Enviar texto a la ventana activa | `Ctrl + Enter` *(o botón **Enviar**)* |
| Enviar texto y pulsar `Enter` automáticamente | `Ctrl + Shift + Enter` *(o botón **Enviar + ↵**)* |
| Ocultar a la bandeja del sistema | `Esc` o botón `X` |
| Cerrar completamente | Clic derecho en el ícono de la bandeja → **Salir completamente** |

---

## Configuración recomendada para Huion Kamvas 13 en Windows

1. En el driver de **HuionTablet**, activa **Windows Ink** para aprovechar la sensibilidad de presión nativa en el lienzo.
2. Asigna uno de los botones laterales de la tableta al atajo **`Ctrl + Alt + W`** para invocar y ocultar el panel con un toque.

---

## Desarrollo y pruebas

```powershell
# Ejecutar pruebas unitarias del backend en Rust
cd src-tauri
cargo test

# Ejecutar en modo desarrollo (hot reload de Rust/UI)
cd ..
npm run dev

# Compilar binario release optimizado e instalador NSIS
npm run build
```

Para detalles internos de módulos, flujo de inyección Win32 y cadena de reconocimiento, consulta [docs/ARQUITECTURA.md](docs/ARQUITECTURA.md).

---

## Desinstalación

```powershell
.\uninstall.ps1
```

*(Conserva tus plantillas e historial en `%APPDATA%\LapizTexto\state.json`.)*

## Licencia

[MIT](LICENSE)

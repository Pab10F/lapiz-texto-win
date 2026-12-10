use crate::text_utils::StrokePoint;
use base64::Engine as _;
use image::{ImageFormat, Rgb, RgbImage};
use serde::{Deserialize, Serialize};
use std::io::{Cursor, Write};
use std::process::{Command, Stdio};
use std::time::Duration;

const VISION_MODEL_HINTS: &[&str] = &[
    "vision",
    "vl",
    "llava",
    "gemma3",
    "minicpm-v",
    "moondream",
    "bakllava",
    "pixtral",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecognizeResponse {
    pub candidates: Vec<String>,
    pub source_note: Option<String>,
    pub error: Option<String>,
}

/// Renders handwritten strokes with real stylus pressure to a high-contrast PNG in memory.
pub fn strokes_to_png_bytes(strokes: &[Vec<StrokePoint>], width: u32, height: u32) -> Option<Vec<u8>> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut has_any = false;

    for s in strokes {
        for pt in s {
            has_any = true;
            min_x = min_x.min(pt.x);
            min_y = min_y.min(pt.y);
            max_x = max_x.max(pt.x);
            max_y = max_y.max(pt.y);
        }
    }
    if !has_any {
        return None;
    }

    let pad = 24.0;
    let crop_min_x = (min_x - pad).max(0.0);
    let crop_min_y = (min_y - pad).max(0.0);
    let crop_max_x = (max_x + pad).min((width as f64).max(max_x + pad));
    let crop_max_y = (max_y + pad).min((height as f64).max(max_y + pad));

    let img_w = ((crop_max_x - crop_min_x).ceil() as u32).max(80);
    let img_h = ((crop_max_y - crop_min_y).ceil() as u32).max(60);

    let mut img = RgbImage::from_pixel(img_w, img_h, Rgb([255, 255, 255]));
    let black = Rgb([0, 0, 0]);

    for s in strokes {
        if s.is_empty() {
            continue;
        }
        if s.len() == 1 {
            let cx = (s[0].x - crop_min_x).round() as i32;
            let cy = (s[0].y - crop_min_y).round() as i32;
            draw_filled_disk(&mut img, cx, cy, 2, black);
            continue;
        }
        for i in 0..(s.len() - 1) {
            let x0 = s[i].x - crop_min_x;
            let y0 = s[i].y - crop_min_y;
            let x1 = s[i + 1].x - crop_min_x;
            let y1 = s[i + 1].y - crop_min_y;
            let p = s[i].p.clamp(0.0, 1.0);
            let radius = ((1.2 + p * 2.0).round() as i32).max(1);
            draw_thick_line(&mut img, x0, y0, x1, y1, radius, black);
        }
    }

    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png).ok()?;
    Some(buf.into_inner())
}

fn draw_filled_disk(img: &mut RgbImage, cx: i32, cy: i32, radius: i32, color: Rgb<u8>) {
    let w = img.width() as i32;
    let h = img.height() as i32;
    let r2 = radius * radius;
    for dy in -radius..=radius {
        let py = cy + dy;
        if py < 0 || py >= h {
            continue;
        }
        for dx in -radius..=radius {
            if dx * dx + dy * dy <= r2 {
                let px = cx + dx;
                if px >= 0 && px < w {
                    img.put_pixel(px as u32, py as u32, color);
                }
            }
        }
    }
}

fn draw_thick_line(
    img: &mut RgbImage,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    radius: i32,
    color: Rgb<u8>,
) {
    let dist = ((x1 - x0).hypot(y1 - y0)).ceil() as usize;
    let steps = dist.max(1);
    for step in 0..=steps {
        let t = step as f64 / steps as f64;
        let x = (x0 + (x1 - x0) * t).round() as i32;
        let y = (y0 + (y1 - y0) * t).round() as i32;
        draw_filled_disk(img, x, y, radius, color);
    }
}

async fn recognize_online(
    client: &reqwest::Client,
    strokes: &[Vec<StrokePoint>],
    width: u32,
    height: u32,
    lang: &str,
) -> Result<Vec<String>, reqwest::Error> {
    let itc = if lang == "es" {
        "es-t-i0-handwrit"
    } else {
        "en-t-i0-handwrit"
    };
    let url = format!("https://inputtools.google.com/request?itc={itc}&app=demopage");

    let ink: Vec<[Vec<i64>; 3]> = strokes
        .iter()
        .filter(|s| !s.is_empty())
        .map(|s| {
            let xs = s.iter().map(|p| p.x.round() as i64).collect();
            let ys = s.iter().map(|p| p.y.round() as i64).collect();
            let ts = s.iter().map(|p| p.t.round() as i64).collect();
            [xs, ys, ts]
        })
        .collect();

    let payload = serde_json::json!({
        "options": "enable_pre_space",
        "requests": [{
            "writing_guide": {
                "writing_area_width": width.max(100),
                "writing_area_height": height.max(80),
            },
            "ink": ink,
            "language": lang,
        }]
    });

    let resp = client
        .post(url)
        .header("User-Agent", "Mozilla/5.0")
        .timeout(Duration::from_millis(4500))
        .json(&payload)
        .send()
        .await?
        .error_for_status()?;

    let val: serde_json::Value = resp.json().await?;
    let mut candidates = Vec::new();
    if let Some(arr) = val.as_array() {
        if arr.first().and_then(|v| v.as_str()) == Some("SUCCESS") {
            if let Some(cands) = arr
                .get(1)
                .and_then(|v| v.get(0))
                .and_then(|v| v.get(1))
                .and_then(|v| v.as_array())
            {
                for item in cands {
                    if let Some(s) = item.as_str() {
                        candidates.push(s.to_string());
                    }
                }
            }
        }
    }
    Ok(candidates)
}

async fn recognize_offline_ollama(
    client: &reqwest::Client,
    png_bytes: &[u8],
    lang: &str,
) -> Option<Vec<String>> {
    let tags_resp = client
        .get("http://127.0.0.1:11434/api/tags")
        .timeout(Duration::from_millis(800))
        .send()
        .await
        .ok()?;
    let tags: serde_json::Value = tags_resp.json().await.ok()?;
    let vision_model = tags
        .get("models")
        .and_then(|m| m.as_array())?
        .iter()
        .filter_map(|m| m.get("name").and_then(|n| n.as_str()))
        .find(|name| {
            let low = name.to_lowercase();
            VISION_MODEL_HINTS.iter().any(|h| low.contains(h))
        })?
        .to_string();

    let prompt = if lang == "es" {
        "Transcribe únicamente el texto manuscrito de la imagen en español, exactamente como aparece, sin explicaciones ni comillas."
    } else {
        "Transcribe only the handwritten text in this image, without quotes or explanations."
    };

    let b64 = base64::engine::general_purpose::STANDARD.encode(png_bytes);
    let payload = serde_json::json!({
        "model": vision_model,
        "prompt": prompt,
        "images": [b64],
        "stream": false,
    });

    let gen_resp = client
        .post("http://127.0.0.1:11434/api/generate")
        .timeout(Duration::from_secs(15))
        .json(&payload)
        .send()
        .await
        .ok()?;
    let res: serde_json::Value = gen_resp.json().await.ok()?;
    let txt = res.get("response").and_then(|v| v.as_str()).unwrap_or("").trim();
    if txt.is_empty() {
        Some(Vec::new())
    } else {
        Some(vec![txt.to_string()])
    }
}

fn recognize_offline_tesseract(png_bytes: &[u8], lang: &str) -> Option<Vec<String>> {
    let preferred = if lang == "es" { "spa" } else { "eng" };
    let langs = if preferred == "spa" {
        vec!["spa", "eng"]
    } else {
        vec!["eng"]
    };

    for try_lang in langs {
        let mut child = Command::new("tesseract")
            .args(["stdin", "stdout", "-l", try_lang, "--psm", "6"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;

        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(png_bytes);
        }

        if let Ok(output) = child.wait_with_output() {
            if output.status.success() {
                let raw = String::from_utf8_lossy(&output.stdout);
                let clean = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                return if clean.is_empty() {
                    Some(Vec::new())
                } else {
                    Some(vec![clean])
                };
            }
        }
    }
    None
}

pub async fn recognize_strokes(
    strokes: Vec<Vec<StrokePoint>>,
    width: u32,
    height: u32,
    lang: String,
) -> RecognizeResponse {
    if strokes.is_empty() {
        return RecognizeResponse {
            candidates: Vec::new(),
            source_note: None,
            error: None,
        };
    }

    let client = reqwest::Client::new();
    match recognize_online(&client, &strokes, width, height, &lang).await {
        Ok(candidates) => RecognizeResponse {
            candidates,
            source_note: None,
            error: None,
        },
        Err(_) => {
            let Some(png) = strokes_to_png_bytes(&strokes, width, height) else {
                return RecognizeResponse {
                    candidates: Vec::new(),
                    source_note: None,
                    error: Some("Sin conexión".to_string()),
                };
            };

            if let Some(cands) = recognize_offline_ollama(&client, &png, &lang).await {
                return RecognizeResponse {
                    candidates: cands,
                    source_note: Some("Offline (Ollama)".to_string()),
                    error: None,
                };
            }

            let png_clone = png.clone();
            let lang_clone = lang.clone();
            let tess_res =
                tokio::task::spawn_blocking(move || recognize_offline_tesseract(&png_clone, &lang_clone))
                    .await
                    .ok()
                    .flatten();

            if let Some(cands) = tess_res {
                return RecognizeResponse {
                    candidates: cands,
                    source_note: Some("Offline (Tesseract)".to_string()),
                    error: None,
                };
            }

            RecognizeResponse {
                candidates: Vec::new(),
                source_note: None,
                error: Some("Sin conexión (instala Tesseract OCR u Ollama)".to_string()),
            }
        }
    }
}

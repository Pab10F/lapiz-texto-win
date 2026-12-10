use serde::{Deserialize, Serialize};

const PRESERVE_ACRONYMS: &[&str] = &[
    "OK", "PDF", "USB", "IA", "PC", "URL", "API", "SQL", "HTML", "CSS",
    "UI", "UX", "TV", "RAM", "CPU", "GPU", "DNI", "RUT", "PIN", "SIM",
    "WIFI", "HDMI", "LED", "GPS", "VPN", "SSH", "GTK", "GNOME", "WIN",
    "RUST", "IDE",
];

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct StrokePoint {
    pub x: f64,
    pub y: f64,
    pub t: f64,
    pub p: f64,
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric()
}

fn is_sentence_boundary(c: char) -> bool {
    matches!(c, '.' | '?' | '!' | '\n' | '¿' | '¡')
}

/// Converts recognized text to sentence case while preserving common acronyms.
pub fn normalize_sentence_case(chunk: &str, existing_before: &str) -> String {
    if chunk.is_empty() {
        return String::new();
    }

    let stripped_prev = existing_before.trim_end();
    let mut cap_next = stripped_prev
        .chars()
        .last()
        .map(is_sentence_boundary)
        .unwrap_or(true);

    let mut out = String::with_capacity(chunk.len());
    let chars: Vec<char> = chunk.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        if is_word_char(chars[i]) {
            let start = i;
            while i < chars.len() && is_word_char(chars[i]) {
                i += 1;
            }
            let tok: String = chars[start..i].iter().collect();
            let all_upper = tok.chars().any(|c| c.is_alphabetic())
                && tok.chars().filter(|c| c.is_alphabetic()).all(|c| c.is_uppercase());
            let upper_tok = tok.to_uppercase();

            if all_upper && PRESERVE_ACRONYMS.contains(&upper_tok.as_str()) {
                out.push_str(&upper_tok);
            } else {
                let lower = tok.to_lowercase();
                if cap_next {
                    let mut capitalized = false;
                    for ch in lower.chars() {
                        if !capitalized && ch.is_alphabetic() {
                            for up in ch.to_uppercase() {
                                out.push(up);
                            }
                            capitalized = true;
                        } else {
                            out.push(ch);
                        }
                    }
                } else {
                    out.push_str(&lower);
                }
            }
            cap_next = false;
        } else {
            let ch = chars[i];
            out.push(ch);
            if is_sentence_boundary(ch) {
                cap_next = true;
            } else if !ch.is_whitespace() && !matches!(ch, '"' | '\'' | '(' | '[' | '{' | '«' | '—' | '-') {
                cap_next = false;
            }
            i += 1;
        }
    }

    out
}

/// Detects a fast, straight right-to-left swipe (←) on an empty canvas to delete the last word.
pub fn is_swipe_left_delete_gesture(stroke: &[StrokePoint]) -> bool {
    if stroke.len() < 3 {
        return false;
    }

    let first = stroke[0];
    let last = stroke[stroke.len() - 1];
    let dx = last.x - first.x;
    let dt = last.t - first.t;

    if dx > -75.0 || dt > 720.0 {
        return false;
    }

    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut min_x = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;

    for pt in stroke {
        min_y = min_y.min(pt.y);
        max_y = max_y.max(pt.y);
        min_x = min_x.min(pt.x);
        max_x = max_x.max(pt.x);
    }

    let dy_span = max_y - min_y;
    if dy_span > 44.0 || dx.abs() < dy_span * 3.0 {
        return false;
    }

    if (max_x - first.x) > 20.0 || (last.x - min_x) > 20.0 {
        return false;
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentence_case_normalizes_all_caps_and_keeps_acronyms() {
        assert_eq!(
            normalize_sentence_case("HOLA MUNDO EN PDF Y USB", ""),
            "Hola mundo en PDF y USB"
        );
    }

    #[test]
    fn sentence_case_respects_existing_context() {
        assert_eq!(
            normalize_sentence_case("BUENOS DÍAS", "Hola,"),
            "buenos días"
        );
        assert_eq!(
            normalize_sentence_case("CÓMO ESTÁS?", "Hola."),
            "Cómo estás?"
        );
        assert_eq!(
            normalize_sentence_case("QUÉ TAL?", "¿"),
            "Qué tal?"
        );
    }

    #[test]
    fn swipe_left_gesture_detects_fast_horizontal_stroke() {
        let stroke = vec![
            StrokePoint { x: 300.0, y: 100.0, t: 0.0, p: 0.5 },
            StrokePoint { x: 220.0, y: 104.0, t: 80.0, p: 0.5 },
            StrokePoint { x: 140.0, y: 98.0, t: 160.0, p: 0.5 },
        ];
        assert!(is_swipe_left_delete_gesture(&stroke));
    }

    #[test]
    fn swipe_left_gesture_rejects_slow_or_diagonal_stroke() {
        let slow = vec![
            StrokePoint { x: 300.0, y: 100.0, t: 0.0, p: 0.5 },
            StrokePoint { x: 220.0, y: 102.0, t: 400.0, p: 0.5 },
            StrokePoint { x: 140.0, y: 100.0, t: 850.0, p: 0.5 },
        ];
        assert!(!is_swipe_left_delete_gesture(&slow));

        let diagonal = vec![
            StrokePoint { x: 300.0, y: 50.0, t: 0.0, p: 0.5 },
            StrokePoint { x: 220.0, y: 95.0, t: 70.0, p: 0.5 },
            StrokePoint { x: 140.0, y: 140.0, t: 150.0, p: 0.5 },
        ];
        assert!(!is_swipe_left_delete_gesture(&diagonal));
    }
}

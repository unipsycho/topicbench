//! Pretty-print + light syntax highlight for sticky Value / tree JSON payloads.

use crate::ui::icons::{chrome_is_light, CHROME_CAPTION, CHROME_TEXT};
use eframe::egui::{self, Align, Color32, FontId, Layout, TextFormat};
use eframe::epaint::text::{LayoutJob, LayoutSection};
use std::hash::Hash;

/// Keys / structure punctuation on dark chrome.
/// JSON syntax colors — dark set for charcoal palettes, Latte-like ink for light ones.
macro_rules! json_color {
    ($name:ident, $dark:expr, $light:expr) => {
        #[allow(non_snake_case)]
        fn $name() -> Color32 {
            if chrome_is_light() {
                Color32::from_rgb($light.0, $light.1, $light.2)
            } else {
                Color32::from_rgb($dark.0, $dark.1, $dark.2)
            }
        }
    };
}
json_color!(C_KEY, (140, 190, 255), (30, 102, 245));
json_color!(C_STRING, (180, 220, 150), (56, 140, 38));
json_color!(C_NUMBER, (230, 190, 120), (196, 92, 10));
json_color!(C_BOOL, (120, 200, 230), (20, 136, 150));
json_color!(C_NULL, (150, 150, 160), (130, 134, 150));
json_color!(C_PUNCT, (170, 176, 188), (100, 104, 124));
json_color!(C_DEFAULT, (220, 222, 228), (60, 63, 88));
json_color!(SEARCH_HIT_BG, (70, 65, 35), (250, 232, 160));
json_color!(SEARCH_CURRENT_BG, (120, 100, 40), (245, 200, 96));

/// Topic-path gray from active chrome — darker on Latte for contrast.
pub fn topic_path_color() -> Color32 {
    if chrome_is_light() {
        // Caption alone is still soft on Latte cream — prefer body text.
        CHROME_TEXT()
    } else {
        CHROME_CAPTION()
    }
}

/// Topic path typography matching the topic-tree leaf list (mono, normal weight, gray).
pub fn topic_path_text(topic: &str) -> egui::RichText {
    egui::RichText::new(topic).monospace().color(topic_path_color())
}

/// True when text looks like an intended JSON object/array (starts with `{` or `[`).
pub fn looks_like_json(payload: &str) -> bool {
    let t = payload.trim();
    t.starts_with('{') || t.starts_with('[')
}

/// True when `payload` parses as any JSON value (object, array, or scalar).
pub fn is_valid_json(payload: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(payload.trim()).is_ok()
}

/// Intended JSON object/array that is currently invalid — warn / block publish.
pub fn json_edit_invalid(payload: &str) -> bool {
    looks_like_json(payload) && !is_valid_json(payload)
}

/// If `payload` is a JSON object or array, return pretty-printed text.
pub fn try_pretty_json(payload: &str) -> Option<String> {
    let t = payload.trim();
    if !(t.starts_with('{') || t.starts_with('[')) {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(t).ok()?;
    if !value.is_object() && !value.is_array() {
        return None;
    }
    serde_json::to_string_pretty(&value).ok()
}

/// One-line preview for dense tree rows (newlines → spaces, truncated at char bounds).
pub fn preview_line(payload: &str, max_chars: usize) -> String {
    let src = try_pretty_json(payload).unwrap_or_else(|| payload.to_string());
    let flat: String = src
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    truncate_chars(&flat, max_chars)
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    // ASCII "..." only — never mid-codepoint (Label::truncate + LayoutJob panics).
    let trunc: String = s.chars().take(max_chars.saturating_sub(3)).collect();
    format!("{trunc}...")
}

/// `topic = {…}` LayoutJob: gray topic name, syntax colors on the payload side.
pub fn row_preview_job(label: &str, payload: &str, max_json_chars: usize, font_size: f32) -> LayoutJob {
    let font = FontId::monospace(font_size);
    let json = preview_line(payload, max_json_chars);
    let prefix = format!("{label} = ");
    let text = format!("{prefix}{json}");
    let mut job = LayoutJob {
        text: text.clone(),
        break_on_newline: false,
        halign: Align::LEFT,
        ..Default::default()
    };
    // Topic segment in chrome gray so highlighted payload stands out.
    push(&mut job, 0, prefix.len(), topic_path_color(), font.clone());
    highlight_range(&mut job, &text, prefix.len(), text.len(), &font);
    job
}

/// Payload-only LayoutJob (syntax highlight) for tree rows when copy sits at `topic =`.
pub fn payload_preview_job(payload: &str, max_chars: usize, font_size: f32) -> LayoutJob {
    let font = FontId::monospace(font_size);
    let text = preview_line(payload, max_chars);
    let mut job = LayoutJob {
        text: text.clone(),
        break_on_newline: false,
        halign: Align::LEFT,
        ..Default::default()
    };
    highlight_range(&mut job, &text, 0, text.len(), &font);
    job
}

/// Draw pretty JSON left-aligned with syntax colors. `id_salt` must be unique per row.
/// `max_height`: `None` fills available height (Payload panel); sticky cards pass a cap.
pub fn draw_pretty(ui: &mut egui::Ui, pretty: &str, id_salt: impl Hash + std::fmt::Debug, max_height: Option<f32>) {
    let font_size = egui::TextStyle::Monospace.resolve(ui.style()).size;
    let height = max_height.unwrap_or_else(|| ui.available_height().max(80.0));
    ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
        ui.label(egui::RichText::new("JSON").small().weak());
        egui::ScrollArea::vertical()
            .id_salt(id_salt)
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_max_width(ui.available_width());
                ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                    let job = highlight_job(pretty, font_size);
                    ui.add(
                        egui::Label::new(job)
                            .wrap()
                            .selectable(true)
                            .halign(Align::LEFT),
                    );
                });
            });
    });
}

/// Hover UI with its own ScrollArea (sticky/tooltips that aren't inside another SA).
#[allow(dead_code)]
pub fn hover_payload(ui: &mut egui::Ui, payload: &str, id_salt: impl Hash + std::fmt::Debug) {
    if let Some(pretty) = try_pretty_json(payload) {
        draw_pretty(ui, &pretty, id_salt, Some(220.0));
    } else {
        hover_payload_body(ui, payload);
    }
}

/// Payload body for an outer ScrollArea (no nested scroll — used by tree hover popup).
pub fn hover_payload_body(ui: &mut egui::Ui, payload: &str) {
    if let Some(pretty) = try_pretty_json(payload) {
        let font_size = egui::TextStyle::Monospace.resolve(ui.style()).size;
        ui.label(egui::RichText::new("JSON").small().weak());
        ui.set_max_width(ui.available_width());
        let job = highlight_job(&pretty, font_size);
        ui.add(
            egui::Label::new(job)
                .wrap()
                .selectable(true)
                .halign(Align::LEFT),
        );
    } else {
        ui.label(egui::RichText::new(payload).monospace());
    }
}

/// Tokenize JSON text into a colored left-aligned `LayoutJob` (Publish editor / Value).
pub fn highlight_job(src: &str, font_size: f32) -> LayoutJob {
    let font = FontId::monospace(font_size);
    let mut job = LayoutJob {
        text: src.to_string(),
        break_on_newline: true,
        halign: Align::LEFT,
        ..Default::default()
    };
    highlight_range(&mut job, src, 0, src.len(), &font);
    job
}

/// Plain monospace `LayoutJob` for non-JSON Publish payloads.
pub fn plain_mono_job(src: &str, font_size: f32) -> LayoutJob {
    let font = FontId::monospace(font_size);
    let mut job = LayoutJob {
        text: src.to_string(),
        break_on_newline: true,
        halign: Align::LEFT,
        ..Default::default()
    };
    push(&mut job, 0, src.len(), C_DEFAULT(), font);
    job
}

/// Highlight `text[from..to]` (byte range) into an existing job (JSON tokenizer).
fn highlight_range(job: &mut LayoutJob, text: &str, from: usize, to: usize, font: &FontId) {
    let bytes = text.as_bytes();
    let to = to.min(bytes.len());
    let mut i = from.min(to);
    while i < to {
        let start = i;
        let b = bytes[i];

        if b.is_ascii_whitespace() {
            while i < to && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            push(job, start, i, C_DEFAULT(), font.clone());
            continue;
        }

        // String (key if followed by ':')
        if b == b'"' {
            i += 1;
            while i < to {
                if bytes[i] == b'\\' && i + 1 < to {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            let mut j = i;
            while j < to && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            let color = if j < to && bytes[j] == b':' {
                C_KEY()
            } else {
                C_STRING()
            };
            push(job, start, i, color, font.clone());
            continue;
        }

        if matches!(b, b'{' | b'}' | b'[' | b']' | b':' | b',') {
            i += 1;
            push(job, start, i, C_PUNCT(), font.clone());
            continue;
        }

        if b == b'-' || b.is_ascii_digit() {
            i += 1;
            while i < to
                && (bytes[i].is_ascii_digit()
                    || matches!(bytes[i], b'.' | b'e' | b'E' | b'+' | b'-'))
            {
                i += 1;
            }
            push(job, start, i, C_NUMBER(), font.clone());
            continue;
        }

        if b.is_ascii_alphabetic() {
            while i < to && bytes[i].is_ascii_alphabetic() {
                i += 1;
            }
            let word = &text[start..i];
            let color = match word {
                "true" | "false" => C_BOOL(),
                "null" => C_NULL(),
                _ => C_DEFAULT(),
            };
            push(job, start, i, color, font.clone());
            continue;
        }

        i += 1;
        push(job, start, i, C_DEFAULT(), font.clone());
    }
}

fn push(job: &mut LayoutJob, start: usize, end: usize, color: Color32, font: FontId) {
    push_bg(job, start, end, color, font, Color32::TRANSPARENT);
}

fn push_bg(
    job: &mut LayoutJob,
    start: usize,
    end: usize,
    color: Color32,
    font: FontId,
    background: Color32,
) {
    if start >= end {
        return;
    }
    job.sections.push(LayoutSection {
        leading_space: 0.0,
        byte_range: egui::text::ByteIndex(start)..egui::text::ByteIndex(end),
        wrap_indent: 0.0,
        format: TextFormat {
            font_id: font,
            color,
            background,
            valign: Align::Center,
            ..Default::default()
        },
    });
}

/// Soft / strong search span backgrounds (Payload find).

/// One pretty-JSON / Value line with optional change + search backgrounds.
/// Ranges are byte offsets relative to `line`. Search wins over change highlight.
pub fn line_job_with_search(
    line: &str,
    font_size: f32,
    hits: &[(usize, usize)],
    current: Option<(usize, usize)>,
    change_hits: &[(usize, usize)],
    change_bg: Color32,
) -> LayoutJob {
    let font = FontId::monospace(font_size);
    let mut base = LayoutJob {
        text: line.to_string(),
        break_on_newline: false,
        halign: Align::LEFT,
        ..Default::default()
    };
    highlight_range(&mut base, line, 0, line.len(), &font);
    apply_span_backgrounds(&mut base, line.len(), hits, current, change_hits, change_bg);
    base
}

/// Plain monospace line with change + search backgrounds (non-JSON Value).
pub fn plain_line_job_with_search(
    line: &str,
    font_size: f32,
    hits: &[(usize, usize)],
    current: Option<(usize, usize)>,
    change_hits: &[(usize, usize)],
    change_bg: Color32,
) -> LayoutJob {
    let font = FontId::monospace(font_size);
    let mut job = LayoutJob {
        text: line.to_string(),
        break_on_newline: false,
        halign: Align::LEFT,
        ..Default::default()
    };
    push(&mut job, 0, line.len(), C_DEFAULT(), font);
    apply_span_backgrounds(&mut job, line.len(), hits, current, change_hits, change_bg);
    job
}

/// Split colored sections so change / search spans get backgrounds.
fn apply_span_backgrounds(
    job: &mut LayoutJob,
    len: usize,
    hits: &[(usize, usize)],
    current: Option<(usize, usize)>,
    change_hits: &[(usize, usize)],
    change_bg: Color32,
) {
    if (hits.is_empty() && change_hits.is_empty()) || job.sections.is_empty() {
        return;
    }
    let old = std::mem::take(&mut job.sections);
    for sec in old {
        let cursor = sec.byte_range.start.0;
        let end = sec.byte_range.end.0.min(len);
        // Collect cut points inside this section from hit edges.
        let mut cuts = vec![cursor, end];
        for &(hs, he) in hits.iter().chain(change_hits.iter()) {
            if he <= cursor || hs >= end {
                continue;
            }
            cuts.push(hs.max(cursor));
            cuts.push(he.min(end));
        }
        cuts.sort_unstable();
        cuts.dedup();
        for w in cuts.windows(2) {
            let a = w[0];
            let b = w[1];
            if a >= b {
                continue;
            }
            let mut fmt = sec.format.clone();
            if current.is_some_and(|(cs, ce)| a < ce && b > cs) {
                fmt.background = SEARCH_CURRENT_BG();
            } else if hits.iter().any(|&(hs, he)| a < he && b > hs) {
                fmt.background = SEARCH_HIT_BG();
            } else if change_bg.a() > 0
                && change_hits.iter().any(|&(hs, he)| a < he && b > hs)
            {
                fmt.background = change_bg;
            }
            job.sections.push(LayoutSection {
                leading_space: 0.0,
                byte_range: egui::text::ByteIndex(a)..egui::text::ByteIndex(b),
                wrap_indent: 0.0,
                format: fmt,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_object_indented() {
        let p = try_pretty_json(r#"{"a":{"b":1},"c":true}"#).unwrap();
        assert!(p.contains('\n'));
        assert!(p.contains("  \"a\""));
        assert!(p.contains("    \"b\""));
    }

    #[test]
    fn reject_plain_text() {
        assert!(try_pretty_json("hello").is_none());
        assert!(try_pretty_json("42").is_none());
    }

    #[test]
    fn json_edit_invalid_detects_broken_object() {
        assert!(!json_edit_invalid("hello"));
        assert!(!json_edit_invalid(r#"{"ok":true}"#));
        assert!(json_edit_invalid(r#"{"ok":"#));
        assert!(looks_like_json("  [1,2 "));
        assert!(!is_valid_json("  [1,2 "));
    }

    #[test]
    fn highlight_covers_all_bytes() {
        let src = "{\n  \"ok\": true,\n  \"n\": 2.5\n}";
        let job = highlight_job(src, 12.0);
        let covered: usize = job.sections.iter().map(|s| (s.byte_range.end.0 - s.byte_range.start.0)).sum();
        assert_eq!(covered, src.len());
        assert_eq!(job.halign, Align::LEFT);
    }

    #[test]
    fn preview_flattens() {
        let p = preview_line(r#"{"a":1}"#, 80);
        assert!(!p.contains('\n'));
        assert!(p.contains("\"a\""));
    }

    #[test]
    fn row_preview_job_covers_bytes() {
        let job = row_preview_job("definition", r#"{"a":1,"b":"x"}"#, 80, 12.0);
        let covered: usize = job.sections.iter().map(|s| (s.byte_range.end.0 - s.byte_range.start.0)).sum();
        assert_eq!(covered, job.text.len());
        assert!(job.text.starts_with("definition = "));
        assert_eq!(job.sections[0].format.color, topic_path_color());
    }

    #[test]
    fn payload_preview_job_covers_bytes() {
        let job = payload_preview_job(r#"{"a":1}"#, 80, 12.0);
        let covered: usize = job.sections.iter().map(|s| (s.byte_range.end.0 - s.byte_range.start.0)).sum();
        assert_eq!(covered, job.text.len());
        assert!(!job.text.contains('='));
    }
}

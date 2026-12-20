//! Small Markdown renderer for the embedded legal pages, credits and licence
//! texts. It intentionally supports only the constructs those files use:
//! headings, paragraphs, bullet/numbered lists, code fences, simple tables,
//! inline emphasis and links. No HTML is interpreted.

use egui::{FontId, RichText};

use crate::assets::fonts;
use crate::theme::Theme;

/// Render Markdown-formatted legal or credits text.
pub fn render(ui: &mut egui::Ui, theme: &Theme, text: &str) {
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0usize;
    let mut in_code = false;
    let mut code_buf = String::new();

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();

        if trimmed.starts_with("```") {
            if in_code {
                if !code_buf.trim().is_empty() {
                    ui.label(
                        RichText::new(code_buf.trim_end())
                            .font(fonts::mono(10.5))
                            .color(theme.text_dim.c()),
                    );
                    ui.add_space(4.0);
                }
                code_buf.clear();
                in_code = false;
            } else {
                in_code = true;
            }
            i += 1;
            continue;
        }
        if in_code {
            code_buf.push_str(line);
            code_buf.push('\n');
            i += 1;
            continue;
        }

        if trimmed.is_empty() {
            ui.add_space(5.0);
            i += 1;
            continue;
        }

        if let Some(heading) = trimmed.strip_prefix("### ") {
            ui.add_space(5.0);
            ui.label(
                RichText::new(simplify_inline(heading))
                    .font(fonts::heading(13.0))
                    .color(theme.text.c()),
            );
            ui.add_space(2.0);
            i += 1;
            continue;
        }
        if let Some(heading) = trimmed.strip_prefix("## ") {
            ui.add_space(8.0);
            ui.label(
                RichText::new(simplify_inline(heading))
                    .font(fonts::heading(15.5))
                    .color(theme.text.c()),
            );
            ui.add_space(3.0);
            i += 1;
            continue;
        }
        if let Some(heading) = trimmed.strip_prefix("# ") {
            ui.add_space(4.0);
            ui.label(
                RichText::new(simplify_inline(heading))
                    .font(fonts::heading(20.0))
                    .color(theme.text.c()),
            );
            ui.add_space(6.0);
            i += 1;
            continue;
        }

        // Simple GFM-style tables: render rows as wrapped text with cell
        // separators rather than a rigid grid that cannot fit narrow panels.
        if trimmed.starts_with('|') && trimmed.ends_with('|') {
            let rows = table_rows(&lines, &mut i);
            for (row_index, cells) in rows.iter().enumerate() {
                let joined = cells.join("  ·  ");
                let mut rich = RichText::new(simplify_inline(&joined))
                    .font(FontId::proportional(11.0))
                    .color(if row_index == 0 {
                        theme.text.c()
                    } else {
                        theme.text_dim.c()
                    });
                if row_index == 0 {
                    rich = rich.font(fonts::heading(11.0));
                }
                ui.label(rich);
                ui.add_space(2.0);
            }
            ui.add_space(4.0);
            continue;
        }

        if trimmed == "---" || trimmed == "***" {
            ui.add_space(3.0);
            crate::ui::widgets::divider(ui, theme);
            ui.add_space(3.0);
            i += 1;
            continue;
        }

        if let Some(item) = list_item(trimmed) {
            let indent = line.len() - line.trim_start().len();
            ui.horizontal_wrapped(|ui| {
                ui.add_space((indent as f32 * 2.0) + 4.0);
                ui.label(
                    RichText::new(format!("{item} {}", simplify_inline(list_text(trimmed))))
                        .font(FontId::proportional(11.5))
                        .color(theme.text_dim.c()),
                );
            });
            ui.add_space(2.0);
            i += 1;
            continue;
        }

        if let Some(quote) = trimmed.strip_prefix("> ") {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(10.0);
                ui.label(
                    RichText::new(simplify_inline(quote))
                        .font(FontId::proportional(11.5))
                        .italics()
                        .color(theme.text_dim.c()),
                );
            });
            ui.add_space(3.0);
            i += 1;
            continue;
        }

        // Paragraph: join wrapped source lines until a blank line or another
        // block construct begins.
        let mut paragraph = String::new();
        while i < lines.len() {
            let raw = lines[i];
            let t = raw.trim();
            if t.is_empty()
                || t.starts_with('#')
                || t.starts_with("```")
                || t == "---"
                || t == "***"
                || t.starts_with("> ")
                || t.starts_with('|')
                || list_item(t).is_some()
            {
                break;
            }
            if !paragraph.is_empty() {
                paragraph.push(' ');
            }
            paragraph.push_str(t);
            i += 1;
        }
        ui.label(
            RichText::new(simplify_inline(&paragraph))
                .font(FontId::proportional(11.5))
                .color(theme.text_dim.c()),
        );
        ui.add_space(3.0);
    }
}

/// Render a licence or notice verbatim in monospace, preserving line breaks.
pub fn render_plain(ui: &mut egui::Ui, theme: &Theme, text: &str) {
    ui.label(
        RichText::new(text.trim_end())
            .font(fonts::mono(10.0))
            .color(theme.text_dim.c()),
    );
}

fn table_rows<'a>(lines: &[&'a str], i: &mut usize) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    while *i < lines.len() {
        let trimmed = lines[*i].trim();
        if !(trimmed.starts_with('|') && trimmed.ends_with('|')) {
            break;
        }
        let inner = &trimmed[1..trimmed.len() - 1];
        let cells: Vec<String> = inner.split('|').map(|c| c.trim().to_string()).collect();
        let separator = !cells.is_empty()
            && cells
                .iter()
                .all(|c| !c.is_empty() && c.chars().all(|ch| ch == '-' || ch == ':' || ch == ' '));
        if !separator {
            rows.push(cells);
        }
        *i += 1;
    }
    rows
}

fn list_item(trimmed: &str) -> Option<&'static str> {
    if trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ") {
        return Some("•");
    }
    let mut chars = trimmed.chars().peekable();
    let mut digits = 0;
    while chars.peek().is_some_and(|c| c.is_ascii_digit()) {
        chars.next();
        digits += 1;
    }
    if digits > 0 && chars.next() == Some('.') && chars.next() == Some(' ') {
        return Some("•");
    }
    None
}

fn list_text(trimmed: &str) -> &str {
    if let Some(rest) = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("+ "))
    {
        return rest;
    }
    let mut idx = 0;
    for (pos, ch) in trimmed.char_indices() {
        if ch.is_ascii_digit() {
            idx = pos + ch.len_utf8();
        } else {
            break;
        }
    }
    trimmed[idx..].trim_start_matches('.').trim_start()
}

/// Convert the small inline Markdown subset into readable plain text.
pub fn simplify_inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    let mut bold = false;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '*' && i + 1 < chars.len() && chars[i + 1] == '*' {
            bold = !bold;
            i += 2;
            continue;
        }
        if ch == '`' {
            i += 1;
            continue;
        }
        if ch == '<'
            && let Some(end) = chars[i + 1..].iter().position(|&c| c == '>')
        {
            let inner: String = chars[i + 1..i + 1 + end].iter().collect();
            if inner.starts_with("http://")
                || inner.starts_with("https://")
                || inner.starts_with("mailto:")
            {
                out.push_str(&inner);
                i += end + 2;
                continue;
            }
        }
        if ch == '['
            && let Some(close) = chars[i + 1..].iter().position(|&c| c == ']')
        {
            let close_idx = i + 1 + close;
            if close_idx + 1 < chars.len() && chars[close_idx + 1] == '(' {
                if let Some(paren) = chars[close_idx + 2..].iter().position(|&c| c == ')') {
                    let label: String = chars[i + 1..close_idx].iter().collect();
                    let url: String = chars[close_idx + 2..close_idx + 2 + paren].iter().collect();
                    let label_clean = simplify_inline(&label);
                    out.push_str(&label_clean);
                    let absolute = url.starts_with("http://") || url.starts_with("https://");
                    if absolute && !label_clean.contains(&url) {
                        out.push_str(" (");
                        out.push_str(&url);
                        out.push(')');
                    }
                    i = close_idx + 2 + paren + 1;
                    continue;
                }
            }
        }
        let _ = bold;
        out.push(ch);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_links_become_readable_text() {
        assert_eq!(
            simplify_inline("see [LICENSE](../LICENSE) and **now**"),
            "see LICENSE and now"
        );
        assert_eq!(
            simplify_inline("visit <https://example.com> or [site](https://example.com)"),
            "visit https://example.com or site (https://example.com)"
        );
        assert_eq!(simplify_inline("`code` here"), "code here");
    }

    #[test]
    fn list_items_are_detected() {
        assert_eq!(list_item("- item"), Some("•"));
        assert_eq!(list_item("1. item"), Some("•"));
        assert_eq!(list_text("12. hello"), "hello");
        assert_eq!(list_text("- hello"), "hello");
        assert_eq!(list_item("not a list"), None);
    }
}

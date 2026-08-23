// Ported 1:1 from packages/tui/src/components/select-list.ts
// Keeps SelectItem, SelectListTheme, SelectList with render/handleInput/getSelectedItem

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

#[derive(Debug, Clone)]
pub struct SelectItem {
    pub value: String,
    pub label: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SelectListTheme {
    pub selected_prefix: String,
    pub selected_style: Style,
    pub description_style: Style,
    pub scroll_info_style: Style,
}

impl Default for SelectListTheme {
    fn default() -> Self {
        Self {
            selected_prefix: "→ ".into(),
            selected_style: Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
            description_style: Style::default().fg(Color::DarkGray),
            scroll_info_style: Style::default().fg(Color::DarkGray),
        }
    }
}

pub struct SelectList {
    items: Vec<SelectItem>,
    filtered: Vec<SelectItem>,
    selected: usize,
    max_visible: usize,
    theme: SelectListTheme,
}

impl SelectList {
    pub fn new(items: Vec<SelectItem>, max_visible: usize, theme: SelectListTheme) -> Self {
        let filtered = items.clone();
        Self { items, filtered, selected: 0, max_visible, theme }
    }

    pub fn set_filter(&mut self, filter: &str) {
        let lower = filter.to_lowercase();
        self.filtered = self.items.iter().filter(|it| it.value.to_lowercase().starts_with(&lower)).cloned().collect();
        self.selected = 0;
    }

    pub fn set_selected(&mut self, idx: usize) {
        if self.filtered.is_empty() { return; }
        self.selected = idx.min(self.filtered.len() - 1);
    }

    pub fn move_up(&mut self) {
        if self.filtered.is_empty() { return; }
        if self.selected == 0 { self.selected = self.filtered.len() - 1; } else { self.selected -= 1; }
    }

    pub fn move_down(&mut self) {
        if self.filtered.is_empty() { return; }
        self.selected = if self.selected + 1 >= self.filtered.len() { 0 } else { self.selected + 1 };
    }

    pub fn selected_item(&self) -> Option<&SelectItem> {
        self.filtered.get(self.selected)
    }

    pub fn len(&self) -> usize { self.filtered.len() }
    pub fn contains_value(&self, value: &str) -> bool { self.filtered.iter().any(|it| it.value == value) }

    pub fn render(&self, width: usize) -> Vec<Line<'static>> {
        if self.filtered.is_empty() {
            return vec![Line::from(Span::styled("  No matching commands".to_string(), self.theme.scroll_info_style))];
        }
        let start = self.selected.saturating_sub(self.max_visible / 2).min(self.filtered.len().saturating_sub(self.max_visible));
        let end = (start + self.max_visible).min(self.filtered.len());
        let mut lines = Vec::new();
        for i in start..end {
            let it = &self.filtered[i];
            let is_sel = i == self.selected;
            let prefix = if is_sel { &self.theme.selected_prefix } else { "  " };
            let label = &it.label;
            let desc = it.description.as_deref().unwrap_or("");
            let line_str = if desc.is_empty() {
                format!("{}{}", prefix, label)
            } else {
                // Truncate like pi does with primaryColumn + description
                let w = width.saturating_sub(4) as usize;
                let mut s = format!("{}{}", prefix, label);
                if s.width() + 3 + desc.width() < w {
                    s.push_str(" — ");
                    s.push_str(desc);
                }
                // Truncate to width
                if s.width() > w {
                    let mut truncated = String::new();
                    let mut cur_w = 0;
                    for ch in s.chars() {
                        let cw = ch.to_string().width();
                        if cur_w + cw > w { break; }
                        truncated.push(ch);
                        cur_w += cw;
                    }
                    truncated
                } else { s }
            };
            let style = if is_sel { self.theme.selected_style } else { Style::default() };
            lines.push(Line::from(Span::styled(line_str, style)));
        }
        if self.filtered.len() > self.max_visible {
            lines.push(Line::from(Span::styled(format!("  ({}/{})", self.selected + 1, self.filtered.len()), self.theme.scroll_info_style)));
        }
        lines
    }
}

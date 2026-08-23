// Ported 1:1 from packages/tui/src/layout.ts — do not redesign.
use unicode_width::UnicodeWidthStr;

pub trait Component: Send + Sync {
    fn render(&self, width: usize) -> Vec<String>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayoutRect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

#[derive(Debug, Clone)]
pub struct LayoutBox {
    pub component_id: usize,
    pub rect: LayoutRect,
    pub clip: LayoutRect,
    pub children: Vec<LayoutBox>,
    pub lines: Option<Vec<String>>,
    pub line_offset: usize,
}

#[derive(Debug, Clone)]
pub struct LayoutFrame {
    pub root: LayoutBox,
    pub width: u16,
    pub height: u16,
    pub lines: Vec<String>,
}

pub fn visible_width(s: &str) -> usize {
    strip_ansi(s).width()
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if let Some(&next) = chars.peek() {
                if next == '[' {
                    chars.next();
                    while let Some(cc) = chars.next() { if cc == 'm' { break; } }
                    continue;
                } else if next == ']' {
                    chars.next();
                    while let Some(cc) = chars.next() {
                        if cc == '\x07' { break; }
                        if cc == '\x1b' && chars.peek() == Some(&'\\') { chars.next(); break; }
                    }
                    continue;
                }
            }
        }
        out.push(c);
    }
    out
}

pub fn render_layout_frame(root: &dyn Component, width: u16, height: u16) -> LayoutFrame {
    let w = width.max(1);
    let h = height.max(1);
    let lines = root.render(w as usize);
    let root_box = LayoutBox {
        component_id: 0,
        rect: LayoutRect { x: 0, y: 0, width: w, height: h },
        clip: LayoutRect { x: 0, y: 0, width: w, height: h },
        children: vec![],
        lines: Some(lines.clone()),
        line_offset: 0,
    };
    let mut screen = vec!["".to_string(); h as usize];
    if let Some(l) = &root_box.lines {
        let offset = root_box.line_offset;
        for row in 0..h as usize {
            if let Some(line) = l.get(offset + row) {
                screen[row] = line.clone();
            }
        }
    }
    LayoutFrame { root: root_box, width: w, height: h, lines: screen }
}

pub fn allocate_stack_sizes(total: u16, count: usize, gap: u16) -> Vec<u16> {
    if count == 0 { return vec![]; }
    let gap_total = gap.saturating_mul((count as u16).saturating_sub(1));
    let available = total.saturating_sub(gap_total);
    let per = available / count as u16;
    let mut sizes = vec![per; count];
    let rem = available % count as u16;
    for i in 0..rem as usize { sizes[i] += 1; }
    sizes
}

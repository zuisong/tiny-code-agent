#[derive(Debug, Default)]
pub struct SelectList {
    items: Vec<String>,
    selected: usize,
}

#[derive(Debug, Clone)]
pub struct SelectItem { pub label: String }
#[derive(Debug, Clone)]
pub struct SelectListTheme;

impl SelectList {
    pub fn new(items: Vec<String>) -> Self {
        Self { items, selected: 0 }
    }

    pub fn selected(&self) -> Option<&str> {
        self.items.get(self.selected).map(|s| s.as_str())
    }

    pub fn next(&mut self) {
        if !self.items.is_empty() {
            self.selected = (self.selected + 1) % self.items.len();
        }
    }

    pub fn previous(&mut self) {
        if !self.items.is_empty() {
            if self.selected == 0 {
                self.selected = self.items.len() - 1;
            } else {
                self.selected -= 1;
            }
        }
    }
}

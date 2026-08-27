#[derive(Debug, Default)]
pub struct Editor {
    content: String,
    cursor: usize,
}

impl Editor {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, s: &str) {
        self.content.insert_str(self.cursor, s);
        self.cursor += s.len();
    }

    pub fn content(&self) -> &str {
        &self.content
    }
}

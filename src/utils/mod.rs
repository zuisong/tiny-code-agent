//! General utility functions

pub mod path;
pub mod text;

// Re-export commonly used utilities
pub use path::{normalize_path, safe_path};
pub use text::{truncate_bytes, truncate_chars, truncate_lines};

//! General utility functions

pub mod path;
pub mod text;

// Re-export commonly used utilities
pub use path::{safe_path, normalize_path};
pub use text::{truncate_lines, truncate_bytes, truncate_chars};
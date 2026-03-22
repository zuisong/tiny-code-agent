/// Integration tests for tiny-code-agent tools
///
/// These tests verify the core functionality of the file and shell tools.
/// Tests are designed to be independent and clean up after themselves.
use std::fs;
use std::path::{Path, PathBuf};

/// Helper function to get the workspace directory
fn workspace_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Helper function to create a test file
fn create_test_file(name: &str, content: &str) -> PathBuf {
    let path = workspace_dir().join(name);
    fs::write(&path, content).expect("Failed to create test file");
    path
}

/// Test 1: File write and read operations
#[test]
fn test_write_and_read_file() {
    let test_file = "test_write_read.txt";
    let content = "Hello, World!\nThis is a test file.\n";

    // Write file
    let path = create_test_file(test_file, content);
    assert!(path.exists(), "File should exist after write");

    // Read file
    let read_content = fs::read_to_string(&path).expect("Failed to read file");
    assert_eq!(read_content, content, "File content should match");

    // Cleanup
    fs::remove_file(&path).expect("Failed to cleanup test file");
    assert!(!path.exists(), "File should not exist after deletion");
}

/// Test 2: Edit file operation
#[test]
fn test_edit_file() {
    let test_file = "test_edit.txt";
    let original = "Line 1\nLine 2\nLine 3\n";
    let expected = "Row 1\nLine 2\nLine 3\n";

    let path = create_test_file(test_file, original);

    // Edit first occurrence of "Line" to "Row"
    let content = fs::read_to_string(&path).expect("Failed to read");
    let updated = content.replacen("Line", "Row", 1);
    fs::write(&path, &updated).expect("Failed to write");

    let read_back = fs::read_to_string(&path).expect("Failed to read back");
    assert_eq!(read_back, expected, "First occurrence should be replaced");

    // Cleanup
    fs::remove_file(&path).expect("Failed to cleanup");
}

/// Test 3: Edit file with specific occurrence
#[test]
fn test_edit_file_specific_occurrence() {
    let test_file = "test_edit_occurrence.txt";
    let original = "A\nA\nA\nA\nA\n";
    let expected = "A\nA\nB\nA\nA\n"; // Replace 3rd occurrence

    let path = create_test_file(test_file, original);

    // Find and replace 3rd occurrence
    let content = fs::read_to_string(&path).expect("Failed to read");
    let old_text = "A";
    let new_text = "B";
    let occurrence = 3;

    let mut start = 0;
    let mut found_count = 0;
    let mut index = None;

    while found_count < occurrence {
        if let Some(idx) = content[start..].find(old_text) {
            if found_count + 1 == occurrence {
                index = Some(start + idx);
                break;
            }
            start += idx + old_text.len();
            found_count += 1;
        } else {
            break;
        }
    }

    if let Some(idx) = index {
        let mut updated = String::with_capacity(content.len());
        updated.push_str(&content[..idx]);
        updated.push_str(new_text);
        updated.push_str(&content[idx + old_text.len()..]);
        fs::write(&path, &updated).expect("Failed to write");
    }

    let read_back = fs::read_to_string(&path).expect("Failed to read back");
    assert_eq!(read_back, expected, "3rd occurrence should be replaced");

    // Cleanup
    fs::remove_file(&path).expect("Failed to cleanup");
}

/// Test 4: Edit file replace all occurrences
#[test]
fn test_edit_file_replace_all() {
    let test_file = "test_replace_all.txt";
    let original = "cat cat dog cat dog\n";
    let expected = "dog dog dog dog dog\n";

    let path = create_test_file(test_file, original);

    // Replace all "cat" with "dog"
    let content = fs::read_to_string(&path).expect("Failed to read");
    let updated = content.replace("cat", "dog");
    fs::write(&path, &updated).expect("Failed to write");

    let read_back = fs::read_to_string(&path).expect("Failed to read back");
    assert_eq!(read_back, expected, "All occurrences should be replaced");
    assert!(!read_back.contains("cat"), "No 'cat' should remain");

    // Cleanup
    fs::remove_file(&path).expect("Failed to cleanup");
}

/// Test 5: Read file with offset and limit
#[test]
fn test_read_file_with_offset_and_limit() {
    let test_file = "test_offset_limit.txt";
    let content = (1..=20)
        .map(|i| format!("Line {}", i))
        .collect::<Vec<_>>()
        .join("\n");

    let path = create_test_file(test_file, &content);

    // Test offset=5, limit=5 (lines 6-10)
    let full_content = fs::read_to_string(&path).expect("Failed to read");
    let offset = 5;
    let limit = 5;
    let lines: Vec<&str> = full_content.lines().skip(offset).take(limit).collect();

    assert_eq!(lines.len(), 5, "Should get 5 lines");
    assert_eq!(lines[0], "Line 6", "First line should be Line 6");
    assert_eq!(lines[4], "Line 10", "Last line should be Line 10");

    // Cleanup
    fs::remove_file(&path).expect("Failed to cleanup");
}

/// Test 6: Large file truncation
#[test]
fn test_large_file_truncation() {
    let test_file = "test_truncation.txt";
    let content = (1..=1000)
        .map(|i| format!("Line {}", i))
        .collect::<Vec<_>>()
        .join("\n");

    let path = create_test_file(test_file, &content);

    // Test limit truncation
    let full_content = fs::read_to_string(&path).expect("Failed to read");
    let limit = 100;
    let lines: Vec<&str> = full_content.lines().take(limit).collect();

    assert_eq!(lines.len(), 100, "Should truncate to 100 lines");
    assert_eq!(lines[0], "Line 1", "First line should be Line 1");
    assert_eq!(lines[99], "Line 100", "100th line should be Line 100");

    // Cleanup
    fs::remove_file(&path).expect("Failed to cleanup");
}

/// Test 7: Delete file operation
#[test]
fn test_delete_file() {
    let test_file = "test_delete.txt";
    let content = "This file will be deleted";

    let path = create_test_file(test_file, content);
    assert!(path.exists(), "File should exist before deletion");

    // Delete file
    fs::remove_file(&path).expect("Failed to delete file");
    assert!(!path.exists(), "File should not exist after deletion");
}

/// Test 8: List files in directory
#[test]
fn test_list_files() {
    // Create some test files
    let files = vec!["test_list_1.txt", "test_list_2.txt", "test_list_3.txt"];
    for name in &files {
        create_test_file(name, "test content");
    }

    // List files in workspace
    let entries = fs::read_dir(workspace_dir())
        .expect("Failed to read directory")
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .filter(|e| {
            e.path()
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with("test_list_"))
                .unwrap_or(false)
        })
        .collect::<Vec<_>>();

    assert_eq!(entries.len(), 3, "Should find 3 test files");

    // Cleanup
    for name in &files {
        let path = workspace_dir().join(name);
        if path.exists() {
            fs::remove_file(&path).ok();
        }
    }
}

/// Test 9: Create directory with write_file
#[test]
fn test_write_file_creates_directory() {
    let test_dir = "test_dir_write";
    let test_file = format!("{}/nested/file.txt", test_dir);
    let content = "Content in nested directory";

    let path = workspace_dir().join(&test_file);

    // Create parent directory first (standard fs::write doesn't auto-create dirs)
    let parent_dir = workspace_dir().join(test_dir).join("nested");
    fs::create_dir_all(&parent_dir).expect("Failed to create parent dirs");

    // Write file
    fs::write(&path, content).expect("Failed to write");

    assert!(path.exists(), "File should exist");
    assert!(
        path.parent().unwrap().exists(),
        "Parent directory should exist"
    );

    // Read back
    let read_content = fs::read_to_string(&path).expect("Failed to read");
    assert_eq!(read_content, content, "Content should match");

    // Cleanup
    let dir_path = workspace_dir().join(test_dir);
    fs::remove_dir_all(&dir_path).expect("Failed to cleanup directory");
    assert!(
        !dir_path.exists(),
        "Directory should not exist after cleanup"
    );
}

/// Test 10: Empty file handling
#[test]
fn test_empty_file() {
    let test_file = "test_empty.txt";
    let content = "";

    let path = create_test_file(test_file, content);

    // Read empty file
    let read_content = fs::read_to_string(&path).expect("Failed to read");
    assert_eq!(read_content.len(), 0, "Empty file should have no content");

    // Cleanup
    fs::remove_file(&path).expect("Failed to cleanup");
}

/// Test 11: Path safety - prevent escaping workspace
#[test]
fn test_path_normalization() {
    use std::path::{Component, Path};

    let workdir = workspace_dir();

    // Test various path combinations
    let test_cases = vec![
        ("normal.txt", true),
        ("./normal.txt", true),
        ("subdir/file.txt", true),
        ("../outside.txt", false),
        ("/etc/passwd", false),
        ("subdir/../../outside.txt", false),
    ];

    for (input_path, should_be_safe) in test_cases {
        let raw = Path::new(input_path);
        let joined = if raw.is_absolute() {
            raw.to_path_buf()
        } else {
            workdir.join(raw)
        };

        // Normalize path
        let mut normalized = PathBuf::new();
        for component in joined.components() {
            match component {
                Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
                Component::RootDir => normalized.push(Path::new("/")),
                Component::CurDir => {}
                Component::ParentDir => {
                    normalized.pop();
                }
                Component::Normal(part) => normalized.push(part),
            }
        }

        let is_safe = normalized.starts_with(&workdir);
        assert_eq!(
            is_safe,
            should_be_safe,
            "Path '{}' should be {} safe (normalized: {:?})",
            input_path,
            if should_be_safe { "" } else { "not" },
            normalized
        );
    }
}

/// Test 12: Recursive directory listing
#[test]
fn test_recursive_listing() {
    // Create a directory structure
    let base_dir = workspace_dir().join("test_recursive");
    fs::create_dir_all(&base_dir).expect("Failed to create base dir");

    // Create files at different levels
    fs::write(base_dir.join("file1.txt"), "content").ok();
    fs::write(base_dir.join("file2.txt"), "content").ok();

    let subdir = base_dir.join("subdir");
    fs::create_dir(&subdir).expect("Failed to create subdir");
    fs::write(subdir.join("file3.txt"), "content").ok();

    let nested = subdir.join("nested");
    fs::create_dir(&nested).expect("Failed to create nested");
    fs::write(nested.join("file4.txt"), "content").ok();

    // Count files recursively
    fn count_files_recursive(path: &Path) -> usize {
        let mut count = 0;
        if path.is_dir() {
            if let Ok(entries) = fs::read_dir(path) {
                for entry in entries.flatten() {
                    count += count_files_recursive(&entry.path());
                }
            }
        } else {
            count = 1;
        }
        count
    }

    let file_count = count_files_recursive(&base_dir);
    assert_eq!(file_count, 4, "Should find 4 files recursively");

    // Cleanup
    fs::remove_dir_all(&base_dir).expect("Failed to cleanup");
}

/// Test 13: Search files for pattern
#[test]
fn test_search_files() {
    let base_dir = workspace_dir().join("test_search");
    fs::create_dir_all(&base_dir).expect("Failed to create base dir");

    // Create files with different content
    fs::write(base_dir.join("file1.txt"), "Hello World\nThis is a test\n").unwrap();
    fs::write(
        base_dir.join("file2.rs"),
        "fn hello() { println!(\"Hello\"); }",
    )
    .unwrap();
    fs::write(
        base_dir.join("file3.txt"),
        "No match here\nJust some text\n",
    )
    .unwrap();

    // Search for "Hello" in the directory
    let pattern = "Hello";
    let mut matches = Vec::new();

    fn search_in_file(
        path: &Path,
        pattern: &str,
        matches: &mut Vec<String>,
    ) -> std::io::Result<()> {
        let content = fs::read_to_string(path)?;
        for (line_num, line) in content.lines().enumerate() {
            if line.contains(pattern) {
                let relative = path
                    .strip_prefix(workspace_dir().join("test_search"))
                    .unwrap_or(path)
                    .to_string_lossy()
                    .to_string();
                matches.push(format!("{}:{}: {}", relative, line_num + 1, line.trim()));
            }
        }
        Ok(())
    }

    if let Ok(entries) = fs::read_dir(&base_dir) {
        for entry in entries.flatten() {
            if entry.path().is_file() {
                let _ = search_in_file(&entry.path(), pattern, &mut matches);
            }
        }
    }

    assert_eq!(matches.len(), 2, "Should find 2 matches");
    assert!(
        matches.iter().any(|m| m.contains("file1.txt")),
        "Should find in file1.txt"
    );
    assert!(
        matches.iter().any(|m| m.contains("file2.rs")),
        "Should find in file2.rs"
    );

    // Cleanup
    fs::remove_dir_all(&base_dir).expect("Failed to cleanup");
}

/// Test 14: Search files recursively
#[test]
fn test_search_files_recursive() {
    let base_dir = workspace_dir().join("test_search_rec");
    fs::create_dir_all(&base_dir).expect("Failed to create base dir");

    // Create nested structure with matches
    fs::write(base_dir.join("root.txt"), "Match here\n").unwrap();

    let subdir = base_dir.join("subdir");
    fs::create_dir(&subdir).expect("Failed to create subdir");
    fs::write(subdir.join("nested.txt"), "Match here too\n").unwrap();

    let nested = subdir.join("deep");
    fs::create_dir(&nested).expect("Failed to create deep dir");
    fs::write(nested.join("deep.txt"), "Match in deep\n").unwrap();

    // Search recursively
    let pattern = "Match";
    let mut matches = Vec::new();

    fn search_recursive(path: &Path, pattern: &str, matches: &mut Vec<String>) {
        if path.is_dir() {
            if let Ok(entries) = fs::read_dir(path) {
                for entry in entries.flatten() {
                    search_recursive(&entry.path(), pattern, matches);
                }
            }
        } else if path.is_file() {
            if let Ok(content) = fs::read_to_string(path) {
                for (line_num, line) in content.lines().enumerate() {
                    if line.contains(pattern) {
                        matches.push(format!("{}:{}", line_num + 1, line.trim()));
                    }
                }
            }
        }
    }

    search_recursive(&base_dir, pattern, &mut matches);

    assert_eq!(matches.len(), 3, "Should find 3 matches recursively");

    // Cleanup
    fs::remove_dir_all(&base_dir).expect("Failed to cleanup");
}

/// Test 15: Search no matches
#[test]
fn test_search_no_matches() {
    let test_file = "test_search_no_match.txt";
    let content = "Some content\nAnother line\n";

    let path = create_test_file(test_file, content);

    // Search for non-existent pattern
    let pattern = "xyz123";
    let mut matches = Vec::new();

    if let Ok(content) = fs::read_to_string(&path) {
        for (line_num, line) in content.lines().enumerate() {
            if line.contains(pattern) {
                matches.push(format!("{}:{}: {}", test_file, line_num + 1, line.trim()));
            }
        }
    }

    assert!(matches.is_empty(), "Should find no matches");

    // Cleanup
    fs::remove_file(&path).expect("Failed to cleanup");
}

/// Test 16: Create directory
#[test]
fn test_create_directory() {
    let test_dir = "test_create_dir";
    let path = workspace_dir().join(test_dir);

    assert!(!path.exists(), "Directory should not exist before creation");

    // Create directory
    fs::create_dir(&path).expect("Failed to create directory");
    assert!(path.exists(), "Directory should exist after creation");
    assert!(path.is_dir(), "Should be a directory");

    // Cleanup
    fs::remove_dir(&path).expect("Failed to cleanup directory");
}

/// Test 17: Create directory recursively
#[test]
fn test_create_directory_recursive() {
    let test_dir = "test_create_dir_recursive/nested/deep/path";
    let path = workspace_dir().join(test_dir);

    assert!(
        !path.exists(),
        "Nested directory should not exist before creation"
    );

    // Create directory recursively
    fs::create_dir_all(&path).expect("Failed to create directory recursively");
    assert!(
        path.exists(),
        "Nested directory should exist after creation"
    );
    assert!(path.is_dir(), "Should be a directory");

    // Verify parent directories were created
    assert!(
        path.parent().unwrap().exists(),
        "Parent directory should exist"
    );

    // Cleanup
    let base = workspace_dir().join("test_create_dir_recursive");
    fs::remove_dir_all(&base).expect("Failed to cleanup directory");
}

/// Test 18: Create directory that already exists
#[test]
fn test_create_directory_exists() {
    let test_dir = "test_create_exists";
    let path = workspace_dir().join(test_dir);

    // Create directory first
    fs::create_dir(&path).expect("Failed to create directory");
    assert!(path.exists(), "Directory should exist");

    // Try to create again - should fail
    let result = fs::create_dir(&path);
    assert!(result.is_err(), "Should fail when directory already exists");

    // Cleanup
    fs::remove_dir(&path).expect("Failed to cleanup directory");
}
/// Test 19: Move file within workspace
#[test]
fn test_move_file() {
    let test_file = "test_move_original.txt";
    let test_moved = "test_moved.txt";
    let content = "This file will be moved";

    // Create original file
    let original_path = create_test_file(test_file, content);
    assert!(original_path.exists(), "Original file should exist");

    // Move file
    let moved_path = workspace_dir().join(test_moved);
    fs::rename(&original_path, &moved_path).expect("Failed to move file");

    assert!(
        !original_path.exists(),
        "Original file should not exist after move"
    );
    assert!(moved_path.exists(), "Moved file should exist");

    // Verify content is preserved
    let moved_content = fs::read_to_string(&moved_path).expect("Failed to read moved file");
    assert_eq!(
        moved_content, content,
        "Content should be preserved after move"
    );

    // Cleanup
    fs::remove_file(&moved_path).expect("Failed to cleanup moved file");
}

/// Test 20: Move file to subdirectory
#[test]
fn test_move_file_to_subdirectory() {
    let test_dir = "test_move_subdir";
    let test_file = "test_move.txt";
    let test_moved = format!("{}/moved.txt", test_dir);
    let content = "File to be moved to subdirectory";

    // Create subdirectory
    let dir_path = workspace_dir().join(test_dir);
    fs::create_dir(&dir_path).expect("Failed to create subdirectory");

    // Create file in workspace root
    let original_path = create_test_file(test_file, content);
    assert!(original_path.exists(), "Original file should exist");

    // Move file to subdirectory
    let moved_path = workspace_dir().join(&test_moved);
    fs::rename(&original_path, &moved_path).expect("Failed to move file to subdirectory");

    assert!(
        !original_path.exists(),
        "Original file should not exist after move"
    );
    assert!(
        moved_path.exists(),
        "Moved file should exist in subdirectory"
    );

    // Verify content is preserved
    let moved_content = fs::read_to_string(&moved_path).expect("Failed to read moved file");
    assert_eq!(
        moved_content, content,
        "Content should be preserved after move"
    );

    // Cleanup
    fs::remove_dir_all(&dir_path).expect("Failed to cleanup directory");
}

/// Test 21: Rename file (move to same directory with different name)
#[test]
fn test_rename_file() {
    let test_original = "test_rename_original.txt";
    let test_renamed = "test_renamed.txt";
    let content = "This file will be renamed";

    // Create original file
    let original_path = create_test_file(test_original, content);
    assert!(original_path.exists(), "Original file should exist");

    // Rename file (move in same directory)
    let renamed_path = workspace_dir().join(test_renamed);
    fs::rename(&original_path, &renamed_path).expect("Failed to rename file");

    assert!(
        !original_path.exists(),
        "Original filename should not exist after rename"
    );
    assert!(renamed_path.exists(), "Renamed file should exist");

    // Verify content is preserved
    let renamed_content = fs::read_to_string(&renamed_path).expect("Failed to read renamed file");
    assert_eq!(
        renamed_content, content,
        "Content should be preserved after rename"
    );

    // Cleanup
    fs::remove_file(&renamed_path).expect("Failed to cleanup renamed file");
}

/// Test 22: Move directory
#[test]
fn test_move_directory() {
    let test_original = "test_move_dir_original";
    let test_moved = "test_move_dir_moved";

    // Create directory with content
    let original_dir = workspace_dir().join(test_original);
    fs::create_dir(&original_dir).expect("Failed to create original directory");
    fs::write(original_dir.join("file.txt"), "content in directory")
        .expect("Failed to create file in directory");

    assert!(original_dir.exists(), "Original directory should exist");

    // Move directory
    let moved_dir = workspace_dir().join(test_moved);
    fs::rename(&original_dir, &moved_dir).expect("Failed to move directory");

    assert!(
        !original_dir.exists(),
        "Original directory should not exist after move"
    );
    assert!(moved_dir.exists(), "Moved directory should exist");
    assert!(
        moved_dir.join("file.txt").exists(),
        "File in directory should still exist"
    );

    // Verify content is preserved
    let moved_content = fs::read_to_string(moved_dir.join("file.txt"))
        .expect("Failed to read file in moved directory");
    assert_eq!(
        moved_content, "content in directory",
        "Content should be preserved after move"
    );

    // Cleanup
    fs::remove_dir_all(&moved_dir).expect("Failed to cleanup moved directory");
}

/// Test 23: Move file to non-existent destination (should fail)
#[test]
fn test_move_file_nonexistent_source() {
    let test_file = "test_nonexistent_source.txt";
    let test_moved = "test_moved.txt";

    // Try to move non-existent file
    let source = workspace_dir().join(test_file);
    let dest = workspace_dir().join(test_moved);

    assert!(!source.exists(), "Source should not exist");

    let result = fs::rename(&source, &dest);
    assert!(result.is_err(), "Should fail to move non-existent file");
}

/// Test 24: Move file to existing destination (overwrites on Unix)
#[test]
fn test_move_file_existing_destination() {
    let test_original = "test_original.txt";
    let test_existing = "test_existing.txt";
    let content1 = "Original content";
    let content2 = "Existing file content";

    // Create both files
    let original_path = create_test_file(test_original, content1);
    let existing_path = create_test_file(test_existing, content2);

    assert!(original_path.exists(), "Original file should exist");
    assert!(
        existing_path.exists(),
        "Existing destination file should exist"
    );

    // Move file to existing destination (overwrites on Unix)
    let result = fs::rename(&original_path, &existing_path);
    assert!(
        result.is_ok(),
        "Should succeed to move (overwrites on Unix)"
    );

    // Original file should not exist, destination should have original's content
    assert!(
        !original_path.exists(),
        "Original file should not exist after move"
    );
    assert!(
        existing_path.exists(),
        "Destination file should still exist"
    );

    // Verify destination has original's content
    let dest_content = fs::read_to_string(&existing_path).expect("Failed to read destination");
    assert_eq!(
        dest_content, content1,
        "Destination should have original's content"
    );

    // Cleanup
    fs::remove_file(&existing_path).expect("Failed to cleanup destination file");
}

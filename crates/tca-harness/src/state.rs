use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct HarnessState {
    pub workdir: PathBuf,
    pub shell_path: String,
    pub shell_name: String,
    pub max_output_bytes: usize,
}

impl HarnessState {
    pub fn new(workdir: PathBuf, shell_path: String, shell_name: String, max_output_bytes: usize) -> Self {
        Self {
            workdir,
            shell_path,
            shell_name,
            max_output_bytes,
        }
    }

    pub fn from_workdir(workdir: PathBuf) -> Self {
        let (shell_path, shell_name) = resolve_shell();
        Self {
            workdir,
            shell_path,
            shell_name,
            max_output_bytes: 50 * 1024,
        }
    }
}

fn resolve_shell() -> (String, String) {
    let shell = std::env::var("SHELL").unwrap_or_default();
    let shell_path = std::path::Path::new(&shell);
    let shell_name = shell_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    match shell_name {
        "bash" => (shell, "bash".into()),
        "zsh" => (shell, "zsh".into()),
        _ => ("/bin/bash".into(), "bash".into()),
    }
}

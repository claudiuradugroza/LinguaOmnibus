use std::path::{Path, PathBuf};

/// Paths to the tools the Studio shell drives. Resolved once at startup.
#[derive(Clone, Debug)]
pub struct AppState {
    pub repo_root: PathBuf,
    pub loc: PathBuf,
    pub lotest: PathBuf,
    pub python: String,
}

impl AppState {
    pub fn discover() -> Self {
        let repo_root = find_repo_root();
        let loc = resolve_binary("LOC_BIN", &repo_root, "loc");
        let lotest = resolve_binary("LOTEST_BIN", &repo_root, "lotest");
        let python = std::env::var("PYTHON").unwrap_or_else(|_| {
            if cfg!(windows) {
                "python".to_string()
            } else {
                "python3".to_string()
            }
        });
        Self {
            repo_root,
            loc,
            lotest,
            python,
        }
    }
}

/// Walk up from the current directory until the Lingua Omnibus root is found.
/// `LINGUA_OMNIBUS_ROOT` overrides the search (useful for packaged builds).
pub fn find_repo_root() -> PathBuf {
    if let Ok(root) = std::env::var("LINGUA_OMNIBUS_ROOT") {
        let root = PathBuf::from(root);
        if root.join("langpacks").exists() {
            return root;
        }
    }
    let mut dir = std::env::current_dir().unwrap_or_default();
    loop {
        if dir.join("langpacks").exists() && dir.join("spec").exists() {
            return dir;
        }
        if !dir.pop() {
            break;
        }
    }
    // Development fallback: this crate lives at <repo>/studio/src-tauri.
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for ancestor in manifest.ancestors().skip(1) {
        if ancestor.join("langpacks").exists() && ancestor.join("spec").exists() {
            return ancestor.to_path_buf();
        }
    }
    std::env::current_dir().unwrap_or_default()
}

fn resolve_binary(env_key: &str, repo_root: &Path, name: &str) -> PathBuf {
    if let Ok(value) = std::env::var(env_key) {
        if !value.trim().is_empty() {
            return PathBuf::from(value);
        }
    }
    let exe = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    let candidates = [
        repo_root.join("impl/target/release").join(&exe),
        repo_root.join("impl/target/debug").join(&exe),
        repo_root.join("impl").join(name).join("target/release").join(&exe),
        repo_root.join("target/release").join(&exe),
    ];
    for candidate in candidates {
        if candidate.exists() {
            return candidate;
        }
    }
    PathBuf::from(name)
}

/// True when `path` exists, or when a bare command name is on PATH.
pub fn available(path: &Path) -> bool {
    if path.is_absolute() || path.components().count() > 1 {
        return path.exists();
    }
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|dir| {
        dir.join(path).exists()
            || (cfg!(windows) && dir.join(format!("{}.exe", path.display())).exists())
    })
}

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{CommandError, CommandResult};

/// Disambiguates concurrent invocations within the same process: the system
/// clock alone is not unique enough (parallel commands can read the same
/// timestamp on Windows).
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A temporary `.lo` file that is deleted when the value is dropped.
pub struct TempSource {
    dir: PathBuf,
    pub file: PathBuf,
}

impl TempSource {
    pub fn new(source: &str, language: &str) -> CommandResult<Self> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "lo-studio-{}-{}-{}",
            std::process::id(),
            nanos,
            counter
        ));
        std::fs::create_dir_all(&dir)
            .map_err(|e| CommandError::io("cannot create temp directory", e))?;
        let file = dir.join("main.lo");
        std::fs::write(&file, with_lingua_directive(source, language))
            .map_err(|e| CommandError::io("cannot write temp source", e))?;
        Ok(Self { dir, file })
    }
}

impl Drop for TempSource {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Ensure the source declares the language selected in the UI, without
/// touching sources that already carry their own `#lingua:` directive.
fn with_lingua_directive(source: &str, language: &str) -> String {
    let source = source.trim_start_matches('\u{feff}');
    if language.trim().is_empty() || has_lingua_directive(source) {
        return source.to_string();
    }
    format!("#lingua: {}\n{}", language.trim().to_uppercase(), source)
}

fn has_lingua_directive(source: &str) -> bool {
    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with("#!") {
            continue;
        }
        if trimmed.starts_with("#lingua:") {
            return true;
        }
        if trimmed.starts_with('#') {
            continue; // other pragmas may precede #lingua:
        }
        return false;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::with_lingua_directive;

    #[test]
    fn keeps_an_existing_directive() {
        let source = "#lingua: RO\nfuncție main() returnează Unit:\n";
        assert_eq!(with_lingua_directive(source, "en"), source);
    }

    #[test]
    fn adds_the_selected_language() {
        assert_eq!(
            with_lingua_directive("function main() returns Unit:\n", "ro"),
            "#lingua: RO\nfunction main() returns Unit:\n"
        );
    }

    #[test]
    fn strips_a_byte_order_mark() {
        assert_eq!(with_lingua_directive("\u{feff}#lingua: EN\n", "ro"), "#lingua: EN\n");
    }
}

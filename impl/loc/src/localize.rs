//! Localized, human-facing error messages.
//!
//! The normative message stays English (`LocError`'s `Display`). A language
//! pack may add `errors.json` with translated templates keyed by the stable
//! error code; missing entries fall back to English.
use crate::error::LocError;
use crate::langpack::LanguagePack;

/// Render an error in the pack's language when a translation exists.
pub fn format_error(error: &LocError, pack: Option<&LanguagePack>) -> String {
    match localized_message(error, pack) {
        Some(text) => format!("{}: {text}", error.code()),
        None => error.to_string(),
    }
}

/// The translated message body, without the error code. `None` when the error
/// has no dedicated code or the pack has no template for it.
pub fn localized_message(error: &LocError, pack: Option<&LanguagePack>) -> Option<String> {
    let code = error.code();
    // E0000 groups unrelated variants (I/O, internal, shebang, ...); keying a
    // catalog by it would show the wrong message, so those stay English.
    if code == "E0000" {
        return None;
    }
    let template = pack?.messages.get(code)?;
    let mut text = template.clone();
    for (name, value) in error.params() {
        text = text.replace(&format!("{{{name}}}"), &value);
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::format_error;
    use crate::error::LocError;
    use crate::langpack::LanguagePack;
    use serde_json::json;

    fn romanian() -> LanguagePack {
        let mut pack =
            LanguagePack::from_json("ro", &json!({ "keywords": {} }), None).unwrap();
        pack.messages.insert(
            "E0301".into(),
            "valoarea {binding} nu trăiește suficient".into(),
        );
        pack
    }

    #[test]
    fn renders_placeholders() {
        let error = LocError::NonStaticSpawn {
            binding: "x".into(),
        };
        assert_eq!(
            format_error(&error, Some(&romanian())),
            "E0301: valoarea x nu trăiește suficient"
        );
    }

    #[test]
    fn falls_back_to_english() {
        let error = LocError::NonStaticSpawn {
            binding: "x".into(),
        };
        assert!(format_error(&error, None).contains("E0301_non_static_spawn"));
    }

    #[test]
    fn keeps_uncoded_errors_english() {
        let error = LocError::Internal("boom".into());
        assert!(format_error(&error, Some(&romanian())).contains("boom"));
    }

    #[test]
    fn falls_back_when_the_code_is_missing() {
        let error = LocError::UseAfterMove {
            binding: "y".into(),
        };
        assert!(format_error(&error, Some(&romanian())).contains("M0101_use_after_move"));
    }
}

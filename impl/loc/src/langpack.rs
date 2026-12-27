use crate::error::LocResult;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;

/// A language pack loaded from keywords.json + grammar.json.
#[derive(Debug, Clone)]
pub struct LanguagePack {
    pub iso: String,
    pub name: String,
    pub script: String,
    pub direction: String,
    pub grammar_variant: String,
    pub version: String,
    /// KW slot -> list of natural-language keyword strings.
    pub keywords: HashMap<String, Vec<String>>,
    /// TY slot -> natural-language type names.
    pub types: HashMap<String, Vec<String>>,
    pub number_format: NumberFormat,
    pub grammar: GrammarJson,
    /// Error code -> localized message template (`errors.json`).
    pub messages: HashMap<String, String>,
}

/// Number format hints (used by lofmt, not lexing per LEX-064).
#[derive(Debug, Clone, Deserialize)]
pub struct NumberFormat {
    pub decimal_sep: String,
    pub thousand_sep: String,
}

/// grammar.json contents (SPEC-02 §9).
#[derive(Debug, Clone, Deserialize)]
pub struct GrammarJson {
    pub word_order: String,
    pub word_segmentation: String,
    pub requires_explicit_lingua_directive: bool,
    pub script: String,
    pub bidi: String,
    pub preferred_decimal_sep: Option<String>,
    pub indent_unit: Option<usize>,
    pub multiphrasal_keywords: Option<bool>,
}

impl LanguagePack {
    /// Load a language pack from langpacks/{iso}/.
    pub fn load(iso: &str, root: &Path) -> LocResult<Self> {
        let dir = root.join("langpacks").join(iso);
        let keywords_json = read_json(&dir.join("keywords.json"))?;
        let grammar_json = read_json(&dir.join("grammar.json")).ok();
        let mut pack = Self::from_json(iso, &keywords_json, grammar_json.as_ref())?;
        if let Ok(errors_json) = read_json(&dir.join("errors.json")) {
            pack.apply_messages(&errors_json);
        }
        Ok(pack)
    }

    /// Merge an `errors.json` document into this pack's message catalog.
    pub fn apply_messages(&mut self, errors_json: &serde_json::Value) {
        if let Some(messages) = errors_json.get("messages").and_then(|m| m.as_object()) {
            for (code, text) in messages {
                if let Some(text) = text.as_str() {
                    self.messages.insert(code.clone(), text.to_string());
                }
            }
        }
    }

    /// Build a pack from already-parsed keywords/grammar JSON. Used by the
    /// WASM playground, which has no filesystem.
    pub fn from_json(
        iso: &str,
        keywords_json: &serde_json::Value,
        grammar_json: Option<&serde_json::Value>,
    ) -> LocResult<Self> {

        let iso = keywords_json["iso"].as_str().unwrap_or(iso).to_string();
        let name = keywords_json["name"].as_str().unwrap_or("").to_string();
        let script = keywords_json["script"].as_str().unwrap_or("Latin").to_string();
        let direction = keywords_json["direction"].as_str().unwrap_or("ltr").to_string();
        let grammar_variant = keywords_json["grammar_variant"].as_str().unwrap_or("svo").to_string();
        let version = keywords_json["version"].as_str().unwrap_or("").to_string();

        let mut keywords = HashMap::new();
        if let Some(kw) = keywords_json["keywords"].as_object() {
            for (slot, vals) in kw {
                if let Some(arr) = vals.as_array() {
                    let strings: Vec<String> = arr.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect();
                    keywords.insert(slot.clone(), strings);
                }
            }
        }

        let mut types = HashMap::new();
        if let Some(ty) = keywords_json["types"].as_object() {
            for (slot, vals) in ty {
                if let Some(arr) = vals.as_array() {
                    let strings: Vec<String> = arr.iter().filter_map(|v| v.as_str().map(|s| s.to_string())).collect();
                    types.insert(slot.clone(), strings);
                }
            }
        }

        let number_format = NumberFormat {
            decimal_sep: keywords_json["number_format"]["decimal_sep"].as_str().unwrap_or(".").to_string(),
            thousand_sep: keywords_json["number_format"]["thousand_sep"].as_str().unwrap_or(",").to_string(),
        };

        let grammar = grammar_json
            .and_then(|value| serde_json::from_value::<GrammarJson>(value.clone()).ok())
            .unwrap_or_default();

        Ok(LanguagePack {
            iso,
            name,
            script,
            direction,
            grammar_variant,
            version,
            keywords,
            types,
            number_format,
            grammar,
            messages: HashMap::new(),
        })
    }

    /// Get all keyword strings for a given KW slot.
    pub fn keyword_strings(&self, slot: &str) -> Vec<&str> {
        self.keywords.get(slot)
            .map(|v| v.iter().map(|s| s.as_str()).collect())
            .unwrap_or_default()
    }

    /// Reverse lookup: given a natural-language keyword string, return the KW slot.
    ///
    /// Slots are checked in alphabetical order so the result is deterministic
    /// regardless of HashMap iteration order. If two slots share a word, the
    /// lexicographically smaller slot wins (e.g. "return" matches KW_RETURN,
    /// not KW_RETURNS).
    pub fn keyword_slot(&self, word: &str) -> Option<String> {
        let mut slots: Vec<&String> = self.keywords.keys().collect();
        slots.sort();
        for slot in slots {
            if let Some(words) = self.keywords.get(slot) {
                if words.iter().any(|w| w == word) {
                    return Some(slot.clone());
                }
            }
        }
        None
    }

    /// Reverse lookup for the types mapping (CONV-060, TYPE-011):
    /// a natural-language type name returns the matching KW type slot,
    /// e.g. "Integer" -> "KW_INT".
    pub fn type_slot(&self, word: &str) -> Option<String> {
        for (slot, words) in &self.types {
            if words.iter().any(|w| w == word) {
                return Some(slot.replacen("TY_", "KW_", 1));
            }
        }
        None
    }
}

/// Read a JSON file, tolerating a UTF-8 BOM.
fn read_json(path: &Path) -> LocResult<serde_json::Value> {
    let raw = std::fs::read(path)
        .map_err(|e| crate::error::LocError::IoError(format!("cannot read {:?}: {}", path, e)))?;
    let data = if raw.starts_with(&[0xEF, 0xBB, 0xBF]) {
        &raw[3..]
    } else {
        &raw[..]
    };
    Ok(serde_json::from_slice(data)?)
}

impl Default for GrammarJson {
    fn default() -> Self {
        GrammarJson {
            word_order: "svo".into(),
            word_segmentation: "space".into(),
            requires_explicit_lingua_directive: false,
            script: "Latin".into(),
            bidi: "ltr".into(),
            preferred_decimal_sep: Some(".".into()),
            indent_unit: Some(4),
            multiphrasal_keywords: Some(false),
        }
    }
}

/// List available language packs under langpacks/.
pub fn list_packs(root: &Path) -> LocResult<Vec<String>> {
    let dir = root.join("langpacks");
    if !dir.exists() {
        return Ok(vec![]);
    }
    let mut packs = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            packs.push(entry.file_name().to_string_lossy().to_string());
        }
    }
    packs.sort();
    Ok(packs)
}
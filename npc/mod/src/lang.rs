//! Translations of NPC Spawner's own menu texts (Nexus requests: a Chinese
//! menu, and a file translators can fill in).
//!
//! The menu is written in English. A translation is a text file next to
//! NpcSpawner.ini, read once when the menu is built:
//!   - NpcSpawner.lang.txt, if it exists (any language, for translators);
//!   - else NpcSpawner.<game language>.txt, where the game language is the
//!     Steam token ERNativeUI reports (schinese, tchinese, japanese, french...).
//! Each entry is two lines: `en: <English text>` and `tr: <translation>`.
//! Lines starting with # are comments; `\n` in a text is a line break. A text
//! with no entry (or an empty `tr:`) stays in English, so a partial file is
//! fine. Names of enemies come from the game itself, in the game's language.

use std::{collections::HashMap, path::Path, sync::OnceLock};

use crate::log;

static TABLE: OnceLock<HashMap<String, String>> = OnceLock::new();

/// The translation of an English menu text, or the text itself.
pub fn tr(s: &str) -> &str {
    match TABLE.get().and_then(|t| t.get(s)) {
        Some(t) => t.as_str(),
        None => s,
    }
}

/// A talk-menu row, which often mixes fixed words and values ("How many: 3",
/// "Where and how many... (1, in front of me)", "Spawn Margit"): the whole
/// text if it has an entry, else the longest translated start (ending at a
/// word break) plus the rest, each value inside "(...)" and after ": "
/// translated the same way. Names and numbers stay as they are.
pub fn tr_row(text: &str) -> String {
    let Some(table) = TABLE.get().filter(|t| !t.is_empty()) else { return text.to_string() };
    tr_row_in(table, text, 0)
}

fn tr_row_in(table: &HashMap<String, String>, text: &str, depth: u32) -> String {
    if let Some(t) = table.get(text) {
        return t.clone();
    }
    if depth > 6 || text.is_empty() {
        return text.to_string();
    }
    if let (Some(open), true) = (text.find(" ("), text.ends_with(')')) {
        let inner = &text[open + 2..text.len() - 1];
        let parts: Vec<String> = inner.split(", ").map(|p| tr_row_in(table, p, depth + 1)).collect();
        return format!("{} ({})", tr_row_in(table, &text[..open], depth + 1), parts.join(", "));
    }
    if let Some(colon) = text.find(": ") {
        let parts: Vec<String> =
            text[colon + 2..].split(", ").map(|p| tr_row_in(table, p, depth + 1)).collect();
        return format!("{}: {}", tr_row_in(table, &text[..colon], depth + 1), parts.join(", "));
    }
    // Longest translated start that ends at a space.
    let mut best: Option<&str> = None;
    for key in table.keys() {
        if key.len() < text.len()
            && text.starts_with(key.as_str())
            && text[key.len()..].starts_with(' ')
            && best.is_none_or(|b| key.len() > b.len())
        {
            best = Some(key);
        }
    }
    match best {
        Some(key) => format!("{} {}", table[key], tr_row_in(table, &text[key.len() + 1..], depth + 1)),
        None => text.to_string(),
    }
}

fn unescape(s: &str) -> String {
    s.replace("\\n", "\n")
}

/// Parses a translation file. Pairs whose `tr:` is empty are skipped.
pub fn parse(text: &str) -> HashMap<String, String> {
    let mut table = HashMap::new();
    let mut key: Option<String> = None;
    for line in text.lines() {
        let line = line.trim_start_matches('\u{feff}');
        if line.trim_start().starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("en:") {
            key = Some(unescape(rest.strip_prefix(' ').unwrap_or(rest).trim_end()));
        } else if let Some(rest) = line.strip_prefix("tr:") {
            let value = unescape(rest.strip_prefix(' ').unwrap_or(rest).trim_end());
            if let Some(k) = key.take() {
                if !k.is_empty() && !value.is_empty() {
                    table.insert(k, value);
                }
            }
        }
    }
    table
}

/// Loads the translation for `language` (a Steam token, may be empty) from
/// `dir`. Only the first call has an effect.
pub fn load(dir: Option<&Path>, language: &str) {
    if TABLE.get().is_some() {
        return;
    }
    let Some(dir) = dir else {
        let _ = TABLE.set(HashMap::new());
        return;
    };
    let mut candidates = vec![dir.join("NpcSpawner.lang.txt")];
    let token: String = language.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    if !token.is_empty() && token != "english" {
        candidates.push(dir.join(format!("NpcSpawner.{token}.txt")));
    }
    for path in candidates {
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let text = String::from_utf8_lossy(&bytes);
        let table = parse(&text);
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        log(format!("menu texts: {} translated from {name}", table.len()));
        let _ = TABLE.set(table);
        return;
    }
    let _ = TABLE.set(HashMap::new());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_comments_and_line_breaks() {
        let t = parse(
            "\u{feff}# comment\nen: Spawn\ntr: 生成\n\nen: Two\\nlines\ntr: 两\\n行\nen: Untranslated\ntr:\nen: Lone key\n",
        );
        assert_eq!(t.get("Spawn").map(String::as_str), Some("生成"));
        assert_eq!(t.get("Two\nlines").map(String::as_str), Some("两\n行"));
        assert!(!t.contains_key("Untranslated"));
        assert!(!t.contains_key("Lone key"));
        assert_eq!(t.len(), 2);
    }

    #[test]
    fn rows_with_values() {
        let t = parse(
            "en: How many
tr: 数量
en: Where and how many...
tr: 位置和数量……
en: in front of me
tr: 我的前方
en: Spawn
tr: 生成
en: Back
tr: 返回
",
        );
        assert_eq!(tr_row_in(&t, "How many: 3", 0), "数量: 3");
        assert_eq!(tr_row_in(&t, "Where and how many... (1, in front of me)", 0), "位置和数量…… (1, 我的前方)");
        assert_eq!(tr_row_in(&t, "Spawn Margit, the Fell Omen", 0), "生成 Margit, the Fell Omen");
        assert_eq!(tr_row_in(&t, "Back", 0), "返回");
        assert_eq!(tr_row_in(&t, "Unknown row", 0), "Unknown row");
    }

    #[test]
    fn a_tr_without_en_is_ignored() {
        let t = parse("tr: nothing\nen: A\ntr: B\ntr: C\n");
        assert_eq!(t.len(), 1);
        assert_eq!(t.get("A").map(String::as_str), Some("B"));
    }
}

#[cfg(test)]
mod shipped {
    /// The shipped Chinese file translates every text of the template.
    #[test]
    fn chinese_covers_the_template() {
        let template = include_str!("../lang/NpcSpawner.lang-template.txt");
        let zh = super::parse(include_str!("../lang/NpcSpawner.schinese.txt"));
        let keys: Vec<&str> = template.lines().filter_map(|l| l.strip_prefix("en: ")).collect();
        assert!(keys.len() > 100);
        for k in keys {
            assert!(zh.contains_key(&k.replace("\\n", "\n")), "untranslated: {k}");
        }
    }
}

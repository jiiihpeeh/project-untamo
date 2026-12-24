#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

struct EmojiEntry {
    id: String,
    name: String,
    native: String,
    search: String,
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let source = manifest_dir.join("../backend/public/assets/emoji-data.json");
    let canonical = source.canonicalize().unwrap_or_else(|_| source.clone());
    println!("cargo:rerun-if-changed={}", canonical.display());

    let bytes = fs::read(&source).unwrap_or_else(|error| {
        panic!(
            "failed to read emoji source data at {}: {error}",
            source.display()
        )
    });
    let data: serde_json::Value = serde_json::from_slice(&bytes).expect("invalid emoji-data.json");

    let mut entries: Vec<EmojiEntry> = Vec::new();
    if let Some(map) = data.get("emojis").and_then(serde_json::Value::as_object) {
        for (id, value) in map {
            let native = value
                .get("skins")
                .and_then(serde_json::Value::as_array)
                .and_then(|skins| skins.first())
                .and_then(|skin| skin.get("native"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if native.is_empty() {
                continue;
            }
            let name = value
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let mut search = String::new();
            search.push_str(&id.to_lowercase());
            search.push('\u{1f}');
            search.push_str(&name.to_lowercase());
            if let Some(keywords) = value.get("keywords").and_then(serde_json::Value::as_array) {
                for keyword in keywords.iter().filter_map(serde_json::Value::as_str) {
                    search.push('\u{1f}');
                    search.push_str(&keyword.to_lowercase());
                }
            }
            entries.push(EmojiEntry {
                id: id.clone(),
                name: name.to_owned(),
                native: native.to_owned(),
                search,
            });
        }
    }
    // The reference picker sorts matching ids lexicographically.
    entries.sort_by(|a, b| a.id.cmp(&b.id));
    let index_by_id: HashMap<&str, usize> = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| (entry.id.as_str(), index))
        .collect();

    let mut categories: Vec<(String, Vec<usize>)> = Vec::new();
    if let Some(list) = data.get("categories").and_then(serde_json::Value::as_array) {
        for category in list {
            let Some(id) = category.get("id").and_then(serde_json::Value::as_str) else {
                continue;
            };
            let mut indices: Vec<usize> = category
                .get("emojis")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(serde_json::Value::as_str)
                .filter_map(|emoji_id| index_by_id.get(emoji_id).copied())
                .collect();
            indices.sort_unstable();
            categories.push((id.to_owned(), indices));
        }
    }

    let mut out = String::new();
    out.push_str(
        "#[derive(Clone, Copy, Debug)]\npub struct Emoji {\n    pub name: &'static str,\n    pub native: &'static str,\n    pub search: &'static str,\n}\n\n",
    );
    out.push_str(
        "#[derive(Clone, Copy, Debug)]\npub struct Category {\n    pub id: &'static str,\n    pub emojis: &'static [usize],\n}\n\n",
    );
    out.push_str("#[rustfmt::skip]\npub static EMOJIS: &[Emoji] = &[\n");
    for entry in &entries {
        writeln!(
            out,
            "    Emoji {{ name: {:?}, native: {:?}, search: {:?} }},",
            entry.name, entry.native, entry.search
        )
        .unwrap();
    }
    out.push_str("];\n\n#[rustfmt::skip]\npub static CATEGORIES: &[Category] = &[\n");
    for (id, indices) in &categories {
        out.push_str("    Category { id: ");
        write!(out, "{id:?}").unwrap();
        out.push_str(", emojis: &[");
        for (i, index) in indices.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            write!(out, "{index}").unwrap();
        }
        out.push_str("] },\n");
    }
    out.push_str("];\n");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    fs::write(out_dir.join("emoji_data.rs"), out).expect("write generated emoji data");
}

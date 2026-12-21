use std::cell::RefCell;
use std::collections::BTreeMap;

use gloo_timers::callback::Timeout;
use leptos::prelude::*;
use serde::Deserialize;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;

use crate::api::WebClient;
use crate::state::Store;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmojiEntry {
    pub id: String,
    pub native: String,
    pub name: String,
    pub keywords: Vec<String>,
    pub skins: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmojiCategory {
    pub id: String,
    pub label: String,
    pub emojis: Vec<EmojiEntry>,
}

#[derive(Deserialize)]
struct RawEmojiData {
    #[serde(default)]
    categories: Vec<RawCategory>,
    #[serde(default)]
    emojis: BTreeMap<String, RawEmoji>,
}

#[derive(Deserialize)]
struct RawCategory {
    #[serde(default)]
    id: String,
    #[serde(default)]
    emojis: Vec<String>,
}

#[derive(Deserialize)]
struct RawEmoji {
    #[serde(default)]
    name: String,
    #[serde(default)]
    keywords: Vec<String>,
    #[serde(default)]
    skins: Vec<RawSkin>,
}

#[derive(Deserialize)]
struct RawSkin {
    #[serde(default)]
    native: String,
}

thread_local! {
    static EMOJI_CACHE: RefCell<Option<Vec<EmojiCategory>>> = const { RefCell::new(None) };
    static FREQUENT_CACHE: RefCell<Vec<EmojiEntry>> = const { RefCell::new(Vec::new()) };
}

const DEFAULT_FREQUENT: [&str; 9] = [
    "+1",
    "grinning",
    "kissing_heart",
    "heart_eyes",
    "laughing",
    "stuck_out_tongue_winking_eye",
    "sweat_smile",
    "joy",
    "scream",
];

const SKIN_TONES: [(&str, usize); 6] = [
    ("Default", 1),
    ("Light", 2),
    ("Medium-Light", 3),
    ("Medium", 4),
    ("Medium-Dark", 5),
    ("Dark", 6),
];

const SEARCH_LOUPE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20"><path d="M12.9 14.32a8 8 0 1 1 1.41-1.41l5.35 5.33-1.42 1.42-5.33-5.34zM8 14A6 6 0 1 0 8 2a6 6 0 0 0 0 12z"></path></svg>"#;
const SEARCH_DELETE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20"><path d="M10 8.586L2.929 1.515 1.515 2.929 8.586 10l-7.071 7.071 1.414 1.414L10 11.414l7.071 7.071 1.414-1.414L11.414 10l7.071-7.071-1.414-1.414L10 8.586z"></path></svg>"#;

const FREQUENT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M13 4h-2l-.001 7H9v2h2v2h2v-2h4v-2h-4z"></path><path d="M12 0C5.373 0 0 5.373 0 12s5.373 12 12 12 12-5.373 12-12S18.627 0 12 0m0 22C6.486 22 2 17.514 2 12S6.486 2 12 2s10 4.486 10 10-4.486 10-10 10"></path></svg>"#;
const PEOPLE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 0C5.373 0 0 5.373 0 12s5.373 12 12 12 12-5.373 12-12S18.627 0 12 0m0 22C6.486 22 2 17.514 2 12S6.486 2 12 2s10 4.486 10 10-4.486 10-10 10"></path><path d="M8 7a2 2 0 1 0-.001 3.999A2 2 0 0 0 8 7M16 7a2 2 0 1 0-.001 3.999A2 2 0 0 0 16 7M15.232 15c-.693 1.195-1.87 2-3.349 2-1.477 0-2.655-.805-3.347-2H15m3-2H6a6 6 0 1 0 12 0"></path></svg>"#;
const NATURE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M15.5 8a1.5 1.5 0 1 0 .001 3.001A1.5 1.5 0 0 0 15.5 8M8.5 8a1.5 1.5 0 1 0 .001 3.001A1.5 1.5 0 0 0 8.5 8"></path><path d="M18.933 0h-.027c-.97 0-2.138.787-3.018 1.497-1.274-.374-2.612-.51-3.887-.51-1.285 0-2.616.133-3.874.517C7.245.79 6.069 0 5.093 0h-.027C3.352 0 .07 2.67.002 7.026c-.039 2.479.276 4.238 1.04 5.013.254.258.882.677 1.295.882.191 3.177.922 5.238 2.536 6.38.897.637 2.187.949 3.2 1.102C8.04 20.6 8 20.795 8 21c0 1.773 2.35 3 4 3 1.648 0 4-1.227 4-3 0-.201-.038-.393-.072-.586 2.573-.385 5.435-1.877 5.925-7.587.396-.22.887-.568 1.104-.788.763-.774 1.079-2.534 1.04-5.013C23.929 2.67 20.646 0 18.933 0M3.223 9.135c-.237.281-.837 1.155-.884 1.238-.15-.41-.368-1.349-.337-3.291.051-3.281 2.478-4.972 3.091-5.031.256.015.731.27 1.265.646-1.11 1.171-2.275 2.915-2.352 5.125-.133.546-.398.858-.783 1.313M12 22c-.901 0-1.954-.693-2-1 0-.654.475-1.236 1-1.602V20a1 1 0 1 0 2 0v-.602c.524.365 1 .947 1 1.602-.046.307-1.099 1-2 1m3-3.48v.02a4.752 4.752 0 0 0-1.262-1.02c1.092-.516 2.239-1.334 2.239-2.217 0-1.842-1.781-2.195-3.977-2.195-2.196 0-3.978.354-3.978 2.195 0 .883 1.148 1.701 2.238 2.217A4.8 4.8 0 0 0 9 18.539v-.025c-1-.076-2.182-.281-2.973-.842-1.301-.92-1.838-3.045-1.853-6.478l.023-.041c.496-.826 1.49-1.45 1.804-3.102 0-2.047 1.357-3.631 2.362-4.522C9.37 3.178 10.555 3 11.948 3c1.447 0 2.685.192 3.733.57 1 .9 2.316 2.465 2.316 4.48.313 1.651 1.307 2.275 1.803 3.102.035.058.068.117.102.178-.059 5.967-1.949 7.01-4.902 7.19m6.628-8.202c-.037-.065-.074-.13-.113-.195a7.587 7.587 0 0 0-.739-.987c-.385-.455-.648-.768-.782-1.313-.076-2.209-1.241-3.954-2.353-5.124.531-.376 1.004-.63 1.261-.647.636.071 3.044 1.764 3.096 5.031.027 1.81-.347 3.218-.37 3.235"></path></svg>"#;
const FOODS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M17 4.978c-1.838 0-2.876.396-3.68.934.513-1.172 1.768-2.934 4.68-2.934a1 1 0 0 0 0-2c-2.921 0-4.629 1.365-5.547 2.512-.064.078-.119.162-.18.244C11.73 1.838 10.798.023 9.207.023 8.579.022 7.85.306 7 .978 5.027 2.54 5.329 3.902 6.492 4.999 3.609 5.222 0 7.352 0 12.969c0 4.582 4.961 11.009 9 11.009 1.975 0 2.371-.486 3-1 .629.514 1.025 1 3 1 4.039 0 9-6.418 9-11 0-5.953-4.055-8-7-8M8.242 2.546c.641-.508.943-.523.965-.523.426.169.975 1.405 1.357 3.055-1.527-.629-2.741-1.352-2.98-1.846.059-.112.241-.356.658-.686M15 21.978c-1.08 0-1.21-.109-1.559-.402l-.176-.146c-.367-.302-.816-.452-1.266-.452s-.898.15-1.266.452l-.176.146c-.347.292-.477.402-1.557.402-2.813 0-7-5.389-7-9.009 0-5.823 4.488-5.991 5-5.991 1.939 0 2.484.471 3.387 1.251l.323.276a1.995 1.995 0 0 0 2.58 0l.323-.276c.902-.78 1.447-1.251 3.387-1.251.512 0 5 .168 5 6 0 3.617-4.187 9-7 9"></path></svg>"#;
const ACTIVITY_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 0C5.373 0 0 5.372 0 12c0 6.627 5.373 12 12 12 6.628 0 12-5.373 12-12 0-6.628-5.372-12-12-12m9.949 11H17.05c.224-2.527 1.232-4.773 1.968-6.113A9.966 9.966 0 0 1 21.949 11M13 11V2.051a9.945 9.945 0 0 1 4.432 1.564c-.858 1.491-2.156 4.22-2.392 7.385H13zm-2 0H8.961c-.238-3.165-1.536-5.894-2.393-7.385A9.95 9.95 0 0 1 11 2.051V11zm0 2v8.949a9.937 9.937 0 0 1-4.432-1.564c.857-1.492 2.155-4.221 2.393-7.385H11zm4.04 0c.236 3.164 1.534 5.893 2.392 7.385A9.92 9.92 0 0 1 13 21.949V13h2.04zM4.982 4.887C5.718 6.227 6.726 8.473 6.951 11h-4.9a9.977 9.977 0 0 1 2.931-6.113M2.051 13h4.9c-.226 2.527-1.233 4.771-1.969 6.113A9.972 9.972 0 0 1 2.051 13m16.967 6.113c-.735-1.342-1.744-3.586-1.968-6.113h4.899a9.961 9.961 0 0 1-2.931 6.113"></path></svg>"#;
const PLACES_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6.5 12C5.122 12 4 13.121 4 14.5S5.122 17 6.5 17 9 15.879 9 14.5 7.878 12 6.5 12m0 3c-.275 0-.5-.225-.5-.5s.225-.5.5-.5.5.225.5.5-.225.5-.5.5M17.5 12c-1.378 0-2.5 1.121-2.5 2.5s1.122 2.5 2.5 2.5 2.5-1.121 2.5-2.5-1.122-2.5-2.5-2.5m0 3c-.275 0-.5-.225-.5-.5s.225-.5.5-.5.5.225.5.5-.225.5-.5.5"></path><path d="M22.482 9.494l-1.039-.346L21.4 9h.6c.552 0 1-.439 1-.992 0-.006-.003-.008-.003-.008H23c0-1-.889-2-1.984-2h-.642l-.731-1.717C19.262 3.012 18.091 2 16.764 2H7.236C5.909 2 4.738 3.012 4.357 4.283L3.626 6h-.642C1.889 6 1 7 1 8h.003S1 8.002 1 8.008C1 8.561 1.448 9 2 9h.6l-.043.148-1.039.346a2.001 2.001 0 0 0-1.359 2.097l.751 7.508a1 1 0 0 0 .994.901H3v1c0 1.103.896 2 2 2h2c1.104 0 2-.897 2-2v-1h6v1c0 1.103.896 2 2 2h2c1.104 0 2-.897 2-2v-1h1.096a.999.999 0 0 0 .994-.901l.751-7.508a2.001 2.001 0 0 0-1.359-2.097M6.273 4.857C6.402 4.43 6.788 4 7.236 4h9.527c.448 0 .834.43.963.857L19.313 9H4.688l1.585-4.143zM7 21H5v-1h2v1zm12 0h-2v-1h2v1zm2.189-3H2.811l-.662-6.607L3 11h18l.852.393L21.189 18z"></path></svg>"#;
const OBJECTS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 0a9 9 0 0 0-5 16.482V21s2.035 3 5 3 5-3 5-3v-4.518A9 9 0 0 0 12 0zm0 2c3.86 0 7 3.141 7 7s-3.14 7-7 7-7-3.141-7-7 3.14-7 7-7zM9 17.477c.94.332 1.946.523 3 .523s2.06-.19 3-.523v.834c-.91.436-1.925.689-3 .689a6.924 6.924 0 0 1-3-.69v-.833zm.236 3.07A8.854 8.854 0 0 0 12 21c.965 0 1.888-.167 2.758-.451C14.155 21.173 13.153 22 12 22c-1.102 0-2.117-.789-2.764-1.453z"></path><path d="M14.745 12.449h-.004c-.852-.024-1.188-.858-1.577-1.824-.421-1.061-.703-1.561-1.182-1.566h-.009c-.481 0-.783.497-1.235 1.537-.436.982-.801 1.811-1.636 1.791l-.276-.043c-.565-.171-.853-.691-1.284-1.794-.125-.313-.202-.632-.27-.913-.051-.213-.127-.53-.195-.634C7.067 9.004 7.039 9 6.99 9A1 1 0 0 1 7 7h.01c1.662.017 2.015 1.373 2.198 2.134.486-.981 1.304-2.058 2.797-2.075 1.531.018 2.28 1.153 2.731 2.141l.002-.008C14.944 8.424 15.327 7 16.979 7h.032A1 1 0 1 1 17 9h-.011c-.149.076-.256.474-.319.709a6.484 6.484 0 0 1-.311.951c-.429.973-.79 1.789-1.614 1.789"></path></svg>"#;
const SYMBOLS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M0 0h11v2H0zM4 11h3V6h4V4H0v2h4zM15.5 17c1.381 0 2.5-1.116 2.5-2.493s-1.119-2.493-2.5-2.493S13 13.13 13 14.507 14.119 17 15.5 17m0-2.986c.276 0 .5.222.5.493 0 .272-.224.493-.5.493s-.5-.221-.5-.493.224-.493.5-.493M21.5 19.014c-1.381 0-2.5 1.116-2.5 2.493S20.119 24 21.5 24s2.5-1.116 2.5-2.493-1.119-2.493-2.5-2.493m0 2.986a.497.497 0 0 1-.5-.493c0-.271.224-.493.5-.493s.5.222.5.493a.497.497 0 0 1-.5.493M22 13l-9 9 1.513 1.5 8.99-9.009zM17 11c2.209 0 4-1.119 4-2.5V2s.985-.161 1.498.949C23.01 4.055 23 6 23 6s1-1.119 1-3.135C24-.02 21 0 21 0h-2v6.347A5.853 5.853 0 0 0 17 6c-2.209 0-4 1.119-4 2.5s1.791 2.5 4 2.5M10.297 20.482l-1.475-1.585a47.54 47.54 0 0 1-1.442 1.129c-.307-.288-.989-1.016-2.045-2.183.902-.836 1.479-1.466 1.729-1.892s.376-.871.376-1.336c0-.592-.273-1.178-.818-1.759-.546-.581-1.329-.871-2.349-.871-1.008 0-1.79.293-2.344.879-.556.587-.832 1.181-.832 1.784 0 .813.419 1.748 1.256 2.805-.847.614-1.444 1.208-1.794 1.784a3.465 3.465 0 0 0-.523 1.833c0 .857.308 1.56.924 2.107.616.549 1.423.823 2.42.823 1.173 0 2.444-.379 3.813-1.137L8.235 24h2.819l-2.09-2.383 1.333-1.135zm-6.736-6.389a1.02 1.02 0 0 1 .73-.286c.31 0 .559.085.747.254a.849.849 0 0 1 .283.659c0 .518-.419 1.112-1.257 1.784-.536-.651-.805-1.231-.805-1.742a.901.901 0 0 1 .302-.669M3.74 22c-.427 0-.778-.116-1.057-.349-.279-.232-.418-.487-.418-.766 0-.594.509-1.288 1.527-2.083.968 1.134 1.717 1.946 2.248 2.438-.921.507-1.686.76-2.3.76"></path></svg>"#;
const FLAGS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M0 0l6.084 24H8L1.916 0zM21 5h-4l-1-4H4l3 12h3l1 4h13L21 5zM6.563 3h7.875l2 8H8.563l-2-8zm8.832 10l-2.856 1.904L12.063 13h3.332zM19 13l-1.5-6h1.938l2 8H16l3-2z"></path></svg>"#;

const EMOJI_NAV: [(&str, &str, &str); 9] = [
    ("frequent", "Frequently used", FREQUENT_ICON),
    ("people", "Smileys & People", PEOPLE_ICON),
    ("nature", "Animals & Nature", NATURE_ICON),
    ("foods", "Food & Drink", FOODS_ICON),
    ("activity", "Activity", ACTIVITY_ICON),
    ("places", "Travel & Places", PLACES_ICON),
    ("objects", "Objects", OBJECTS_ICON),
    ("symbols", "Symbols", SYMBOLS_ICON),
    ("flags", "Flags", FLAGS_ICON),
];

pub fn cached_emoji_data() -> Option<Vec<EmojiCategory>> {
    EMOJI_CACHE.with(|cache| cache.borrow().clone())
}

async fn fetch_emoji_data(client: WebClient) -> Result<Vec<EmojiCategory>, String> {
    if let Some(cached) = cached_emoji_data() {
        return Ok(cached);
    }
    let raw = match client
        .get_cbor_asset::<RawEmojiData>("/assets/emoji-data.cbor")
        .await
    {
        Ok(raw) => raw,
        Err(cbor_error) => {
            if cfg!(debug_assertions) {
                web_sys::console::log_1(
                    &format!(
                        "[wire] emoji cbor asset unavailable ({}); falling back to json",
                        cbor_error.message
                    )
                    .into(),
                );
            }
            client
                .get_json::<RawEmojiData>("/assets/emoji-data.json")
                .await
                .map_err(|error| error.message)?
        }
    };
    let mut remaining = raw.emojis;
    let mut categories = Vec::new();
    for category in &raw.categories {
        let mut entries = Vec::new();
        for id in &category.emojis {
            if let Some(emoji) = remaining.remove(id)
                && let Some(entry) = build_entry(id, emoji)
            {
                entries.push(entry);
            }
        }
        if !entries.is_empty() {
            categories.push(EmojiCategory {
                id: category.id.clone(),
                label: category_label(&category.id).to_owned(),
                emojis: entries,
            });
        }
    }
    for (id, emoji) in remaining {
        if let Some(entry) = build_entry(&id, emoji)
            && let Some(last) = categories.last_mut()
        {
            last.emojis.push(entry);
        }
    }
    if categories.is_empty() {
        return Err("No emoji data available".to_owned());
    }
    EMOJI_CACHE.with(|cache| *cache.borrow_mut() = Some(categories.clone()));
    Ok(categories)
}

fn build_entry(id: &str, emoji: RawEmoji) -> Option<EmojiEntry> {
    let skins: Vec<String> = emoji
        .skins
        .into_iter()
        .map(|skin| skin.native)
        .filter(|native| !native.is_empty())
        .collect();
    let native = skins.first()?.clone();
    Some(EmojiEntry {
        id: id.to_owned(),
        native,
        name: emoji.name,
        keywords: emoji.keywords,
        skins,
    })
}

fn category_label(id: &str) -> &'static str {
    match id {
        "people" => "Smileys & People",
        "nature" => "Animals & Nature",
        "foods" => "Food & Drink",
        "activity" => "Activity",
        "places" => "Travel & Places",
        "objects" => "Objects",
        "symbols" => "Symbols",
        "flags" => "Flags",
        "frequent" => "Frequently used",
        "search" => "Search Results",
        _ => "Emoji",
    }
}

fn emoji_native(entry: &EmojiEntry, skin: usize) -> String {
    let index = skin
        .saturating_sub(1)
        .min(entry.skins.len().saturating_sub(1));
    entry
        .skins
        .get(index)
        .cloned()
        .unwrap_or_else(|| entry.native.clone())
}

fn find_entry<'a>(categories: &'a [EmojiCategory], id: &str) -> Option<&'a EmojiEntry> {
    categories
        .iter()
        .flat_map(|category| category.emojis.iter())
        .find(|entry| entry.id == id)
}

fn ensure_frequent(categories: &[EmojiCategory]) -> Vec<EmojiEntry> {
    FREQUENT_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.is_empty() {
            for id in DEFAULT_FREQUENT {
                if let Some(entry) = find_entry(categories, id) {
                    cache.push(entry.clone());
                }
            }
        }
        cache.clone()
    })
}

fn remember_frequent(entry: &EmojiEntry) -> Vec<EmojiEntry> {
    FREQUENT_CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        cache.retain(|item| item.id != entry.id);
        cache.insert(0, entry.clone());
        cache.truncate(36);
        cache.clone()
    })
}

fn search_entries(categories: &[EmojiCategory], needle: &str) -> Vec<EmojiEntry> {
    if needle.is_empty() {
        return Vec::new();
    }
    let mut results = Vec::new();
    for category in categories {
        for emoji in &category.emojis {
            if emoji.name.to_lowercase().contains(needle)
                || emoji.id.to_lowercase().contains(needle)
                || emoji
                    .keywords
                    .iter()
                    .any(|keyword| keyword.to_lowercase().contains(needle))
            {
                results.push(emoji.clone());
            }
        }
    }
    results
}

fn scroll_to_category(id: &str) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Some(picker) = document.query_selector(".em-picker").ok().flatten() else {
        return;
    };
    let Some(scroll) = picker
        .query_selector(".em-scroll")
        .ok()
        .flatten()
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    else {
        return;
    };
    let Some(category) = document.get_element_by_id(&format!("em-category-{id}")) else {
        return;
    };
    let scroll_rect = scroll.get_bounding_client_rect();
    let category_rect = category.get_bounding_client_rect();
    let top = scroll.scroll_top() as f64 + (category_rect.top() - scroll_rect.top());
    scroll.set_scroll_top(top.round().max(0.0) as i32);
}

fn render_emoji_button(
    emoji: EmojiEntry,
    on_select: Callback<String>,
    preview: RwSignal<Option<EmojiEntry>>,
    frequent: RwSignal<Vec<EmojiEntry>>,
    skin: RwSignal<usize>,
    skin_menu_open: RwSignal<bool>,
) -> AnyView {
    let display_entry = emoji.clone();
    let click_entry = emoji.clone();
    let hover_entry = emoji.clone();
    let focus_entry = emoji.clone();
    let title = emoji.name.clone();
    let label = emoji.name.clone();
    view! {
        <button type="button"
            class="em-emoji-btn"
            aria-label=label
            title=title
            on:mouseenter=move |_| {
                skin_menu_open.set(false);
                preview.set(Some(hover_entry.clone()));
            }
            on:focus=move |_| preview.set(Some(focus_entry.clone()))
            on:mouseleave=move |_| preview.set(None)
            on:click=move |_| {
                let native = emoji_native(&click_entry, skin.get_untracked());
                on_select.run(native);
                frequent.set(remember_frequent(&click_entry));
                preview.set(Some(click_entry.clone()));
            }>
            <span class="em-emoji-bg" aria-hidden="true"></span>
            <span class="em-emoji">{move || emoji_native(&display_entry, skin.get())}</span>
        </button>
    }
    .into_any()
}

#[component]
pub fn EmojiPicker(#[prop(into)] on_select: Callback<String>) -> impl IntoView {
    let store = expect_context::<Store>();
    let cached = cached_emoji_data();
    let categories = RwSignal::new(cached.clone().unwrap_or_default());
    let loaded = RwSignal::new(cached.is_some());
    let failed = RwSignal::new(false);
    let query = RwSignal::new(String::new());
    let active = RwSignal::new(0usize);
    let skin = RwSignal::new(1usize);
    let skin_menu_open = RwSignal::new(false);
    let preview = RwSignal::new(Option::<EmojiEntry>::None);
    let frequent = RwSignal::new(Vec::<EmojiEntry>::new());
    let is_light = move || store.data.with(|data| data.state.is_light);

    Effect::new(move |_| {
        if loaded.get_untracked() {
            return;
        }
        let client = store.client();
        spawn_local(async move {
            match fetch_emoji_data(client).await {
                Ok(data) => {
                    categories.set(data);
                    loaded.set(true);
                }
                Err(_) => failed.set(true),
            }
        });
    });

    Effect::new(move |_| {
        if loaded.get() && frequent.get_untracked().is_empty() {
            let data = categories.get_untracked();
            frequent.set(ensure_frequent(&data));
        }
    });

    let on_nav_click = move |index: usize, id: &'static str| {
        active.set(index);
        skin_menu_open.set(false);
        if query.get_untracked().trim().is_empty() {
            scroll_to_category(id);
        } else {
            query.set(String::new());
            preview.set(None);
            Timeout::new(0, move || scroll_to_category(id)).forget();
        }
    };

    let frequent_section = move || {
        if !query.get().trim().is_empty() || !loaded.get() {
            return None;
        }
        let entries = frequent.get();
        Some(view! {
            <div class="em-category" data-id="frequent" id="em-category-frequent">
                <div class="em-sticky">"Frequently used"</div>
                <div class="em-grid">
                    {entries.into_iter().map(|entry| {
                        render_emoji_button(entry, on_select, preview, frequent, skin, skin_menu_open)
                    }).collect_view()}
                </div>
            </div>
        })
    };

    let scroll_content = move || {
        if !loaded.get() {
            if failed.get() {
                return view! { <div class="em-status">"Emoji data is unavailable."</div> }
                    .into_any();
            }
            return view! { <div class="em-status">"Loading emoji..."</div> }.into_any();
        }
        let needle = query.get().trim().to_lowercase();
        if !needle.is_empty() {
            let results = search_entries(&categories.get(), &needle);
            if results.is_empty() {
                return ().into_any();
            }
            return view! {
                <div class="em-category" data-id="search">
                    <div class="em-sticky">"Search Results"</div>
                    <div class="em-grid">
                        {results.into_iter().map(|entry| {
                            render_emoji_button(entry, on_select, preview, frequent, skin, skin_menu_open)
                        }).collect_view()}
                    </div>
                </div>
            }
            .into_any();
        }
        let cats = categories.get();
        view! {
            {cats.into_iter().map(|category| {
                let category_id = category.id.clone();
                let section_id = format!("em-category-{category_id}");
                let label = category.label.clone();
                view! {
                    <div class="em-category" data-id=category_id id=section_id>
                        <div class="em-sticky">{label}</div>
                        <div class="em-grid">
                            {category.emojis.into_iter().map(|entry| {
                                render_emoji_button(entry, on_select, preview, frequent, skin, skin_menu_open)
                            }).collect_view()}
                        </div>
                    </div>
                }
            }).collect_view()}
        }
        .into_any()
    };

    let preview_view = move || {
        let needle = query.get().trim().to_lowercase();
        let no_results = !needle.is_empty()
            && loaded.get()
            && search_entries(&categories.get(), &needle).is_empty();
        if no_results {
            return view! {
                <div class="em-preview-main">
                    <div class="em-preview-emoji">"😢"</div>
                    <div class="em-preview-text">
                        <div class="em-preview-title">"Oh no!"</div>
                        <div class="em-preview-subtitle">"That emoji couldn’t be found"</div>
                    </div>
                </div>
            }
            .into_any();
        }
        match preview.get() {
            Some(entry) => {
                let native = emoji_native(&entry, skin.get());
                let name = entry.name.clone();
                let subtitle = format!(":{}:", entry.id);
                view! {
                    <div class="em-preview-main">
                        <div class="em-preview-emoji">{native}</div>
                        <div class="em-preview-text">
                            <div class="em-preview-title">{name}</div>
                            <div class="em-preview-subtitle">{subtitle}</div>
                        </div>
                    </div>
                }
                .into_any()
            }
            None => view! {
                <div class="em-preview-main">
                    <div class="em-preview-emoji">"☝️"</div>
                    <div class="em-preview-text">
                        <div class="em-preview-placeholder">"Pick an emoji…"</div>
                    </div>
                </div>
                <div class="em-preview-skin">
                    <button type="button" class="em-skin-btn"
                        aria-label="Choose default skin tone" title="Choose default skin tone"
                        on:click=move |_| skin_menu_open.update(|open| *open = !*open)>
                        <span class=move || format!("em-skin-dot em-skin-tone-{}", skin.get())></span>
                    </button>
                    {move || if skin_menu_open.get() {
                        Some(view! {
                            <div class="em-skin-menu" role="radiogroup" aria-label="Choose default skin tone">
                                {SKIN_TONES.iter().map(|(label, value)| {
                                    let value = *value;
                                    let label = *label;
                                    view! {
                                        <button type="button" class="em-skin-option"
                                            role="radio"
                                            aria-checked=move || if skin.get() == value { "true" } else { "false" }
                                            on:click=move |_| {
                                                skin.set(value);
                                                skin_menu_open.set(false);
                                            }>
                                            <span class=format!("em-skin-dot em-skin-tone-{value}")></span>
                                            <span class="em-skin-label">{label}</span>
                                        </button>
                                    }
                                }).collect_view()}
                            </div>
                        })
                    } else { None }}
                </div>
            }
            .into_any(),
        }
    };

    view! {
        <div class="em-picker"
            data-theme=move || if is_light() { "light" } else { "dark" }
            on:mousedown=move |ev: web_sys::MouseEvent| {
                if skin_menu_open.get_untracked() {
                    let inside = ev
                        .target()
                        .and_then(|target| target.dyn_into::<web_sys::Element>().ok())
                        .and_then(|element| element.closest(".em-skin-menu, .em-skin-btn").ok().flatten())
                        .is_some();
                    if !inside {
                        skin_menu_open.set(false);
                    }
                }
            }>
            <nav class="em-nav" aria-label="Emoji categories">
                <div class="em-nav-row">
                    {EMOJI_NAV.iter().enumerate().map(|(index, (id, label, icon))| {
                        let id = *id;
                        let label = *label;
                        let icon = *icon;
                        view! {
                            <button type="button" class="em-nav-btn"
                                aria-label=label title=label
                                aria-selected=move || {
                                    if active.get() == index && query.get().trim().is_empty() {
                                        "true"
                                    } else {
                                        "false"
                                    }
                                }
                                on:click=move |_| on_nav_click(index, id)>
                                <span class="em-nav-icon" inner_html=icon></span>
                            </button>
                        }
                    }).collect_view()}
                    {move || if query.get().trim().is_empty() {
                        Some(view! {
                            <div class="em-nav-bar"
                                style=move || format!("transform: translateX({}%);", active.get() as f64 * 100.0)>
                            </div>
                        })
                    } else { None }}
                </div>
            </nav>
            <div class="em-search-wrap">
                <div class="em-spacer"></div>
                <div class="em-search-row">
                    <div class="em-search">
                        <input type="search" class="em-search-input" placeholder="Search" autocomplete="off"
                            prop:value=move || query.get()
                            on:input=move |ev| {
                                query.set(crate::ui::input_value(&ev));
                                preview.set(None);
                                skin_menu_open.set(false);
                            } />
                        <span class="em-search-icon" inner_html=SEARCH_LOUPE_ICON></span>
                        {move || if query.get().is_empty() {
                            None
                        } else {
                            Some(view! {
                                <button type="button" class="em-search-delete"
                                    aria-label="Clear search" title="Clear search"
                                    on:click=move |_| {
                                        query.set(String::new());
                                        preview.set(None);
                                        active.set(0);
                                    }>
                                    <span inner_html=SEARCH_DELETE_ICON></span>
                                </button>
                            })
                        }}
                    </div>
                </div>
            </div>
            <div class="em-scroll">
                {frequent_section}
                {move || scroll_content()}
            </div>
            <div class="em-preview">
                {move || preview_view()}
            </div>
        </div>
    }
}

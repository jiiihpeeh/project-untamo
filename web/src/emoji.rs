use std::cell::RefCell;
use std::collections::BTreeMap;

use leptos::prelude::*;
use serde::Deserialize;
use wasm_bindgen_futures::spawn_local;

use crate::api::WebClient;
use crate::state::Store;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmojiEntry {
    pub native: String,
    pub name: String,
    pub keywords: Vec<String>,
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
    static EMOJI_CACHE: RefCell<Option<Vec<EmojiEntry>>> = const { RefCell::new(None) };
}

pub fn cached_emoji_data() -> Option<Vec<EmojiEntry>> {
    EMOJI_CACHE.with(|cache| cache.borrow().clone())
}

async fn fetch_emoji_data(client: WebClient) -> Result<Vec<EmojiEntry>, String> {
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
    let mut entries = Vec::new();
    for category in &raw.categories {
        for id in &category.emojis {
            if let Some(emoji) = remaining.remove(id) {
                push_entry(&mut entries, emoji);
            }
        }
    }
    for (_, emoji) in remaining {
        push_entry(&mut entries, emoji);
    }
    if entries.is_empty() {
        return Err("No emoji data available".to_owned());
    }
    EMOJI_CACHE.with(|cache| *cache.borrow_mut() = Some(entries.clone()));
    Ok(entries)
}

fn push_entry(entries: &mut Vec<EmojiEntry>, emoji: RawEmoji) {
    let Some(native) = emoji
        .skins
        .into_iter()
        .find_map(|skin| (!skin.native.is_empty()).then_some(skin.native))
    else {
        return;
    };
    entries.push(EmojiEntry {
        native,
        name: emoji.name,
        keywords: emoji.keywords,
    });
}

#[component]
pub fn EmojiPicker(#[prop(into)] on_select: Callback<String>) -> impl IntoView {
    let store = expect_context::<Store>();
    let entries = RwSignal::new(cached_emoji_data().unwrap_or_default());
    let loaded = RwSignal::new(cached_emoji_data().is_some());
    let failed = RwSignal::new(false);
    let query = RwSignal::new(String::new());

    Effect::new(move |_| {
        if loaded.get_untracked() {
            return;
        }
        let client = store.client();
        spawn_local(async move {
            match fetch_emoji_data(client).await {
                Ok(data) => {
                    entries.set(data);
                    loaded.set(true);
                }
                Err(_) => failed.set(true),
            }
        });
    });

    let filtered = move || {
        let needle = query.get().trim().to_lowercase();
        let all = entries.get();
        if needle.is_empty() {
            return all.into_iter().take(240).collect::<Vec<_>>();
        }
        all.into_iter()
            .filter(|emoji| {
                emoji.name.to_lowercase().contains(&needle)
                    || emoji
                        .keywords
                        .iter()
                        .any(|keyword| keyword.to_lowercase().contains(&needle))
            })
            .take(240)
            .collect::<Vec<_>>()
    };

    view! {
        <div class="p-2 rounded-box border border-base-300 bg-base-100 shadow" style="width: 100%;">
            <input class="input input-bordered w-full mb-2" type="text" placeholder="Search emoji"
                prop:value=move || query.get()
                on:input=move |ev| query.set(crate::ui::input_value(&ev)) />
            {move || if failed.get() {
                Some(view! { <div class="text-xs opacity-70">"Emoji data is unavailable."</div> })
            } else if !loaded.get() {
                Some(view! { <div class="text-xs opacity-70">"Loading emoji..."</div> })
            } else {
                None
            }}
            <div style="display: grid; grid-template-columns: repeat(8, minmax(0, 1fr)); gap: 2px; max-height: 220px; overflow-y: auto;">
                {move || filtered().into_iter().map(|emoji| {
                    let native = emoji.native.clone();
                    let title = if emoji.name.is_empty() {
                        native.clone()
                    } else {
                        emoji.name.clone()
                    };
                    view! {
                        <button type="button" class="btn btn-ghost btn-sm"
                            style="padding: 2px; font-size: 20px; line-height: 1;"
                            title=title
                            on:click=move |_| on_select.run(native.clone())>
                            {emoji.native}
                        </button>
                    }
                }).collect_view()}
            </div>
        </div>
    }
}

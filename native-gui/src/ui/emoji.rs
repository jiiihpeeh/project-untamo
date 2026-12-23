use eframe::egui::{self, Color32, Context, Id, Margin, Order, RichText, ScrollArea, Stroke};

use crate::app::UntamoApp;
use crate::ui::state::EmojiTarget;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets::{self, ButtonSize, ButtonVariant};
use untamo_core::domain::capitalize;

// Compiled at build time from backend/public/assets/emoji-data.json:
// sorted static emoji structs plus category index tables. No runtime JSON
// download or deserialization is needed to open the picker.
mod compiled {
    include!(concat!(env!("OUT_DIR"), "/emoji_data.rs"));
}
use compiled::{CATEGORIES, EMOJIS};

const SEARCH_SEPARATOR: char = '\u{1f}';

fn search(category: usize, query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        if let Some(category) = CATEGORIES.get(category) {
            category
                .emojis
                .iter()
                .copied()
                .filter(|&index| index < EMOJIS.len())
                .collect()
        } else {
            (0..EMOJIS.len()).collect()
        }
    } else {
        EMOJIS
            .iter()
            .enumerate()
            .filter(|(_, emoji)| {
                emoji
                    .search
                    .split(SEARCH_SEPARATOR)
                    .any(|field| field.contains(&query))
            })
            .map(|(index, _)| index)
            .collect()
    }
}

fn category_results(category: usize) -> Vec<usize> {
    if let Some(category) = CATEGORIES.get(category) {
        category.emojis.to_vec()
    } else {
        (0..EMOJIS.len()).collect()
    }
}

struct SearchRequest {
    id: u64,
    category: usize,
    query: String,
}

struct SearchResponse {
    id: u64,
    category: usize,
    query: String,
    results: Vec<usize>,
}

/// Background emoji search worker. The UI thread sends category/query
/// requests, the worker debounces rapid keystrokes, filters the compiled
/// static emoji table, and returns only the latest result. Rendering remains
/// on the main thread (egui is single-threaded).
pub(crate) struct EmojiSearch {
    sender: std::sync::mpsc::Sender<SearchRequest>,
    receiver: std::sync::mpsc::Receiver<SearchResponse>,
}

impl EmojiSearch {
    pub(crate) fn new(ctx: &Context) -> Self {
        let (sender, request_rx) = std::sync::mpsc::channel::<SearchRequest>();
        let (response_tx, receiver) = std::sync::mpsc::channel::<SearchResponse>();
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new()
            .name("emoji-search".to_owned())
            .spawn(move || {
                while let Ok(mut request) = request_rx.recv() {
                    // Debounce rapid typing: wait for a quiet period and keep
                    // only the newest pending query.
                    loop {
                        match request_rx.recv_timeout(std::time::Duration::from_millis(70)) {
                            Ok(newer) => request = newer,
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
                            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                        }
                    }
                    let results = search(request.category, &request.query);
                    let response = SearchResponse {
                        id: request.id,
                        category: request.category,
                        query: request.query,
                        results,
                    };
                    if response_tx.send(response).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
        Self { sender, receiver }
    }

    fn request(&self, id: u64, category: usize, query: String) {
        let _ = self.sender.send(SearchRequest {
            id,
            category,
            query,
        });
    }

    fn poll(&self) -> Option<SearchResponse> {
        self.receiver.try_recv().ok()
    }
}

const PREWARM_EMOJI_COUNT: usize = 72;

/// First visible screen of the default category (9 columns x 8 rows).
fn prewarm_emojis() -> &'static [usize] {
    CATEGORIES
        .first()
        .map(|category| {
            let count = category.emojis.len().min(PREWARM_EMOJI_COUNT);
            &category.emojis[..count]
        })
        .unwrap_or(&[])
}

impl UntamoApp {
    /// Incrementally warm egui's font atlas with the first visible emoji page
    /// during idle frames. Glyph atlas mutation must stay on the egui pass
    /// thread; spreading it one glyph per frame avoids a first-open
    /// rasterization spike.
    pub(crate) fn tick_emoji_prewarm(&mut self, ctx: &Context) {
        if cfg!(target_os = "android") {
            // Android color emoji glyphs are large bitmap atlas entries; do
            // not grow the atlas on the alarms screen before the picker is
            // opened. Visible glyphs still rasterize on demand.
            return;
        }
        if self.desktop_hidden || self.emoji.picker_open {
            return;
        }
        if !matches!(
            self.session,
            untamo_core::models::SessionStatus::Valid | untamo_core::models::SessionStatus::Guest
        ) || self.route != crate::ui::state::Route::Alarms
        {
            return;
        }
        let targets = prewarm_emojis();
        if self.emoji_warm_next >= targets.len() {
            return;
        }
        let Some(&emoji_index) = targets.get(self.emoji_warm_next) else {
            return;
        };
        let Some(emoji) = EMOJIS.get(emoji_index) else {
            self.emoji_warm_next = targets.len();
            return;
        };
        let native = emoji.native.to_owned();
        let color = self.palette(ctx).base_content;
        let font = egui::FontId::proportional(24.0);
        ctx.fonts_mut(|fonts| {
            let _ = fonts.layout_no_wrap(native, font, color);
        });
        self.emoji_warm_next += 1;
        if self.emoji_warm_next < targets.len() {
            ctx.request_repaint_after(std::time::Duration::from_millis(20));
        }
    }

    pub(crate) fn poll_emoji_search(&mut self) {
        while let Some(response) = self.emoji_search.poll() {
            let current_query = self.emoji.search.trim().to_lowercase();
            if response.id == self.emoji.search_request_id
                && response.category == self.emoji.category
                && response.query == current_query
            {
                self.emoji.results = response.results;
                self.emoji.results_key = Some((response.category, response.query));
            }
        }
    }

    pub(crate) fn toggle_emoji_picker(&mut self, target: EmojiTarget, anchor: egui::Rect) {
        if self.emoji.picker_open && self.emoji.target == Some(target) {
            self.emoji.picker_open = false;
            self.emoji.target = None;
            self.emoji.anchor = None;
            return;
        }
        self.open_emoji_picker(target, anchor);
    }

    pub(crate) fn open_emoji_picker(&mut self, target: EmojiTarget, anchor: egui::Rect) {
        self.emoji.target = Some(target);
        self.emoji.anchor = Some(anchor);
        self.emoji.picker_open = true;
    }

    fn close_emoji_picker(&mut self) {
        self.emoji.picker_open = false;
        self.emoji.target = None;
        self.emoji.anchor = None;
    }

    fn append_emoji(&mut self, native: &str) {
        match self.emoji.target {
            Some(EmojiTarget::AlarmLabel) if self.alarm_editor.open => {
                self.alarm_editor.alarm.label.push_str(native);
            }
            Some(EmojiTarget::DeviceAddName) if self.add_device.open => {
                self.add_device.name.push_str(native);
            }
            Some(EmojiTarget::DeviceEditName) if self.edit_device.open => {
                self.edit_device.name.push_str(native);
            }
            _ => {}
        }
    }

    pub(crate) fn show_emoji_picker_modal(&mut self, ctx: &Context, p: &Palette) {
        if !self.emoji.picker_open {
            return;
        }
        let parent_open = match self.emoji.target {
            Some(EmojiTarget::AlarmLabel) => self.alarm_editor.open,
            Some(EmojiTarget::DeviceAddName) => self.add_device.open,
            Some(EmojiTarget::DeviceEditName) => self.edit_device.open,
            None => false,
        };
        if !parent_open {
            self.close_emoji_picker();
            return;
        }
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.close_emoji_picker();
            return;
        }

        let screen = ctx.content_rect();
        let inner_width = 340.0_f32.min((screen.width() - 16.0 - 26.0).max(220.0));
        let outer_width = inner_width + 26.0;
        let anchor = self.emoji.anchor.unwrap_or_else(|| {
            egui::Rect::from_min_size(
                screen.center() - egui::vec2(inner_width / 2.0, 140.0),
                egui::vec2(inner_width, 40.0),
            )
        });
        let x = anchor
            .left()
            .min(screen.right() - 8.0 - outer_width)
            .max(screen.left() + 8.0);
        let pos = egui::pos2(x, anchor.bottom() + 6.0);

        let close = egui::Area::new(Id::unique("emoji-picker"))
            .order(Order::Foreground)
            .fixed_pos(pos)
            .constrain_to(screen)
            .show(ctx, |ui| {
                let frame = egui::Frame::new()
                    .fill(p.base_100)
                    .stroke(Stroke::new(1.0, p.border()))
                    .corner_radius(8)
                    .inner_margin(Margin::same(12))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 8],
                        blur: 22,
                        spread: 0,
                        color: Color32::from_black_alpha(80),
                    });
                frame
                    .show(ui, |ui| {
                        ui.set_width(inner_width);
                        let close = widgets::modal_header(ui, p, "Emoji", 18.0);
                        widgets::text_input(
                            ui,
                            p,
                            &mut self.emoji.search,
                            "Search emoji",
                            false,
                            inner_width,
                            "Search emoji",
                        );
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            for (index, category) in CATEGORIES.iter().enumerate() {
                                let selected = self.emoji.category == index
                                    && self.emoji.search.trim().is_empty();
                                let variant = if selected {
                                    ButtonVariant::Primary
                                } else {
                                    ButtonVariant::Ghost
                                };
                                let label = capitalize(&category.id.replace('_', " "));
                                if widgets::button(ui, p, label, variant, ButtonSize::Xs).clicked()
                                {
                                    self.emoji.category = index;
                                    self.emoji.search.clear();
                                }
                            }
                        });
                        ui.separator();
                        let query_key = self.emoji.search.trim().to_lowercase();
                        let key = (self.emoji.category, query_key.clone());
                        if query_key.is_empty() {
                            // Category lists are already precomputed index
                            // tables; no search work is needed.
                            if self.emoji.search_request_key.take().is_some() {
                                self.emoji.search_request_id =
                                    self.emoji.search_request_id.wrapping_add(1);
                            }
                            if self.emoji.results_key.as_ref() != Some(&key) {
                                self.emoji.results = category_results(self.emoji.category);
                                self.emoji.results_key = Some(key);
                            }
                        } else if self.emoji.search_request_key.as_ref() != Some(&key) {
                            self.emoji.search_request_id =
                                self.emoji.search_request_id.wrapping_add(1);
                            let id = self.emoji.search_request_id;
                            self.emoji.search_request_key = Some(key);
                            self.emoji_search
                                .request(id, self.emoji.category, query_key);
                        }
                        // Keep the popup under the input; shrink the emoji grid
                        // when the field sits near the bottom of the window.
                        let bottom_limit = screen.bottom() - 8.0 - 12.0 - 1.0;
                        let available = (bottom_limit - ui.cursor().min.y).max(80.0);
                        let scroll_height = available.min(280.0);
                        let results = &self.emoji.results;
                        if results.is_empty() {
                            ScrollArea::vertical()
                                .id_salt("emoji-scroll")
                                .max_height(scroll_height)
                                .min_scrolled_height(scroll_height)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("No emojis found")
                                            .font(theme::regular_font(14.0))
                                            .color(p.muted_text()),
                                    );
                                });
                        } else {
                            const ITEM_SIZE: f32 = 34.0;
                            const ITEM_GAP: f32 = 2.0;
                            const ROW_HEIGHT: f32 = ITEM_SIZE;
                            let columns = (((inner_width - 12.0) + ITEM_GAP)
                                / (ITEM_SIZE + ITEM_GAP))
                                .floor()
                                .max(1.0) as usize;
                            let total_rows = results.len().div_ceil(columns);
                            ui.spacing_mut().item_spacing.y = ITEM_GAP;
                            let mut picked: Option<usize> = None;
                            ScrollArea::vertical()
                                .id_salt("emoji-scroll")
                                .max_height(scroll_height)
                                .min_scrolled_height(scroll_height)
                                .auto_shrink([false, true])
                                .show_rows(ui, ROW_HEIGHT, total_rows, |ui, row_range| {
                                    for row in row_range {
                                        ui.allocate_ui_with_layout(
                                            egui::vec2(ui.available_width(), ITEM_SIZE),
                                            egui::Layout::left_to_right(egui::Align::Min),
                                            |ui| {
                                                ui.spacing_mut().item_spacing =
                                                    egui::vec2(ITEM_GAP, 0.0);
                                                for col in 0..columns {
                                                    let index = row * columns + col;
                                                    let Some(&emoji_index) = results.get(index)
                                                    else {
                                                        break;
                                                    };
                                                    let emoji = &EMOJIS[emoji_index];
                                                    let button = egui::Button::new(
                                                        RichText::new(emoji.native)
                                                            .font(egui::FontId::proportional(24.0))
                                                            .color(p.base_content),
                                                    )
                                                    .frame(false)
                                                    .min_size(egui::vec2(ITEM_SIZE, ITEM_SIZE));
                                                    let response = ui.add(button);
                                                    if response.clicked() {
                                                        picked = Some(emoji_index);
                                                    }
                                                    if response.hovered() && !emoji.name.is_empty()
                                                    {
                                                        response.on_hover_text(emoji.name);
                                                    }
                                                }
                                            },
                                        );
                                    }
                                });
                            if let Some(index) = picked {
                                let native = EMOJIS[index].native.to_owned();
                                self.append_emoji(&native);
                            }
                        }
                        close
                    })
                    .inner
            })
            .inner;
        if close {
            self.close_emoji_picker();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiled_emoji_data_is_available_immediately() {
        assert_eq!(EMOJIS.len(), 1849);
        assert_eq!(CATEGORIES.len(), 8);
        assert_eq!(CATEGORIES[0].id, "people");
        assert!(
            CATEGORIES[0]
                .emojis
                .iter()
                .any(|&index| EMOJIS[index].native == "💯")
        );
        assert!(EMOJIS.iter().all(|emoji| !emoji.native.is_empty()));
    }

    #[test]
    fn compiled_search_matches_id_name_and_keywords() {
        let by_id = search(0, "thumbsup");
        assert!(by_id.iter().any(|&index| EMOJIS[index].native == "👍"));
        let by_name = search(0, "Hundred Points");
        assert!(by_name.iter().any(|&index| EMOJIS[index].native == "💯"));
        let by_keyword = search(0, "score");
        assert!(by_keyword.iter().any(|&index| EMOJIS[index].native == "💯"));
        let all = search(usize::MAX, "");
        assert_eq!(all.len(), EMOJIS.len());
        assert!(search(0, "definitely-not-an-emoji-xyz").is_empty());
    }

    #[test]
    fn background_search_debounces_and_returns_latest_request() {
        let worker = EmojiSearch::new(&Context::default());
        worker.request(1, 0, "a".to_owned());
        worker.request(2, 0, "Hundred Points".to_owned());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let response = loop {
            if let Some(response) = worker.poll() {
                break response;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "background emoji search timed out"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        assert_eq!(response.id, 2);
        assert_eq!(response.query, "Hundred Points");
        assert!(
            response
                .results
                .iter()
                .any(|&index| EMOJIS[index].native == "💯")
        );
    }
}

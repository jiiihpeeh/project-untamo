//! Context menu and editing helpers for every text field (`text_input` and
//! `text_area`).
//!
//! egui's `TextEdit` already handles the standard keyboard shortcuts on
//! desktop (Cut/Copy/Paste through egui-winit, Select All, Undo/Redo,
//! word-wise deletion and selection movement). This module adds the matching
//! right-click / long-press / Shift+F10 context menu and applies the actions
//! through the same persisted `TextEditState`, including cross-platform
//! clipboard access (OS clipboard on desktop, Android ClipboardManager via
//! JNI on Android).

use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::{
    self, Color32, Context, Id, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use super::theme::{self, Palette};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TextAction {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

fn char_to_byte(text: &str, char_index: usize) -> usize {
    text.char_indices()
        .nth(char_index)
        .map(|(byte, _)| byte)
        .unwrap_or(text.len())
}

fn slice_chars(text: &str, start: usize, end: usize) -> &str {
    let start = char_to_byte(text, start);
    let end = char_to_byte(text, end);
    &text[start..end]
}

fn selection_range(state: &egui::text_edit::TextEditState, char_count: usize) -> (usize, usize) {
    state
        .cursor
        .char_range()
        .map(|range| {
            let sorted = range.as_sorted_char_range();
            (sorted.start.0.min(char_count), sorted.end.0.min(char_count))
        })
        .unwrap_or((char_count, char_count))
}

fn sanitize_insert_text(text: &str, multiline: bool) -> String {
    if multiline {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.replace("\r\n", " ").replace(['\n', '\r'], " ")
    }
}

/// Replace the selected character range with `insert`, returning the caret
/// placement after the inserted characters.
fn replace_selection(value: &mut String, start: usize, end: usize, insert: &str) -> CCursorRange {
    let char_count = value.chars().count();
    let start = start.min(char_count);
    let end = end.min(char_count).max(start);
    let byte_start = char_to_byte(value, start);
    let byte_end = char_to_byte(value, end);
    let mut next =
        String::with_capacity(value.len().saturating_sub(byte_end - byte_start) + insert.len());
    next.push_str(&value[..byte_start]);
    next.push_str(insert);
    next.push_str(&value[byte_end..]);
    *value = next;
    CCursorRange::one(CCursor::new(start + insert.chars().count()))
}

fn load_state(ctx: &Context, id: Id) -> egui::text_edit::TextEditState {
    egui::TextEdit::load_state(ctx, id).unwrap_or_default()
}

fn current_range(state: &egui::text_edit::TextEditState, char_count: usize) -> CCursorRange {
    state
        .cursor
        .char_range()
        .unwrap_or_else(|| CCursorRange::one(CCursor::new(char_count)))
}

fn apply_undo_redo(ctx: &Context, id: Id, value: &mut String, redo: bool) -> bool {
    let mut state = load_state(ctx, id);
    let range = current_range(&state, value.chars().count());
    let current = (range, value.clone());
    let mut undoer = state.undoer();
    let next = if redo {
        undoer.redo(&current).cloned()
    } else {
        undoer.undo(&current).cloned()
    };
    state.set_undoer(undoer);
    if let Some((new_range, new_value)) = next {
        *value = new_value;
        state.cursor.set_char_range(Some(new_range));
        egui::TextEdit::store_state(ctx, id, state);
        true
    } else {
        false
    }
}

fn apply_copy(ctx: &Context, id: Id, value: &str) -> bool {
    let state = load_state(ctx, id);
    let char_count = value.chars().count();
    let (start, end) = selection_range(&state, char_count);
    if end <= start {
        return false;
    }
    crate::platform::copy_text(ctx, slice_chars(value, start, end).to_owned());
    false
}

fn apply_cut(ctx: &Context, id: Id, value: &mut String, password: bool) -> bool {
    if password {
        return false;
    }
    let mut state = load_state(ctx, id);
    let char_count = value.chars().count();
    let (start, end) = selection_range(&state, char_count);
    if end <= start {
        return false;
    }
    let selected = slice_chars(value, start, end).to_owned();
    let range = current_range(&state, char_count);
    let mut undoer = state.undoer();
    undoer.add_undo(&(range, value.clone()));
    state.set_undoer(undoer);
    crate::platform::copy_text(ctx, selected);
    let new_range = replace_selection(value, start, end, "");
    state.cursor.set_char_range(Some(new_range));
    egui::TextEdit::store_state(ctx, id, state);
    true
}

fn apply_paste(ctx: &Context, id: Id, value: &mut String, raw_text: &str, multiline: bool) -> bool {
    let insert = sanitize_insert_text(raw_text, multiline);
    if insert.is_empty() {
        return false;
    }
    let mut state = load_state(ctx, id);
    let char_count = value.chars().count();
    let (start, end) = selection_range(&state, char_count);
    let range = current_range(&state, char_count);
    let mut undoer = state.undoer();
    undoer.add_undo(&(range, value.clone()));
    state.set_undoer(undoer);
    let new_range = replace_selection(value, start, end, &insert);
    state.cursor.set_char_range(Some(new_range));
    egui::TextEdit::store_state(ctx, id, state);
    true
}

fn apply_select_all(ctx: &Context, id: Id, value: &str) -> bool {
    let mut state = load_state(ctx, id);
    state
        .cursor
        .set_char_range(Some(CCursorRange::select_all_str(value)));
    egui::TextEdit::store_state(ctx, id, state);
    false
}

fn context_menu_frame(p: &Palette) -> egui::Frame {
    egui::Frame::new()
        .fill(p.base_100)
        .stroke(Stroke::new(1.0, p.border()))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(4))
        .shadow(egui::epaint::Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(70),
        })
}

fn menu_separator(ui: &mut Ui, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    let y = rect.center().y;
    ui.painter().line_segment(
        [pos2(rect.left() + 6.0, y), pos2(rect.right() - 6.0, y)],
        Stroke::new(1.0, p.border()),
    );
}

fn menu_item(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    shortcut: &str,
    enabled: bool,
    focus_first: bool,
) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if enabled && focus_first {
        response.request_focus();
    }
    let hovered = enabled && response.hovered();
    let focused = enabled && response.has_focus();
    if ui.is_rect_visible(rect) {
        if hovered || focused {
            ui.painter()
                .rect_filled(rect, egui::CornerRadius::same(4), p.base_200);
        }
        if focused {
            ui.painter().rect_stroke(
                rect,
                egui::CornerRadius::same(4),
                Stroke::new(1.0, p.primary),
                StrokeKind::Inside,
            );
        }
        let text_color = if enabled {
            p.base_content
        } else {
            p.disabled_fg
        };
        let shortcut_color = if enabled {
            p.muted_text()
        } else {
            p.disabled_fg
        };
        let label_galley =
            ui.painter()
                .layout_no_wrap(label.to_owned(), theme::regular_font(14.0), text_color);
        ui.painter().galley(
            pos2(
                rect.left() + 10.0,
                rect.center().y - label_galley.size().y / 2.0,
            ),
            label_galley,
            text_color,
        );
        let shortcut_galley = ui.painter().layout_no_wrap(
            shortcut.to_owned(),
            theme::regular_font(12.0),
            shortcut_color,
        );
        ui.painter().galley(
            pos2(
                rect.right() - 10.0 - shortcut_galley.size().x,
                rect.center().y - shortcut_galley.size().y / 2.0,
            ),
            shortcut_galley,
            shortcut_color,
        );
    }
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    enabled && response.clicked()
}

fn shortcuts(ctx: &Context) -> [&'static str; 6] {
    if matches!(ctx.os(), egui::os::OperatingSystem::Mac) {
        ["⌘Z", "⇧⌘Z", "⌘X", "⌘C", "⌘V", "⌘A"]
    } else {
        ["Ctrl+Z", "Ctrl+Y", "Ctrl+X", "Ctrl+C", "Ctrl+V", "Ctrl+A"]
    }
}

struct MenuArgs<'a> {
    ctx: &'a Context,
    p: &'a Palette,
    response_id: Id,
    selection_key: Id,
    password: bool,
    multiline: bool,
    clipboard: &'a str,
    focus_first: bool,
}

fn show_menu(ui: &mut Ui, args: &MenuArgs<'_>, value: &mut String) -> bool {
    let MenuArgs {
        ctx,
        p,
        response_id,
        selection_key,
        password,
        multiline,
        clipboard,
        focus_first,
    } = *args;
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

    let state = load_state(ctx, response_id);
    let char_count = value.chars().count();
    let range = current_range(&state, char_count);
    let (start, end) = selection_range(&state, char_count);
    let has_selection = end > start;
    let current_edit_state = (range, value.clone());
    let undoer = state.undoer();
    let (can_undo, can_redo) = (
        undoer.has_undo(&current_edit_state),
        undoer.has_redo(&current_edit_state),
    );
    let labels = shortcuts(ctx);
    let mut action = None;
    let mut took_focus = false;

    let focus_first_item = |enabled: bool, took: &mut bool| -> bool {
        if focus_first && enabled && !*took {
            *took = true;
            true
        } else {
            false
        }
    };

    let undo_focus = focus_first_item(can_undo, &mut took_focus);
    if menu_item(ui, p, "Undo", labels[0], can_undo, undo_focus) {
        action = Some(TextAction::Undo);
    }
    let redo_focus = focus_first_item(can_redo, &mut took_focus);
    if menu_item(ui, p, "Redo", labels[1], can_redo, redo_focus) {
        action = Some(TextAction::Redo);
    }
    menu_separator(ui, p);
    let can_copy = !password && has_selection;
    let cut_focus = focus_first_item(can_copy, &mut took_focus);
    if menu_item(ui, p, "Cut", labels[2], can_copy, cut_focus) {
        action = Some(TextAction::Cut);
    }
    let copy_focus = focus_first_item(can_copy, &mut took_focus);
    if menu_item(ui, p, "Copy", labels[3], can_copy, copy_focus) {
        action = Some(TextAction::Copy);
    }
    let can_paste = !clipboard.is_empty();
    let paste_focus = focus_first_item(can_paste, &mut took_focus);
    if menu_item(ui, p, "Paste", labels[4], can_paste, paste_focus) {
        action = Some(TextAction::Paste);
    }
    menu_separator(ui, p);
    let can_select_all = char_count > 0;
    let all_focus = focus_first_item(can_select_all, &mut took_focus);
    if menu_item(ui, p, "Select All", labels[5], can_select_all, all_focus) {
        action = Some(TextAction::SelectAll);
    }

    let Some(action) = action else {
        return false;
    };

    let changed = match action {
        TextAction::Undo => apply_undo_redo(ctx, response_id, value, false),
        TextAction::Redo => apply_undo_redo(ctx, response_id, value, true),
        TextAction::Cut => apply_cut(ctx, response_id, value, password),
        TextAction::Copy => apply_copy(ctx, response_id, value),
        TextAction::Paste => apply_paste(ctx, response_id, value, clipboard, multiline),
        TextAction::SelectAll => apply_select_all(ctx, response_id, value),
    };
    let updated = load_state(ctx, response_id);
    if let Some(range) = updated.cursor.char_range() {
        ctx.data_mut(|data| data.insert_temp(selection_key, range));
    }
    ui.memory_mut(|mem| mem.request_focus(response_id));
    ui.close();
    ctx.request_repaint();
    changed
}

/// Attach the standard text editing context menu to a focused/focusable
/// `TextEdit` response. Returns `true` when the field text changed.
pub(crate) fn attach_context_menu(
    ui: &mut Ui,
    p: &Palette,
    value: &mut String,
    response: &mut Response,
    password: bool,
    multiline: bool,
) -> bool {
    if !ui.is_enabled() {
        return false;
    }
    let ctx = ui.ctx().clone();
    let popup_id = egui::Popup::default_response_id(response);
    let open_key = response.id.with("ctx_menu_open");
    let current_menu_key = Id::unique("text_context_menu_current");
    let mut open = ctx
        .data(|data| data.get_temp::<bool>(open_key))
        .unwrap_or(false);
    if let Some(current) = ctx.data(|data| data.get_temp::<Id>(current_menu_key))
        && current != response.id
    {
        open = false;
    }
    let menu_was_open = open;

    let keyboard_open = response.has_focus()
        && ui.input(|input| {
            input.events.iter().any(|event| match event {
                egui::Event::Key {
                    key: egui::Key::Menu,
                    pressed: true,
                    ..
                } => true,
                egui::Event::Key {
                    key: egui::Key::F10,
                    pressed: true,
                    modifiers,
                    ..
                } => modifiers.shift,
                _ => false,
            })
        });
    let secondary_open = response.secondary_clicked();
    let selection_key = response.id.with("ctx_selection");
    let anchor_key = response.id.with("ctx_menu_anchor");
    if secondary_open || keyboard_open {
        response.request_focus();
        let clipboard = crate::platform::clipboard_text().unwrap_or_default();
        ctx.data_mut(|data| data.insert_temp(popup_id.with("clipboard"), clipboard));
        let anchor = if secondary_open {
            ctx.input(|input| {
                input
                    .pointer
                    .interact_pos()
                    .or_else(|| input.pointer.hover_pos())
            })
            .unwrap_or_else(|| response.rect.left_bottom())
        } else {
            pos2(response.rect.left(), response.rect.bottom() + 2.0)
        };
        ctx.data_mut(|data| data.insert_temp(anchor_key, anchor));
        open = true;
        ctx.data_mut(|data| data.insert_temp(current_menu_key, response.id));
    } else if response.clicked() {
        open = false;
    }

    if secondary_open || keyboard_open || menu_was_open {
        // Right-click/clicking a menu item in a TextEdit loses focus and clears
        // the selection before the popup runs. Preserve the selection so
        // Cut/Copy act on what the user selected and Paste replaces it.
        if let Some(previous) = ctx.data(|data| data.get_temp::<CCursorRange>(selection_key))
            && !previous.is_empty()
        {
            let mut state = load_state(&ctx, response.id);
            state.cursor.set_char_range(Some(previous));
            egui::TextEdit::store_state(&ctx, response.id, state);
        }
    } else if !ctx.input(|input| input.pointer.any_down()) {
        if response.has_focus() {
            let state = load_state(&ctx, response.id);
            if let Some(range) = state.cursor.char_range() {
                ctx.data_mut(|data| data.insert_temp(selection_key, range));
            }
        } else if let Some(previous) = ctx.data(|data| data.get_temp::<CCursorRange>(selection_key))
            && !previous.is_empty()
        {
            // Keep the last selection while this field is still the active
            // context-menu owner; otherwise clear it when focus leaves.
            if !menu_was_open {
                ctx.data_mut(|data| data.remove::<CCursorRange>(selection_key));
            }
        }
    }

    let clipboard = ctx
        .data(|data| data.get_temp::<String>(popup_id.with("clipboard")))
        .unwrap_or_default();
    let anchor = ctx
        .data(|data| data.get_temp::<egui::Pos2>(anchor_key))
        .unwrap_or_else(|| response.rect.left_bottom());
    let focus_first = keyboard_open && !secondary_open;
    let response_id = response.id;
    let mut changed = false;
    let args = MenuArgs {
        ctx: &ctx,
        p,
        response_id,
        selection_key,
        password,
        multiline,
        clipboard: &clipboard,
        focus_first,
    };
    {
        let mut open_state = open;
        let popup = egui::Popup::context_menu(response)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClick)
            .frame(context_menu_frame(p))
            .width(218.0)
            .anchor(egui::PopupAnchor::Position(anchor))
            .open_bool(&mut open_state);
        let popup_response = popup.show(|ui| {
            ui.set_min_width(210.0);
            changed = show_menu(ui, &args, value);
        });
        if popup_response.is_some() && (secondary_open || keyboard_open || menu_was_open) {
            ctx.request_repaint();
        }
        open = open_state;
    }
    ctx.data_mut(|data| data.insert_temp(open_key, open));
    if !open && ctx.data(|data| data.get_temp::<Id>(current_menu_key)) == Some(response.id) {
        ctx.data_mut(|data| data.remove::<Id>(current_menu_key));
    }
    if changed {
        response.mark_changed();
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_selection_with_unicode_char_indices() {
        let mut value = "héllo wörld".to_owned();
        let range = replace_selection(&mut value, 1, 5, "i");
        assert_eq!(value, "hi wörld");
        assert_eq!(range.primary.index.0, 2);
    }

    #[test]
    fn paste_inserts_at_caret_when_selection_is_empty() {
        let mut value = "abcd".to_owned();
        let range = replace_selection(&mut value, 2, 2, "XY");
        assert_eq!(value, "abXYcd");
        assert_eq!(range.primary.index.0, 4);
    }

    #[test]
    fn single_line_sanitizes_newlines_but_multiline_preserves_them() {
        assert_eq!(sanitize_insert_text("a\r\nb\nc\rd", false), "a b c d");
        assert_eq!(sanitize_insert_text("a\r\nb\nc\rd", true), "a\nb\nc\nd");
    }

    #[test]
    fn selection_range_clamps_to_text_length() {
        let state = egui::text_edit::TextEditState::default();
        assert_eq!(selection_range(&state, 5), (5, 5));
    }
}

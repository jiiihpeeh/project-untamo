use chrono::Local;
use eframe::egui::{self, Align2, Color32, Context, Id, Layout, Margin, Order, RichText};

use crate::app::UntamoApp;
use crate::ui::state::ToastKind;
use crate::ui::theme::{self, Palette};
use crate::ui::widgets;

impl UntamoApp {
    pub(crate) fn draw_toasts(&mut self, ctx: &Context, p: &Palette) {
        let now = Local::now().timestamp_millis();
        self.toasts.retain(|toast| toast.expires_at > now);
        if self.toasts.is_empty() {
            return;
        }
        let mut dismiss = Vec::new();
        let insets = crate::platform::system_insets();
        let toast_width =
            (ctx.viewport_rect().width() - insets.left.max(0.0) - insets.right.max(0.0) - 48.0)
                .clamp(180.0, 340.0);
        egui::Area::new(Id::unique("toasts"))
            .anchor(
                Align2::RIGHT_TOP,
                [-12.0 - insets.right.max(0.0), 12.0 + insets.top.max(0.0)],
            )
            .order(Order::Foreground)
            .show(ctx, |ui| {
                ui.with_layout(Layout::top_down(egui::Align::Max), |ui| {
                    for toast in self.toasts.iter().rev().take(5) {
                        let bg = match toast.kind {
                            ToastKind::Success => p.success,
                            ToastKind::Error => p.error,
                            ToastKind::Warning => p.warning,
                            ToastKind::Info => p.info,
                        };
                        let fg = match toast.kind {
                            ToastKind::Success => p.success_content,
                            ToastKind::Error => p.error_content,
                            ToastKind::Warning => p.warning_content,
                            ToastKind::Info => p.info_content,
                        };
                        let frame = egui::Frame::new()
                            .fill(bg)
                            .corner_radius(8)
                            .inner_margin(Margin::symmetric(14, 10))
                            .shadow(egui::epaint::Shadow {
                                offset: [0, 4],
                                blur: 12,
                                spread: 0,
                                color: Color32::from_black_alpha(50),
                            });
                        let response = frame.show(ui, |ui| {
                            ui.set_max_width(toast_width);
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(&toast.title)
                                            .font(theme::semibold_font(14.0))
                                            .color(fg),
                                    );
                                    if !toast.description.is_empty() {
                                        ui.label(
                                            RichText::new(&toast.description)
                                                .font(theme::regular_font(12.0))
                                                .color(fg.gamma_multiply(0.85)),
                                        );
                                    }
                                });
                                if widgets::icon_button(
                                    ui,
                                    p,
                                    crate::ui::icons::Icon::Close,
                                    widgets::ButtonVariant::Ghost,
                                    widgets::ButtonSize::Xs,
                                )
                                .clicked()
                                {
                                    dismiss.push(toast.id);
                                }
                            });
                        });
                        let _ = response;
                    }
                });
            });
        self.toasts.retain(|toast| !dismiss.contains(&toast.id));
    }
}

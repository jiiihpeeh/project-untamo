//! React/Lucide SVG icons converted into rasterized, tintable egui textures.
//!
//! Source SVGs live in `assets/icons/lucide/` and keep the original Lucide
//! geometry (`currentColor` strokes); we substitute the requested colour,
//! rasterize with resvg (via egui_extras' SVG helper) and cache the texture.

use std::collections::HashMap;

use eframe::egui::{
    Color32, Context, Id, Painter, Pos2, Rect, Response, Sense, SizeHint, TextureHandle,
    TextureOptions, Ui, Vec2,
};
use untamo_core::models::DeviceType;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    AlarmClock,
    AlertTriangle,
    Ban,
    CheckCircle,
    Check,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    ChevronUp,
    Close,
    Cpu,
    Globe,
    LayoutGrid,
    Menu,
    Minus,
    Monitor,
    Pencil,
    Play,
    Plus,
    QrCode,
    RefreshCw,
    Share,
    Smartphone,
    Smile,
    Spinner,
    Square,
    Tablet,
    Timer,
    Trash2,
    Github,
    Pause,
    Flag,
    RotateCcw,
    Save,
    FileText,
    FileSpreadsheet,
    FolderOpen,
}

impl Icon {
    pub fn name(self) -> &'static str {
        match self {
            Icon::AlarmClock => "alarm-clock",
            Icon::AlertTriangle => "alert-triangle",
            Icon::Ban => "ban",
            Icon::CheckCircle => "check-circle",
            Icon::Check => "check",
            Icon::ChevronDown => "chevron-down",
            Icon::ChevronLeft => "chevron-left",
            Icon::ChevronRight => "chevron-right",
            Icon::ChevronUp => "chevron-up",
            Icon::Close => "close",
            Icon::Cpu => "cpu",
            Icon::Globe => "globe",
            Icon::LayoutGrid => "layout-grid",
            Icon::Menu => "menu",
            Icon::Minus => "minus",
            Icon::Monitor => "monitor",
            Icon::Pencil => "pencil",
            Icon::Play => "play",
            Icon::Plus => "plus",
            Icon::QrCode => "qr-code",
            Icon::RefreshCw => "refresh-cw",
            Icon::Share => "share",
            Icon::Smartphone => "smartphone",
            Icon::Smile => "smile",
            Icon::Spinner => "spinner",
            Icon::Square => "square",
            Icon::Tablet => "tablet",
            Icon::Timer => "timer",
            Icon::Trash2 => "trash-2",
            Icon::Github => "github",
            Icon::Pause => "pause",
            Icon::Flag => "flag",
            Icon::RotateCcw => "rotate-ccw",
            Icon::Save => "save",
            Icon::FileText => "file-text",
            Icon::FileSpreadsheet => "file-spreadsheet",
            Icon::FolderOpen => "folder-open",
        }
    }

    pub fn svg(self) -> &'static str {
        match self {
            Icon::AlarmClock => include_str!("../../assets/icons/lucide/alarm-clock.svg"),
            Icon::AlertTriangle => include_str!("../../assets/icons/lucide/alert-triangle.svg"),
            Icon::Ban => include_str!("../../assets/icons/lucide/ban.svg"),
            Icon::CheckCircle => include_str!("../../assets/icons/lucide/check-circle.svg"),
            Icon::Check => include_str!("../../assets/icons/lucide/check.svg"),
            Icon::ChevronDown => include_str!("../../assets/icons/lucide/chevron-down.svg"),
            Icon::ChevronLeft => include_str!("../../assets/icons/lucide/chevron-left.svg"),
            Icon::ChevronRight => include_str!("../../assets/icons/lucide/chevron-right.svg"),
            Icon::ChevronUp => include_str!("../../assets/icons/lucide/chevron-up.svg"),
            Icon::Close => include_str!("../../assets/icons/lucide/close.svg"),
            Icon::Cpu => include_str!("../../assets/icons/lucide/cpu.svg"),
            Icon::Globe => include_str!("../../assets/icons/lucide/globe.svg"),
            Icon::LayoutGrid => include_str!("../../assets/icons/lucide/layout-grid.svg"),
            Icon::Menu => include_str!("../../assets/icons/lucide/menu.svg"),
            Icon::Minus => include_str!("../../assets/icons/lucide/minus.svg"),
            Icon::Monitor => include_str!("../../assets/icons/lucide/monitor.svg"),
            Icon::Pencil => include_str!("../../assets/icons/lucide/pencil.svg"),
            Icon::Play => include_str!("../../assets/icons/lucide/play.svg"),
            Icon::Plus => include_str!("../../assets/icons/lucide/plus.svg"),
            Icon::QrCode => include_str!("../../assets/icons/lucide/qr-code.svg"),
            Icon::RefreshCw => include_str!("../../assets/icons/lucide/refresh-cw.svg"),
            Icon::Share => include_str!("../../assets/icons/lucide/share.svg"),
            Icon::Smartphone => include_str!("../../assets/icons/lucide/smartphone.svg"),
            Icon::Smile => include_str!("../../assets/icons/lucide/smile.svg"),
            Icon::Spinner => include_str!("../../assets/icons/lucide/spinner.svg"),
            Icon::Square => include_str!("../../assets/icons/lucide/square.svg"),
            Icon::Tablet => include_str!("../../assets/icons/lucide/tablet.svg"),
            Icon::Timer => include_str!("../../assets/icons/lucide/timer.svg"),
            Icon::Trash2 => include_str!("../../assets/icons/lucide/trash-2.svg"),
            Icon::Github => include_str!("../../assets/icons/lucide/github.svg"),
            Icon::Pause => include_str!("../../assets/icons/lucide/pause.svg"),
            Icon::Flag => include_str!("../../assets/icons/lucide/flag.svg"),
            Icon::RotateCcw => include_str!("../../assets/icons/lucide/rotate-ccw.svg"),
            Icon::Save => include_str!("../../assets/icons/lucide/save.svg"),
            Icon::FileText => include_str!("../../assets/icons/lucide/file-text.svg"),
            Icon::FileSpreadsheet => include_str!("../../assets/icons/lucide/file-spreadsheet.svg"),
            Icon::FolderOpen => include_str!("../../assets/icons/lucide/folder-open.svg"),
        }
    }

    pub fn for_device(device_type: DeviceType) -> Self {
        match device_type {
            DeviceType::Browser => Icon::Globe,
            DeviceType::IoT => Icon::Cpu,
            DeviceType::Phone => Icon::Smartphone,
            DeviceType::Tablet => Icon::Tablet,
            DeviceType::Desktop => Icon::Monitor,
            DeviceType::Other => Icon::LayoutGrid,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct IconKey {
    icon: Icon,
    pixels: u32,
    color: [u8; 4],
}

#[derive(Clone, Default)]
struct IconCache {
    textures: HashMap<IconKey, TextureHandle>,
}

fn cache_id() -> Id {
    Id::unique("untamo-svg-icon-cache")
}

/// Returns (and caches) a tinted texture for an icon at the requested logical size.
pub fn texture(
    ctx: &Context,
    icon: Icon,
    color: Color32,
    logical_size: f32,
) -> Option<TextureHandle> {
    let ppp = ctx.pixels_per_point().max(1.0);
    let pixels = (logical_size * ppp).round().clamp(8.0, 512.0) as u32;
    let key = IconKey {
        icon,
        pixels,
        color: color.to_array(),
    };
    let cached = ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<IconCache>(cache_id())
            .textures
            .get(&key)
            .cloned()
    });
    if let Some(handle) = cached {
        return Some(handle);
    }

    let color_hex = format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b());
    let svg = icon.svg().replace("currentColor", &color_hex);
    let options = resvg::usvg::Options::default();
    let color_image = egui_extras::image::load_svg_bytes_with_size(
        svg.as_bytes(),
        SizeHint::Size {
            width: pixels,
            height: pixels,
            maintain_aspect_ratio: true,
        },
        &options,
    )
    .map_err(|err| {
        tracing::warn!("failed to rasterize icon {}: {err}", icon.name());
        err
    })
    .ok()?;
    let handle = ctx.load_texture(
        format!("icon:{}:{}", icon.name(), pixels),
        color_image,
        TextureOptions::LINEAR,
    );
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<IconCache>(cache_id())
            .textures
            .insert(key, handle.clone());
    });
    Some(handle)
}

/// Paints an icon inside `rect`, preserving its aspect ratio and applying alpha.
pub fn paint(painter: &Painter, ctx: &Context, rect: Rect, icon: Icon, color: Color32) {
    let size = rect.width().min(rect.height()).max(1.0);
    let Some(handle) = texture(ctx, icon, color, size) else {
        return;
    };
    let uv = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0));
    let tint = Color32::from_rgba_unmultiplied(255, 255, 255, color.a());
    painter.image(handle.id(), rect, uv, tint);
}

/// Allocates a square inline icon widget.
pub fn icon(ui: &mut Ui, icon: Icon, color: Color32, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint(ui.painter(), ui.ctx(), rect, icon, color);
    }
    response
}

/// Inline icon with a click sense (useful for plain icon labels).
pub fn clickable_icon(ui: &mut Ui, icon: Icon, color: Color32, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), icon.name())
    });
    if ui.is_rect_visible(rect) {
        paint(ui.painter(), ui.ctx(), rect, icon, color);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_embed_svg_with_current_color() {
        for icon in [
            Icon::AlertTriangle,
            Icon::CheckCircle,
            Icon::Plus,
            Icon::Trash2,
            Icon::QrCode,
            Icon::Play,
            Icon::Square,
        ] {
            let svg = icon.svg();
            assert!(svg.contains("<svg"), "{} missing svg tag", icon.name());
            assert!(
                svg.contains("currentColor"),
                "{} lost currentColor",
                icon.name()
            );
        }
    }
}

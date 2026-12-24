use egui::epaint::Shadow;
use egui::{
    Color32, CornerRadius, FontFamily, FontId, Stroke, Style, TextStyle, Theme, ThemePreference,
    Visuals,
};

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub light: bool,
    pub base_100: Color32,
    pub base_200: Color32,
    pub base_300: Color32,
    pub base_content: Color32,
    pub primary: Color32,
    pub primary_content: Color32,
    pub secondary: Color32,
    pub secondary_content: Color32,
    pub accent: Color32,
    pub accent_content: Color32,
    pub neutral: Color32,
    pub neutral_content: Color32,
    pub info: Color32,
    pub info_content: Color32,
    pub success: Color32,
    pub success_content: Color32,
    pub warning: Color32,
    pub warning_content: Color32,
    pub error: Color32,
    pub error_content: Color32,
    /// Accessible disabled-button tokens (neutral in both themes so disabled
    /// variants stay legible instead of washing out their variant colour).
    pub disabled_bg: Color32,
    pub disabled_fg: Color32,
    pub disabled_border: Color32,
}

pub fn hex_color(hex: &str) -> Option<Color32> {
    let hex = hex.trim().trim_start_matches('#').trim();
    let parse = |slice: &str| u8::from_str_radix(slice, 16).ok();
    match hex.len() {
        6 => Some(Color32::from_rgb(
            parse(&hex[0..2])?,
            parse(&hex[2..4])?,
            parse(&hex[4..6])?,
        )),
        8 => Some(Color32::from_rgba_unmultiplied(
            parse(&hex[0..2])?,
            parse(&hex[2..4])?,
            parse(&hex[4..6])?,
            parse(&hex[6..8])?,
        )),
        3 => Some(Color32::from_rgb(
            u8::from_str_radix(&hex[0..1], 16).ok()? * 17,
            u8::from_str_radix(&hex[1..2], 16).ok()? * 17,
            u8::from_str_radix(&hex[2..3], 16).ok()? * 17,
        )),
        _ => None,
    }
}

impl Palette {
    pub fn new(light: bool) -> Self {
        if light {
            Self {
                light,
                base_100: Color32::from_rgb(255, 255, 255),
                base_200: Color32::from_rgb(248, 248, 248),
                base_300: Color32::from_rgb(238, 238, 238),
                base_content: Color32::from_rgb(24, 24, 27),
                primary: Color32::from_rgb(0x42, 0x2a, 0xd5),
                primary_content: Color32::from_rgb(0xe0, 0xe7, 0xff),
                secondary: Color32::from_rgb(0xf4, 0x30, 0x98),
                secondary_content: Color32::from_rgb(0x2e, 0x07, 0x1c),
                accent: Color32::from_rgb(0x00, 0xd3, 0xbb),
                accent_content: Color32::from_rgb(0x08, 0x4d, 0x49),
                neutral: Color32::from_rgb(0x09, 0x09, 0x0b),
                neutral_content: Color32::from_rgb(0xe4, 0xe4, 0xe7),
                info: Color32::from_rgb(0x00, 0xba, 0xfe),
                info_content: Color32::from_rgb(0x04, 0x2e, 0x49),
                success: Color32::from_rgb(0x00, 0xd3, 0x90),
                success_content: Color32::from_rgb(0x00, 0x4c, 0x39),
                warning: Color32::from_rgb(0xfc, 0xb7, 0x00),
                warning_content: Color32::from_rgb(0x79, 0x32, 0x05),
                error: Color32::from_rgb(0xff, 0x62, 0x7d),
                error_content: Color32::from_rgb(0x4d, 0x02, 0x18),
                disabled_bg: Color32::from_rgb(0xe2, 0xe8, 0xf0),
                disabled_fg: Color32::from_rgb(0x47, 0x55, 0x69),
                disabled_border: Color32::from_rgb(0xcb, 0xd5, 0xe1),
            }
        } else {
            Self {
                light,
                base_100: Color32::from_rgb(0x1d, 0x23, 0x2a),
                base_200: Color32::from_rgb(0x19, 0x1e, 0x24),
                base_300: Color32::from_rgb(0x15, 0x19, 0x1e),
                base_content: Color32::from_rgb(0xec, 0xf9, 0xff),
                primary: Color32::from_rgb(0x60, 0x5d, 0xff),
                primary_content: Color32::from_rgb(0xff, 0xff, 0xff),
                secondary: Color32::from_rgb(0xf4, 0x30, 0x98),
                secondary_content: Color32::from_rgb(0x2e, 0x07, 0x1c),
                accent: Color32::from_rgb(0x00, 0xd3, 0xbb),
                accent_content: Color32::from_rgb(0x08, 0x4d, 0x49),
                neutral: Color32::from_rgb(0x09, 0x09, 0x0b),
                neutral_content: Color32::from_rgb(0xe4, 0xe4, 0xe7),
                info: Color32::from_rgb(0x00, 0xba, 0xfe),
                info_content: Color32::from_rgb(0x04, 0x2e, 0x49),
                success: Color32::from_rgb(0x00, 0xd3, 0x90),
                success_content: Color32::from_rgb(0x00, 0x4c, 0x39),
                warning: Color32::from_rgb(0xfc, 0xb7, 0x00),
                warning_content: Color32::from_rgb(0x79, 0x32, 0x05),
                error: Color32::from_rgb(0xff, 0x62, 0x7d),
                error_content: Color32::from_rgb(0x4d, 0x02, 0x18),
                disabled_bg: Color32::from_rgb(0x2b, 0x34, 0x40),
                disabled_fg: Color32::from_rgb(0xaa, 0xb7, 0xc5),
                disabled_border: Color32::from_rgb(0x3a, 0x46, 0x55),
            }
        }
    }

    pub fn border(&self) -> Color32 {
        if self.light {
            Color32::from_rgba_unmultiplied(0, 0, 0, 28)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 26)
        }
    }

    pub fn muted_text(&self) -> Color32 {
        self.base_content.gamma_multiply(0.65)
    }

    pub fn form_bg(&self) -> Color32 {
        if self.light {
            Color32::from_rgb(0xd3, 0xd3, 0xd3)
        } else {
            Color32::from_rgba_unmultiplied(119, 133, 214, 170)
        }
    }

    pub fn form_text(&self) -> Color32 {
        if self.light {
            self.base_content
        } else {
            Color32::from_rgb(0xf3, 0xf6, 0xff)
        }
    }

    pub fn input_bg(&self) -> Color32 {
        if self.light {
            Color32::from_rgb(255, 255, 255)
        } else {
            Color32::from_rgb(0x11, 0x17, 0x1e)
        }
    }

    pub fn input_border(&self) -> Color32 {
        if self.light {
            self.border()
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 46)
        }
    }

    pub fn input_text(&self) -> Color32 {
        if self.light {
            self.base_content
        } else {
            Color32::from_rgb(0xf1, 0xf5, 0xff)
        }
    }

    pub fn input_placeholder(&self) -> Color32 {
        if self.light {
            self.muted_text()
        } else {
            Color32::from_rgb(0x96, 0xa5, 0xb5)
        }
    }
}

pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("inter-bold".into()))
}

pub fn semibold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("inter-semibold".into()))
}

pub fn medium_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("inter-medium".into()))
}

pub fn regular_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// Load a system color emoji font without copying the whole file into heap
/// memory on Unix platforms. Android's NotoColorEmoji is commonly 10-25 MB;
/// mapping it lets the kernel page in only the glyphs actually rasterized and
/// reclaim clean file-backed pages under memory pressure.
#[cfg(unix)]
#[allow(unsafe_code)]
fn mapped_font_data(
    paths: &[&str],
    cache: &'static std::sync::OnceLock<Option<memmap2::Mmap>>,
) -> Option<egui::FontData> {
    let mmap = cache.get_or_init(|| {
        paths.iter().find_map(|path| {
            let file = std::fs::File::open(path).ok()?;
            // SAFETY: system font files are treated as immutable for the
            // lifetime of the process mapping.
            unsafe { memmap2::MmapOptions::new().map(&file).ok() }
        })
    });
    let bytes: &'static [u8] = &mmap.as_ref()?[..];
    Some(egui::FontData::from_static(bytes))
}

#[cfg(not(unix))]
fn read_font_data(paths: &[&str]) -> Option<egui::FontData> {
    paths
        .iter()
        .find_map(|path| std::fs::read(path).ok())
        .map(egui::FontData::from_owned)
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "inter-regular".to_owned(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../../assets/fonts/Inter-Regular.otf"
        ))),
    );
    fonts.font_data.insert(
        "inter-medium".to_owned(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../../assets/fonts/Inter-Medium.otf"
        ))),
    );
    fonts.font_data.insert(
        "inter-semibold".to_owned(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../../assets/fonts/Inter-SemiBold.otf"
        ))),
    );
    fonts.font_data.insert(
        "inter-bold".to_owned(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../../assets/fonts/Inter-Bold.otf"
        ))),
    );
    fonts.font_data.insert(
        "dejavu".to_owned(),
        std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
            "../../assets/fonts/DejaVuSans.ttf"
        ))),
    );

    // Android has no desktop-style system font provider here, but the
    // platform ships color emoji fonts split into the main emoji font and a
    // separate NotoColorEmojiFlags font (which holds country flag ligatures).
    // Load both and prefer them over DejaVuSans' monochrome emoji outlines.
    #[cfg(target_os = "android")]
    let android_color_emoji = {
        static CACHE: std::sync::OnceLock<Option<memmap2::Mmap>> = std::sync::OnceLock::new();
        mapped_font_data(
            &[
                "/system/fonts/NotoColorEmoji.ttf",
                "/product/fonts/NotoColorEmoji.ttf",
                "/system/fonts/NotoColorEmoji-Regular.ttf",
            ],
            &CACHE,
        )
    };
    #[cfg(target_os = "android")]
    let android_flag_emoji = {
        static CACHE: std::sync::OnceLock<Option<memmap2::Mmap>> = std::sync::OnceLock::new();
        mapped_font_data(
            &[
                "/system/fonts/NotoColorEmojiFlags.ttf",
                "/product/fonts/NotoColorEmojiFlags.ttf",
            ],
            &CACHE,
        )
    };
    #[cfg(not(target_os = "android"))]
    let android_color_emoji: Option<egui::FontData> = None;
    #[cfg(not(target_os = "android"))]
    let android_flag_emoji: Option<egui::FontData> = None;
    if let Some(data) = android_color_emoji {
        fonts
            .font_data
            .insert("android-color-emoji".to_owned(), std::sync::Arc::new(data));
    }
    if let Some(data) = android_flag_emoji {
        fonts.font_data.insert(
            "android-color-emoji-flags".to_owned(),
            std::sync::Arc::new(data),
        );
    }

    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    proportional.insert(0, "inter-regular".to_owned());
    // On desktop, let the system font provider supply symbols/color emoji;
    // DejaVu's monochrome emoji outlines would otherwise win the fallback
    // chain before a color emoji font is discovered. Android has no system
    // font provider configured here, so keep DejaVu for its fallback glyphs.
    #[cfg(target_os = "android")]
    proportional.push("dejavu".to_owned());

    for (family_name, font_name) in [
        ("inter-medium", "inter-medium"),
        ("inter-semibold", "inter-semibold"),
        ("inter-bold", "inter-bold"),
    ] {
        let family = FontFamily::Name(family_name.into());
        let list = fonts.families.entry(family).or_default();
        list.insert(0, font_name.to_owned());
        list.push("inter-regular".to_owned());
        #[cfg(target_os = "android")]
        list.push("dejavu".to_owned());
    }

    // Let the system font provider supply colored emoji first (egui 0.38
    // supports colored emoji via FontProvider), rather than the bundled
    // monochrome NotoEmoji fonts winning the fallback chain.
    for list in fonts.families.values_mut() {
        list.retain(|name| !name.to_lowercase().contains("emoji"));
    }
    let android_emoji_fonts: Vec<&str> = ["android-color-emoji-flags", "android-color-emoji"]
        .into_iter()
        .filter(|name| fonts.font_data.contains_key(*name))
        .collect();
    if !android_emoji_fonts.is_empty() {
        for list in fonts.families.values_mut() {
            let position = list
                .iter()
                .position(|name| name == "dejavu")
                .unwrap_or(list.len());
            for (offset, name) in android_emoji_fonts.iter().enumerate() {
                list.insert(position + offset, (*name).to_owned());
            }
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        let candidates = [
            "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf",
            "/usr/share/fonts/noto/NotoColorEmoji.ttf",
            "/usr/share/fonts/google-noto-emoji/NotoColorEmoji.ttf",
            "/System/Library/Fonts/Apple Color Emoji.ttc",
            "C:/Windows/Fonts/seguiemj.ttf",
        ];
        #[cfg(unix)]
        let desktop_color_emoji = {
            static CACHE: std::sync::OnceLock<Option<memmap2::Mmap>> = std::sync::OnceLock::new();
            mapped_font_data(&candidates, &CACHE)
        };
        #[cfg(not(unix))]
        let desktop_color_emoji = read_font_data(&candidates);
        if let Some(data) = desktop_color_emoji {
            fonts
                .font_data
                .insert("system-color-emoji".to_owned(), std::sync::Arc::new(data));
            for list in fonts.families.values_mut() {
                list.push("system-color-emoji".to_owned());
            }
        }
    }

    ctx.set_fonts(fonts);
}

pub fn build_style(palette: &Palette) -> Style {
    let mut style = Style::default();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.scroll.bar_width = 8.0;
    style.spacing.scroll.floating = false;

    let mut visuals = if palette.light {
        Visuals::light()
    } else {
        Visuals::dark()
    };
    visuals.override_text_color = Some(palette.base_content);
    visuals.panel_fill = palette.base_100;
    visuals.window_fill = palette.base_100;
    visuals.window_stroke = Stroke::new(1.0, palette.border());
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.extreme_bg_color = palette.input_bg();
    visuals.faint_bg_color = palette.base_200;
    visuals.selection.bg_fill = palette.primary.gamma_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0, palette.primary);
    visuals.widgets.noninteractive.bg_fill = palette.base_100;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, palette.border());
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, palette.base_content);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(4);
    visuals.widgets.inactive.bg_fill = palette.input_bg();
    visuals.widgets.inactive.weak_bg_fill = palette.input_bg();
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, palette.input_border());
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, palette.base_content);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(4);
    visuals.widgets.hovered.bg_fill = palette.base_300;
    visuals.widgets.hovered.weak_bg_fill = palette.base_300;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, palette.border());
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, palette.base_content);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(4);
    visuals.widgets.active.bg_fill = palette.base_300;
    visuals.widgets.active.weak_bg_fill = palette.base_300;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, palette.primary);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, palette.base_content);
    visuals.widgets.active.corner_radius = CornerRadius::same(4);
    visuals.widgets.open.bg_fill = palette.base_200;
    visuals.widgets.open.weak_bg_fill = palette.base_200;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, palette.border());
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, palette.base_content);
    visuals.widgets.open.corner_radius = CornerRadius::same(4);
    visuals.widgets.noninteractive.expansion = 0.0;
    visuals.window_shadow = Shadow {
        offset: [0, 10],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(60),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 12,
        spread: 0,
        color: Color32::from_black_alpha(50),
    };
    style.visuals = visuals;

    use std::collections::BTreeMap;
    let text_styles: BTreeMap<TextStyle, FontId> = BTreeMap::from([
        (TextStyle::Heading, bold_font(24.0)),
        (TextStyle::Body, regular_font(16.0)),
        (TextStyle::Monospace, regular_font(14.0)),
        (TextStyle::Button, medium_font(16.0)),
        (TextStyle::Small, regular_font(12.0)),
    ]);
    style.text_styles = text_styles;
    style
}

pub fn apply_theme(ctx: &egui::Context, light: bool) {
    let light_palette = Palette::new(true);
    let dark_palette = Palette::new(false);
    ctx.set_style_of(Theme::Light, build_style(&light_palette));
    ctx.set_style_of(Theme::Dark, build_style(&dark_palette));
    ctx.set_theme(if light {
        ThemePreference::Light
    } else {
        ThemePreference::Dark
    });
}

pub fn palette(light: bool) -> Palette {
    Palette::new(light)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel_luminance(value: u8) -> f32 {
        let v = value as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }

    fn relative_luminance(color: Color32) -> f32 {
        0.2126 * channel_luminance(color.r())
            + 0.7152 * channel_luminance(color.g())
            + 0.0722 * channel_luminance(color.b())
    }

    fn contrast_ratio(a: Color32, b: Color32) -> f32 {
        let la = relative_luminance(a);
        let lb = relative_luminance(b);
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    fn composite_over(fg: Color32, bg: Color32) -> Color32 {
        let alpha = fg.a() as f32 / 255.0;
        Color32::from_rgb(
            (fg.r() as f32 * alpha + bg.r() as f32 * (1.0 - alpha)).round() as u8,
            (fg.g() as f32 * alpha + bg.g() as f32 * (1.0 - alpha)).round() as u8,
            (fg.b() as f32 * alpha + bg.b() as f32 * (1.0 - alpha)).round() as u8,
        )
    }

    #[test]
    fn palette_text_tokens_meet_wcag_aa_contrast_in_both_themes() {
        for light in [true, false] {
            let palette = Palette::new(light);
            let form_bg = composite_over(palette.form_bg(), palette.base_100);
            let checks = [
                (
                    "base_content on base_100",
                    palette.base_content,
                    palette.base_100,
                ),
                (
                    "base_content on base_200",
                    palette.base_content,
                    palette.base_200,
                ),
                (
                    "base_content on base_300",
                    palette.base_content,
                    palette.base_300,
                ),
                (
                    "primary_content on primary",
                    palette.primary_content,
                    palette.primary,
                ),
                (
                    "secondary_content on secondary",
                    palette.secondary_content,
                    palette.secondary,
                ),
                (
                    "accent_content on accent",
                    palette.accent_content,
                    palette.accent,
                ),
                (
                    "neutral_content on neutral",
                    palette.neutral_content,
                    palette.neutral,
                ),
                ("info_content on info", palette.info_content, palette.info),
                (
                    "success_content on success",
                    palette.success_content,
                    palette.success,
                ),
                (
                    "warning_content on warning",
                    palette.warning_content,
                    palette.warning,
                ),
                (
                    "error_content on error",
                    palette.error_content,
                    palette.error,
                ),
                (
                    "disabled_fg on disabled_bg",
                    palette.disabled_fg,
                    palette.disabled_bg,
                ),
                (
                    "muted_text on base_100",
                    palette.muted_text(),
                    palette.base_100,
                ),
                (
                    "muted_text on base_200",
                    palette.muted_text(),
                    palette.base_200,
                ),
                ("form_text on form_bg", palette.form_text(), form_bg),
                (
                    "input_text on input_bg",
                    palette.input_text(),
                    palette.input_bg(),
                ),
                (
                    "input_placeholder on input_bg",
                    palette.input_placeholder(),
                    palette.input_bg(),
                ),
            ];
            for (name, fg, bg) in checks {
                let ratio = contrast_ratio(fg, bg);
                assert!(
                    ratio >= 4.5,
                    "{name} contrast for light={light} was {ratio:.2}, expected >= 4.5"
                );
            }
        }
    }

    #[test]
    fn disabled_button_tokens_meet_wcag_aa_contrast_in_both_themes() {
        for light in [true, false] {
            let palette = Palette::new(light);
            let ratio = contrast_ratio(palette.disabled_fg, palette.disabled_bg);
            assert!(
                ratio >= 4.5,
                "disabled button contrast for light={light} was {ratio:.2}, expected >= 4.5"
            );
        }
    }

    #[test]
    fn disabled_tokens_are_neutral_and_distinct_per_theme() {
        let light = Palette::new(true);
        let dark = Palette::new(false);
        assert_ne!(light.disabled_bg, dark.disabled_bg);
        assert_ne!(light.disabled_fg, dark.disabled_fg);
        assert_ne!(light.disabled_bg, light.base_200);
        assert_ne!(dark.disabled_bg, dark.base_200);
    }
}

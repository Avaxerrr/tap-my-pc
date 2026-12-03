//! Color tokens copied from the latest C# DesktopTheme/AppearanceViewModel.
use eframe::egui::{self, Color32, FontFamily, FontId};
const fn c(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}
#[derive(Clone, Copy)]
pub struct Palette {
    pub background: Color32,
    pub card: Color32,
    pub elevated: Color32,
    pub subtle: Color32,
    pub border: Color32,
    pub control_border: Color32,
    pub hover: Color32,
    pub switch_track: Color32,
    pub scroll_thumb: Color32,
    pub text: Color32,
    pub secondary: Color32,
    pub muted: Color32,
    pub detail: Color32,
    pub backdrop: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub accent_border: Color32,
    pub accent_text: Color32,
    pub accent_foreground: Color32,
}
pub fn palette(value: &serde_json::Value) -> Palette {
    let theme = value["Theme"].as_str().unwrap_or("Dark");
    let mut p = match theme {
        "Light" => Palette {
            background: c(0xEEF1F6),
            card: c(0xFFFFFF),
            elevated: c(0xF5F7FB),
            subtle: c(0xE4E9F1),
            border: c(0xCED6E3),
            control_border: c(0xA0AEC1),
            hover: c(0xD6DFEC),
            switch_track: c(0x626E82),
            scroll_thumb: c(0x8290A6),
            text: c(0x192438),
            secondary: c(0x43536B),
            muted: c(0x4D5D75),
            detail: c(0x384961),
            backdrop: Color32::from_rgba_unmultiplied(11, 16, 25, 112),
            accent: c(0),
            accent_hover: c(0),
            accent_soft: c(0),
            accent_border: c(0),
            accent_text: c(0),
            accent_foreground: c(0),
        },
        "Midnight" => Palette {
            background: c(0x0B1325),
            card: c(0x14213A),
            elevated: c(0x1B2C49),
            subtle: c(0x233654),
            border: c(0x2B4263),
            control_border: c(0x3A5174),
            hover: c(0x2D4567),
            switch_track: c(0x3D5377),
            scroll_thumb: c(0x50698E),
            text: c(0xEFF5FF),
            secondary: c(0xB0C1DB),
            muted: c(0xA7B8D5),
            detail: c(0xC8D7EF),
            backdrop: Color32::from_rgba_unmultiplied(4, 8, 17, 179),
            accent: c(0),
            accent_hover: c(0),
            accent_soft: c(0),
            accent_border: c(0),
            accent_text: c(0),
            accent_foreground: c(0),
        },
        "Forest" => Palette {
            background: c(0x0C1813),
            card: c(0x16271F),
            elevated: c(0x1D3227),
            subtle: c(0x263E31),
            border: c(0x2C4537),
            control_border: c(0x3B5948),
            hover: c(0x304D3C),
            switch_track: c(0x3F5B4B),
            scroll_thumb: c(0x4D7060),
            text: c(0xF0F8F3),
            secondary: c(0xAEC6B7),
            muted: c(0xA8BEAE),
            detail: c(0xC7DACD),
            backdrop: Color32::from_rgba_unmultiplied(4, 10, 6, 179),
            accent: c(0),
            accent_hover: c(0),
            accent_soft: c(0),
            accent_border: c(0),
            accent_text: c(0),
            accent_foreground: c(0),
        },
        "Plum" => Palette {
            background: c(0x1A1020),
            card: c(0x291C32),
            elevated: c(0x33233E),
            subtle: c(0x422F4E),
            border: c(0x4A3556),
            control_border: c(0x5A4266),
            hover: c(0x50395D),
            switch_track: c(0x594164),
            scroll_thumb: c(0x70567D),
            text: c(0xFBF2FF),
            secondary: c(0xCDBAD7),
            muted: c(0xBEABC9),
            detail: c(0xDFCEE8),
            backdrop: Color32::from_rgba_unmultiplied(10, 6, 13, 179),
            accent: c(0),
            accent_hover: c(0),
            accent_soft: c(0),
            accent_border: c(0),
            accent_text: c(0),
            accent_foreground: c(0),
        },
        _ => Palette {
            background: c(0x0B0C0E),
            card: c(0x16181D),
            elevated: c(0x1C1F26),
            subtle: c(0x262A34),
            border: c(0x262A34),
            control_border: c(0x343946),
            hover: c(0x303542),
            switch_track: c(0x323642),
            scroll_thumb: c(0x424853),
            text: c(0xF5F5F7),
            secondary: c(0x98989D),
            muted: c(0x94949B),
            detail: c(0xB6BBC5),
            backdrop: Color32::from_rgba_unmultiplied(4, 4, 6, 179),
            accent: c(0),
            accent_hover: c(0),
            accent_soft: c(0),
            accent_border: c(0),
            accent_text: c(0),
            accent_foreground: c(0),
        },
    };
    let colors = match (theme == "Light", value["Accent"].as_str().unwrap_or("Blue")) {
        (false, "Blue") => [
            c(0x0875DF),
            c(0x0969C6),
            c(0x122338),
            c(0x25466A),
            c(0x8EC6FF),
            c(0xFFFFFF),
        ],
        (false, "Mint") => [
            c(0xB8E593),
            c(0xA6D080),
            c(0x1C2B20),
            c(0x3E5940),
            c(0xC8EDAC),
            c(0x132110),
        ],
        (false, "Purple") => [
            c(0xAC8CFF),
            c(0x9977EA),
            c(0x261F38),
            c(0x4E3C6B),
            c(0xC8B3FF),
            c(0x1B102D),
        ],
        (false, "Teal") => [
            c(0x42D3C4),
            c(0x36BBAD),
            c(0x142C2B),
            c(0x285752),
            c(0x8BE4DA),
            c(0x092523),
        ],
        (false, "Amber") => [
            c(0xF0B454),
            c(0xDAA048),
            c(0x302719),
            c(0x65502C),
            c(0xF5CB86),
            c(0x291B07),
        ],
        (true, "Blue") => [
            c(0x1265B9),
            c(0x0B559F),
            c(0xE1EFFF),
            c(0xA1BDE5),
            c(0x155496),
            c(0xFFFFFF),
        ],
        (true, "Mint") => [
            c(0x387323),
            c(0x2C5E19),
            c(0xE6F4DD),
            c(0x9FBE8A),
            c(0x305E21),
            c(0xFFFFFF),
        ],
        (true, "Purple") => [
            c(0x7143A8),
            c(0x60348F),
            c(0xF1E8FC),
            c(0xC6ACDF),
            c(0x5C3587),
            c(0xFFFFFF),
        ],
        (true, "Teal") => [
            c(0x09736B),
            c(0x075D56),
            c(0xDDF5EF),
            c(0x93C6BB),
            c(0x086057),
            c(0xFFFFFF),
        ],
        (true, "Amber") => [
            c(0x8A5314),
            c(0x73420D),
            c(0xFFF0D7),
            c(0xD7AD75),
            c(0x77460E),
            c(0xFFFFFF),
        ],
        _ => [
            c(0x0875df),
            c(0x0969c6),
            c(0x122338),
            c(0x25466a),
            c(0x8ec6ff),
            c(0xffffff),
        ],
    };
    [
        p.accent,
        p.accent_hover,
        p.accent_soft,
        p.accent_border,
        p.accent_text,
        p.accent_foreground,
    ] = colors;
    p
}
pub fn semi(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}
pub fn symbol(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("symbols".into()))
}
pub fn apply(ctx: &egui::Context, value: &serde_json::Value) {
    let p = palette(value);
    let mut style = (*ctx.style()).clone();
    style.visuals = if value["Theme"] == "Light" {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    style.visuals.override_text_color = Some(p.text);
    style.visuals.panel_fill = p.background;
    style.visuals.window_fill = p.card;
    style.visuals.faint_bg_color = p.elevated;
    style.visuals.extreme_bg_color = p.background;
    style.visuals.code_bg_color = p.background;
    style.visuals.widgets.noninteractive.fg_stroke.color = p.detail;
    style.visuals.window_corner_radius = egui::CornerRadius::same(16);
    style.visuals.window_stroke = egui::Stroke::new(1., p.border);
    style.visuals.hyperlink_color = p.accent_text;
    style.visuals.selection.bg_fill = p.accent;
    style.visuals.selection.stroke = egui::Stroke::new(1., p.accent_foreground);
    for widget in [
        &mut style.visuals.widgets.inactive,
        &mut style.visuals.widgets.noninteractive,
    ] {
        widget.bg_fill = p.elevated;
        widget.weak_bg_fill = p.elevated;
        widget.bg_stroke = egui::Stroke::new(1., p.control_border);
        widget.fg_stroke = egui::Stroke::new(1., p.text);
        widget.corner_radius = egui::CornerRadius::same(4);
    }
    style.visuals.widgets.hovered = style.visuals.widgets.inactive;
    style.visuals.widgets.noninteractive.bg_fill = p.scroll_thumb;
    style.visuals.widgets.noninteractive.fg_stroke.color = p.detail;
    style.visuals.widgets.hovered.bg_fill = p.hover;
    style.visuals.widgets.hovered.weak_bg_fill = p.hover;
    style.visuals.widgets.active = style.visuals.widgets.hovered;
    style.visuals.widgets.active.bg_stroke = egui::Stroke::new(1., p.accent);
    style.spacing.item_spacing = egui::vec2(8., 8.);
    style.spacing.button_padding = egui::vec2(16., 9.);
    style.spacing.interact_size = egui::vec2(28., 30.);
    style.spacing.icon_width = 16.;
    style.visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
    style
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(13.));
    style
        .text_styles
        .insert(egui::TextStyle::Button, medium(13.));
    style
        .text_styles
        .insert(egui::TextStyle::Small, FontId::proportional(11.5));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, semi(19.));
    style
        .text_styles
        .insert(egui::TextStyle::Monospace, FontId::monospace(11.));
    ctx.set_style(style);
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

pub fn expander_icon(ui: &mut egui::Ui, openness: f32, response: &egui::Response) {
    let center = response.rect.center();
    ui.painter().circle_filled(center, 9., Color32::WHITE);
    ui.painter().text(
        center,
        egui::Align2::CENTER_CENTER,
        if openness > 0.5 {
            "\u{e70e}"
        } else {
            "\u{e70d}"
        },
        symbol(10.),
        Color32::from_rgb(70, 70, 70),
    );
}

/// A scroll bar uses the WPF thumb colors; its child controls keep their own colors.
pub fn scroller(ui: &mut egui::Ui, p: Palette) {
    let spacing = ui.spacing_mut();
    spacing.scroll.floating = false;
    spacing.scroll.bar_width = 6.;
    spacing.scroll.bar_inner_margin = 3.;
    spacing.scroll.bar_outer_margin = 3.;
    let visuals = &mut ui.style_mut().visuals;
    visuals.extreme_bg_color = p.card;
    visuals.widgets.inactive.fg_stroke.color = p.scroll_thumb;
    visuals.widgets.hovered.fg_stroke.color = p.muted;
    visuals.widgets.active.fg_stroke.color = p.accent;
}
pub fn scroll_content(ui: &mut egui::Ui, p: Palette) {
    let visuals = &mut ui.style_mut().visuals;
    visuals.extreme_bg_color = p.background;
    for state in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
    ] {
        state.fg_stroke.color = p.text;
    }
}
pub fn checkbox(
    ui: &mut egui::Ui,
    value: &mut bool,
    label: impl Into<egui::WidgetText>,
) -> egui::Response {
    ui.scope(|ui| {
        let visuals = &mut ui.style_mut().visuals;
        for state in [
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
        ] {
            state.corner_radius = egui::CornerRadius::same(2);
        }
        ui.checkbox(value, label)
    })
    .inner
}

/// Single-line fields share button-row height, including read-only addresses.
pub fn input(text: &mut dyn egui::TextBuffer) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text)
        .margin(egui::vec2(10., 9.))
        .min_size(egui::vec2(0., 34.))
}

/// Explicit Button::fill overrides hover colors in egui, so primary controls use styles.
pub fn primary_style(ui: &mut egui::Ui, p: Palette) {
    let widgets = &mut ui.visuals_mut().widgets;
    for (state, fill) in [
        (&mut widgets.inactive, p.accent),
        (&mut widgets.hovered, p.accent_hover),
        (&mut widgets.active, p.accent_hover),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.fg_stroke.color = p.accent_foreground;
        state.bg_stroke = egui::Stroke::NONE;
        state.corner_radius = egui::CornerRadius::same(6);
    }
}

/// Caption surfaces are transparent at rest, matching the C# CaptionButton template.
pub fn caption_button(ui: &mut egui::Ui, icon: &str, tooltip: &str, p: Palette) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(30., 30.), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.hovered() || response.is_pointer_button_down_on() {
        ui.painter().rect_filled(rect, 6., p.subtle);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            6.,
            egui::Stroke::new(1., p.accent_text),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        icon,
        symbol(10.),
        if response.hovered() {
            p.text
        } else {
            p.secondary
        },
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), tooltip)
    });
    response.on_hover_text(tooltip)
}

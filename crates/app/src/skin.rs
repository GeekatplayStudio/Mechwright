//! Turns a theme into egui colours, sizes and spacing. No other view names a colour.
#![allow(dead_code)] // shared with the studio's other apps; not every helper is used here yet

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle, Vec2,
    style::{WidgetVisuals, Widgets},
};
use gp_theme::{Color, Theme};

use crate::fonts::STRONG;

/// Height of fields and small controls, and of buttons.
pub const CONTROL: f32 = 28.0;
pub const BUTTON: f32 = 32.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Skin {
    pub background: Color32,
    pub panel: Color32,
    /// Cards on a panel.
    pub elevated: Color32,
    pub hover: Color32,
    pub input: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    /// The accent for text and thin marks; readable on panels and cards.
    pub accent_2: Color32,
    pub on_accent: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub canvas: Color32,
    pub mask: Color32,
    pub dark: bool,
    /// Corners of controls and buttons.
    pub radius: f32,
    /// Corners of cards and strips.
    pub panel_radius: f32,
    pub gap: f32,
    pub line: f32,
    pub text_size: f32,
    pub shadow: f32,
}

const fn color(c: Color) -> Color32 {
    Color32::from_rgb(c.0[0], c.0[1], c.0[2])
}

/// Mixes `amount` of `top` into `base`, both opaque.
#[must_use]
pub fn mix(base: Color32, top: Color32, amount: f32) -> Color32 {
    let part = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * amount).round() as u8;
    Color32::from_rgb(part(base.r(), top.r()), part(base.g(), top.g()), part(base.b(), top.b()))
}

/// Red, green and blue of the X, Y and Z axes, on a dark and on a light view.
const AXES_ON_DARK: [Color32; 3] = [Color32::from_rgb(0xe5, 0x53, 0x4b), Color32::from_rgb(0x4c, 0xc3, 0x6a), Color32::from_rgb(0x6e, 0xa8, 0xfe)];
const AXES_ON_LIGHT: [Color32; 3] = [Color32::from_rgb(0xb8, 0x2a, 0x22), Color32::from_rgb(0x1b, 0x7a, 0x3a), Color32::from_rgb(0x1d, 0x5f, 0xc4)];

/// From nothing to the most, for results drawn on a part. The same in every
/// theme: people read them as numbers, beside a scale. Each step is lighter
/// than the last until the middle, so they differ without colour too.
const HEAT: [Color32; 5] = [Color32::from_rgb(0x2b, 0x4c, 0x9b), Color32::from_rgb(0x2a, 0x9d, 0xa6), Color32::from_rgb(0xc9, 0xdb, 0x5a), Color32::from_rgb(0xf0, 0xa2, 0x30), Color32::from_rgb(0xc8, 0x2b, 0x2b)];

/// The colour of a share from 0 to 1 of the most.
#[must_use]
pub fn heat(share: f64) -> Color32 {
    let at = share.clamp(0.0, 1.0) as f32 * (HEAT.len() - 1) as f32;
    let i = (at as usize).min(HEAT.len() - 2);
    mix(HEAT[i], HEAT[i + 1], at - i as f32)
}

/// The text size of a theme that changes nothing; sizes are given for it.
const NORMAL_TEXT: f32 = 13.0;

/// `color` let through by `amount`, from 0 (nothing) to 1 (all of it).
#[must_use]
pub fn faded(color: Color32, amount: f32) -> Color32 {
    color.gamma_multiply(amount.clamp(0.0, 1.0))
}

/// What casts a shadow. Only things that lie over the window do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    /// A handle on a picture.
    Knob,
    /// Messages and menus.
    Float,
    /// Dialogs.
    Window,
}

impl Skin {
    #[must_use]
    pub fn new(theme: &Theme) -> Self {
        let (c, s) = (&theme.colors, &theme.shape);
        Self {
            background: color(c.background),
            panel: color(c.panel),
            elevated: color(c.elevated),
            hover: color(c.hover),
            input: color(c.input),
            border: color(c.border),
            text: color(c.text),
            muted: color(c.text_muted),
            accent: color(c.accent),
            accent_2: color(c.accent_2.unwrap_or(c.accent)),
            on_accent: color(c.on_accent),
            success: color(c.success),
            warning: color(c.warning),
            danger: color(c.danger),
            canvas: color(c.canvas),
            mask: color(c.mask),
            dark: theme.dark,
            radius: s.corner_radius.clamp(0.0, 20.0),
            panel_radius: s.panel_radius.clamp(0.0, 20.0),
            gap: s.spacing,
            line: s.border_width,
            text_size: s.text_size,
            shadow: s.shadow.clamp(0.0, 2.0),
        }
    }

    /// The tint of a photo, which keeps its own colours.
    pub const AS_IT_IS: Color32 = Color32::WHITE;

    #[must_use]
    pub fn corner(&self) -> CornerRadius {
        CornerRadius::same(self.radius as u8)
    }

    /// Corners of small things: thumbnails in a row, badges on a picture.
    #[must_use]
    pub fn small_radius(&self) -> f32 {
        self.radius.min(4.0)
    }

    /// The hairline around cards, strips and controls.
    #[must_use]
    pub fn outline(&self) -> Stroke {
        Stroke::new(self.line, self.border)
    }

    /// The hairline of something under the pointer, or of the open card.
    #[must_use]
    pub fn outline_hot(&self) -> Stroke {
        Stroke::new(self.line.max(1.0), mix(self.border, self.text, 0.08))
    }

    /// The edge of a field that can be typed in or switched, stronger than a card's.
    #[must_use]
    pub fn field_edge(&self) -> Color32 {
        mix(self.border, self.muted, 0.62)
    }

    /// The rail of a slider or progress line, visible on any surface.
    #[must_use]
    pub fn track(&self) -> Color32 {
        faded(self.text, if self.dark { 0.12 } else { 0.14 })
    }

    /// A part of which other places matter more.
    #[must_use]
    pub fn track_solid(&self) -> Color32 {
        mix(self.panel, self.text, 0.35)
    }

    /// The colours of the X, Y and Z axes.
    #[must_use]
    pub const fn axes(&self) -> [Color32; 3] {
        if self.dark { AXES_ON_DARK } else { AXES_ON_LIGHT }
    }

    /// `color` standing out more from the background, for what is pointed at.
    #[must_use]
    pub fn lit(&self, color: Color32, amount: f32) -> Color32 {
        mix(color, if self.dark { Color32::WHITE } else { Color32::BLACK }, amount)
    }

    /// Over the whole window, while something is dropped on it.
    #[must_use]
    pub fn veil(&self) -> Color32 {
        faded(self.background, 0.82)
    }

    /// A size given for the normal text size, at the text size of this theme.
    #[must_use]
    pub fn sized(&self, at_normal: f32) -> f32 {
        at_normal * self.text_size / NORMAL_TEXT
    }

    /// Text and icons painted by hand; the size is as in `sized`.
    #[must_use]
    pub fn font(&self, at_normal: f32) -> FontId {
        FontId::proportional(self.sized(at_normal))
    }

    /// The text of the terminal.
    #[must_use]
    pub fn mono(&self, at_normal: f32) -> FontId {
        FontId::monospace(self.sized(at_normal))
    }

    /// Numbers painted by hand.
    #[must_use]
    pub fn digits(&self) -> FontId {
        FontId::monospace(self.sized(12.0))
    }

    /// Behind a label that lies on the picture.
    #[must_use]
    pub fn scrim(&self) -> Color32 {
        faded(self.panel, 0.9)
    }

    /// Fill of the chosen one of several choices: a breath of the accent.
    #[must_use]
    pub fn tint(&self) -> Color32 {
        faded(self.accent, 0.13)
    }

    /// The main button under the pointer.
    #[must_use]
    pub fn accent_hot(&self) -> Color32 {
        mix(self.accent, Color32::WHITE, 0.16)
    }

    /// The ring around the control that has the keys. It lies outside the
    /// control, on the panel, the card or the view.
    #[must_use]
    pub fn focus_ring(&self) -> Stroke {
        Stroke::new(2.0, self.accent_2)
    }

    /// How much of a control that cannot be used is let through.
    pub const DISABLED: f32 = 0.55;

    /// Text of a control that cannot be used, as it comes out on `under`.
    #[must_use]
    pub fn disabled_text(&self, under: Color32) -> Color32 {
        mix(under, self.text, Self::DISABLED)
    }

    /// Line around the current frame and other chosen pictures.
    #[must_use]
    pub const fn ring(&self) -> Color32 {
        self.accent
    }

    #[must_use]
    pub fn small_size(&self) -> f32 {
        (self.text_size - 2.0).max(9.0)
    }

    /// Titles of dialogs and of the app.
    #[must_use]
    pub fn title_size(&self) -> f32 {
        self.text_size + 2.0
    }

    /// The one large line on the welcome screen.
    #[must_use]
    pub fn hero_size(&self) -> f32 {
        (self.text_size * 2.3).round()
    }

    #[must_use]
    pub fn cast(&self, depth: Depth) -> Shadow {
        let (y, blur, alpha) = match depth {
            Depth::Knob => (1, 4, 0.45),
            Depth::Float => (6, 18, 0.4),
            Depth::Window => (12, 36, 0.5),
        };
        let alpha = (alpha * self.shadow * 255.0).clamp(0.0, 255.0) as u8;
        Shadow { offset: [0, y], blur, spread: 0, color: Color32::from_black_alpha(alpha) }
    }

    /// Dialogs and the help window.
    pub fn window(&self) -> egui::Frame {
        egui::Frame::new()
            .fill(self.panel)
            .stroke(Stroke::new(self.line.max(1.0), self.border))
            .corner_radius(CornerRadius::same(self.panel_radius as u8 + 2))
            .inner_margin(Margin::symmetric(20, 18))
            .shadow(self.cast(Depth::Window))
    }

    /// A card on a panel.
    pub fn card(&self) -> egui::Frame {
        egui::Frame::new()
            .fill(self.elevated)
            .stroke(self.outline())
            .corner_radius(CornerRadius::same(self.panel_radius as u8))
            .inner_margin(Margin::symmetric(14, 12))
    }

    pub fn apply(&self, ctx: &egui::Context, animate: bool) {
        ctx.set_theme(if self.dark { egui::Theme::Dark } else { egui::Theme::Light });
        ctx.all_styles_mut(|style| {
            self.spacing(style);
            self.fonts(style);
            style.visuals = self.visuals();
            // Nothing moves for longer than this, and nothing at all for
            // someone who has asked the system for less movement.
            let animate = animate && !crate::access::calm();
            style.animation_time = if animate { 0.15 } else { 0.0 };
            if !animate {
                style.scroll_animation = egui::style::ScrollAnimation::none();
            }
        });
    }

    fn spacing(&self, style: &mut egui::Style) {
        let s = &mut style.spacing;
        s.item_spacing = Vec2::new(self.gap, self.gap);
        s.button_padding = Vec2::new(10.0, 5.0);
        s.interact_size.y = CONTROL;
        s.icon_width = self.text_size + 3.0;
        s.icon_width_inner = self.text_size - 4.0;
        s.combo_width = 80.0;
        s.slider_width = 120.0;
        s.slider_rail_height = 4.0;
        s.window_margin = Margin::same(14);
        s.menu_margin = Margin::same(6);
        s.tooltip_width = 320.0;
        s.scroll = egui::style::ScrollStyle::thin();
        style.interaction.tooltip_delay = 0.35;
        style.interaction.selectable_labels = false;
    }

    fn fonts(&self, style: &mut egui::Style) {
        let size = self.text_size;
        let proportional = |s: f32| FontId::new(s, FontFamily::Proportional);
        let strong = |s: f32| FontId::new(s, FontFamily::Name(STRONG.into()));
        style.text_styles = [
            (TextStyle::Small, proportional(self.small_size())),
            (TextStyle::Body, proportional(size)),
            (TextStyle::Button, proportional(size)),
            (TextStyle::Heading, strong(self.title_size())),
            (TextStyle::Monospace, FontId::new(size - 2.0, FontFamily::Monospace)),
        ]
        .into();
    }

    pub fn visuals(&self) -> egui::Visuals {
        let mut v = if self.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        let corner = self.corner();
        let state = |fill: Color32, line: Stroke, text: Color32| WidgetVisuals {
            bg_fill: fill,
            weak_bg_fill: fill,
            bg_stroke: line,
            corner_radius: corner,
            fg_stroke: Stroke::new(1.5, text),
            expansion: 0.0,
        };
        // egui's own fields and menus show keyboard focus like hover, so hover gets a thin line.
        let hot = Stroke::new(self.line.max(1.0), self.field_edge());
        let on = Stroke::new(self.line.max(1.5), self.accent);
        v.widgets = Widgets {
            noninteractive: state(self.panel, self.outline(), self.text),
            inactive: state(self.elevated, self.outline(), self.text),
            hovered: state(self.hover, hot, self.text),
            active: state(self.hover, on, self.text),
            open: state(self.hover, on, self.text),
        };
        v.disabled_alpha = Self::DISABLED;
        v.selection.bg_fill = mix(self.elevated, self.accent, if self.dark { 0.26 } else { 0.3 });
        v.selection.stroke = Stroke::new(1.5, self.text);
        v.override_text_color = None;
        v.weak_text_color = Some(self.muted);
        v.hyperlink_color = self.accent_2;
        v.faint_bg_color = self.elevated;
        v.extreme_bg_color = self.input;
        v.text_edit_bg_color = Some(self.input);
        v.code.bg_color = self.input;
        v.warn_fg_color = self.warning;
        v.error_fg_color = self.danger;
        v.window_fill = self.panel;
        v.panel_fill = self.panel;
        v.window_stroke = self.outline();
        v.window_corner_radius = CornerRadius::same(self.panel_radius as u8 + 2);
        v.menu_corner_radius = corner;
        v.window_shadow = self.cast(Depth::Window);
        v.popup_shadow = self.cast(Depth::Float);
        v.slider_trailing_fill = true;
        v.handle_shape = egui::style::HandleShape::Circle;
        v
    }
}


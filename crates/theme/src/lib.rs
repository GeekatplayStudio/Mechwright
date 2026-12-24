//! Themes are data: a skin is one JSON file the user can edit and share.

mod color;
mod load;

pub use color::{Color, contrast};
pub use load::{MAX_SKIN_BYTES, load_all, write_example_skin};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Colors {
    pub background: Color,
    pub panel: Color,
    pub elevated: Color,
    pub hover: Color,
    pub input: Color,
    pub border: Color,
    pub text: Color,
    pub text_muted: Color,
    pub accent: Color,
    /// Text and icons on top of `accent`.
    pub on_accent: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    /// Area around the image. Neutral, so it does not distort colour judgement.
    pub canvas: Color,
    /// Tint for painted supports. Must stand out from footage.
    pub mask: Color,
    /// A second accent for text and thin marks on panels, where `accent` itself would be too
    /// dim or too bright to read. `null` uses the accent.
    pub accent_2: Option<Color>,
}

/// The same values as `themes/geekatplay-dark.json`.
impl Default for Colors {
    fn default() -> Self {
        let c = |rgb: u32| {
            let [_, r, g, b] = rgb.to_be_bytes();
            Color([r, g, b])
        };
        Self {
            background: c(0x11_13_15),
            panel: c(0x17_19_1c),
            elevated: c(0x1e_21_26),
            hover: c(0x26_2a_30),
            input: c(0x11_13_15),
            border: c(0x27_2b_31),
            text: c(0xe6_e8_eb),
            text_muted: c(0x90_97_a0),
            accent: c(0xd9_a4_41),
            on_accent: c(0x1a_14_08),
            success: c(0x4c_c3_8a),
            warning: c(0xe0_a6_4a),
            danger: c(0xef_6f_68),
            canvas: c(0x12_12_12),
            mask: c(0xff_3f_a4),
            accent_2: Some(c(0x00f0_c364)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Shape {
    /// Buttons and fields.
    pub corner_radius: f32,
    pub spacing: f32,
    /// The hairline around cards, strips and controls.
    pub border_width: f32,
    pub text_size: f32,
    /// Cards and strips. Dialogs are a little rounder.
    pub panel_radius: f32,
    /// Strength of the shadow under dialogs and messages: 0 is none, 1 is normal.
    pub shadow: f32,
}

impl Default for Shape {
    fn default() -> Self {
        Self {
            corner_radius: 6.0,
            spacing: 8.0,
            border_width: 1.0,
            text_size: 13.0,
            panel_radius: 8.0,
            shadow: 1.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author: String,
    pub dark: bool,
    #[serde(default)]
    pub colors: Colors,
    #[serde(default)]
    pub shape: Shape,
}

#[derive(Debug, thiserror::Error)]
pub enum ThemeError {
    #[error("{file}: {reason}")]
    Invalid { file: String, reason: String },
}

const BUILT_IN: [&str; 5] = [
    include_str!("../themes/geekatplay-dark.json"),
    include_str!("../themes/geekatplay-light.json"),
    include_str!("../themes/high-contrast.json"),
    include_str!("../themes/neutral-grey.json"),
    include_str!("../themes/midnight.json"),
];

/// The default theme comes first.
pub fn built_in() -> Vec<Theme> {
    // A damaged built-in cannot ship: the tests require all of them.
    BUILT_IN.iter().filter_map(|json| serde_json::from_str(json).ok()).collect()
}

#[cfg(test)]
mod tests;

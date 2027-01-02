//! Brilliant semantic color policy.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemePreference {
    Light,
    Dark,
    #[default]
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
}

impl ThemePreference {
    pub fn resolve(self, system: Appearance) -> Appearance {
        match self {
            Self::Light => Appearance::Light,
            Self::Dark => Appearance::Dark,
            Self::System => system,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub canvas: u32,
    pub surface: u32,
    pub border: u32,
    pub ink: u32,
    pub muted: u32,
    pub action: u32,
    pub action_ink: u32,
    pub active_tab: u32,
    pub active_ink: u32,
    pub grid: u32,
    pub sage: u32,
    pub sage_ink: u32,
    pub aqua: u32,
    pub ice: u32,
    pub peach: u32,
    pub peach_ink: u32,
    pub switch_off: u32,
    pub switch_border: u32,
}

impl Palette {
    pub fn for_appearance(appearance: Appearance) -> Self {
        match appearance {
            Appearance::Light => Self {
                canvas: 0xffffff,
                surface: 0xf5f3f1,
                border: 0xe4e4e4,
                ink: 0x000000,
                muted: 0x666666,
                action: 0x29cc57,
                action_ink: 0x002107,
                active_tab: 0x000000,
                active_ink: 0xffffff,
                grid: 0xebe8e5,
                sage: 0xe7eee2,
                sage_ink: 0x1a7a3a,
                aqua: 0xeaf7f6,
                ice: 0xf0f8fa,
                peach: 0xffede0,
                peach_ink: 0xb43414,
                switch_off: 0x8b949b,
                switch_border: 0x666666,
            },
            Appearance::Dark => Self {
                canvas: 0x101214,
                surface: 0x1c2023,
                border: 0x444a50,
                ink: 0xf5f3f1,
                muted: 0xb8bec3,
                action: 0x29cc57,
                action_ink: 0x002107,
                active_tab: 0x000000,
                active_ink: 0xffffff,
                grid: 0x30363b,
                sage: 0x243228,
                sage_ink: 0x9cd5ac,
                aqua: 0x213337,
                ice: 0x263439,
                peach: 0x382b23,
                peach_ink: 0xffb296,
                switch_off: 0x8b949b,
                switch_border: 0xb8bec3,
            },
        }
    }
}

pub const TITLE_FONTS: &[&str] = &[
    "Source Serif 4",
    "Lora",
    "Noto Serif SC",
    "Georgia",
    "SimSun",
];
pub const BODY_FONTS: &[&str] = &["DM Sans", "Noto Sans SC", "Segoe UI", "Microsoft YaHei"];
pub const MONO_FONTS: &[&str] = &["JetBrains Mono", "Cascadia Mono", "Consolas"];
pub const CODE_STAGE_BG: u32 = 0x141619;
pub const CODE_STAGE_INK: u32 = 0xf5f3f1;
pub const CODE_BLOCK_BG: u32 = 0x1f2329;
pub const CODE_STAGE_MUTED: u32 = 0x9aa2ac;
pub const CODE_STAGE_BORDER: u32 = 0x2d323b;
pub const CODE_COMMENT: u32 = 0x8b949e;
pub const CODE_STRING: u32 = 0xa5d6ff;
pub const CODE_KEYWORD: u32 = 0xff7b72;
pub const CODE_CONSTANT: u32 = 0x79c0ff;
pub const CODE_FUNCTION: u32 = 0xd2a8ff;
pub const CODE_TYPE: u32 = 0xffa657;
pub const TOP_BAR_HEIGHT: f32 = 52.0;
pub const MAX_TOP_BAR_ACTIONS: usize = 4;

pub trait ColorContrast {
    fn contrast(self, other: u32) -> f64;
}

impl ColorContrast for u32 {
    fn contrast(self, other: u32) -> f64 {
        fn luminance(color: u32) -> f64 {
            let linear = |shift: u32| {
                let c = ((color >> shift) & 255_u32) as f64 / 255.0;
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(16) + 0.7152 * linear(8) + 0.0722 * linear(0)
        }
        let a = luminance(self);
        let b = luminance(other);
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
}

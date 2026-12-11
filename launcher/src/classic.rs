//! Launcher-only styling for the classic desktop look.
use gpui::{point, px, rgb, BoxShadow, Hsla};

/// GPUI resolves this per platform, like Swing's logical UI font.
pub const FONT: &str = ".SystemUIFont";

pub const BUTTON: u32 = 0xe2e2e2;
pub const BUTTON_HOVER: u32 = 0xf0f0f0;
pub const BUTTON_PRESSED: u32 = 0xb8cfe5;
pub const BUTTON_EDGE: u32 = 0x666c72;
pub const BUTTON_INK: u32 = 0x252525;
pub const SELECTED_DARK: u32 = 0x3d5265;
pub const PANEL_EDGE: u32 = 0x606060;

// These tokens keep the role names and the existing control dimensions.
pub mod radius {
    pub const MODAL: f32 = 0.;
    pub const PANEL: f32 = 0.;
    pub const POPOVER: f32 = 0.;
    pub const LARGE: f32 = 0.;
    pub const ROW: f32 = 0.;
    pub const CONTROL: f32 = 0.;
    pub const SMALL: f32 = 0.;
}

pub fn bevel(pressed: bool) -> Vec<BoxShadow> {
    let light: Hsla = rgb(0xffffff).into();
    let dark: Hsla = rgb(0x52575d).into();
    let (near, far) = if pressed {
        (dark, light)
    } else {
        (light, dark)
    };
    [(1., near), (-1., far)]
        .into_iter()
        .map(|(offset, color)| BoxShadow {
            color,
            offset: point(px(offset), px(offset)),
            blur_radius: px(0.5),
            spread_radius: px(0.),
            inset: true,
        })
        .collect()
}

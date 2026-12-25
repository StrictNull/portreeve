//! The colours a terminal can ask for.

use gpui_kit::*;

/// The sixteen named colours, for dark and for light backgrounds.
const DARK: [u32; 16] = [
    0x1d1f21, 0xcc6666, 0xb5bd68, 0xf0c674, 0x81a2be, 0xb294bb, 0x8abeb7, 0xc5c8c6, 0x666666,
    0xd54e53, 0xb9ca4a, 0xe7c547, 0x7aa6da, 0xc397d8, 0x70c0b1, 0xeaeaea,
];

const LIGHT: [u32; 16] = [
    0x1d1f21, 0xc82829, 0x5f7a00, 0xa36b00, 0x3465a4, 0x8959a8, 0x2a8a8f, 0x6e706c, 0x4d4d4c,
    0xe0403c, 0x718c00, 0xb58900, 0x4271ae, 0xa36ac7, 0x3e999f, 0xffffff,
];

pub(super) fn indexed(index: u8, dark: bool) -> Hsla {
    let value = match index {
        0..=15 => (if dark { DARK } else { LIGHT })[index as usize],
        // A 6×6×6 colour cube, then a ramp of greys.
        16..=231 => {
            let i = index as u32 - 16;
            let level = |v: u32| if v == 0 { 0 } else { 55 + 40 * v };
            (level(i / 36) << 16) | (level(i / 6 % 6) << 8) | level(i % 6)
        }
        _ => {
            let grey = 8 + 10 * (index as u32 - 232);
            (grey << 16) | (grey << 8) | grey
        }
    };
    rgb(value).into()
}

pub(super) fn color(color: vt100::Color, dark: bool) -> Option<Hsla> {
    match color {
        vt100::Color::Default => None,
        vt100::Color::Idx(i) => Some(indexed(i, dark)),
        vt100::Color::Rgb(r, g, b) => {
            Some(rgb(((r as u32) << 16) | ((g as u32) << 8) | b as u32).into())
        }
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: the UI kit has a `test` macro of its own.
    use super::{color, indexed};
    use gpui_kit::Hsla;

    #[test]
    fn colours_cover_the_whole_table() {
        let to_rgb = |c: Hsla| {
            let c = c.to_rgb();
            (
                (c.r * 255.).round() as u8,
                (c.g * 255.).round() as u8,
                (c.b * 255.).round() as u8,
            )
        };
        assert_eq!(to_rgb(indexed(16, true)), (0, 0, 0));
        assert_eq!(to_rgb(indexed(231, true)), (255, 255, 255));
        assert_eq!(to_rgb(indexed(196, true)), (255, 0, 0));
        assert_eq!(to_rgb(indexed(232, true)), (8, 8, 8));
        assert_eq!(to_rgb(indexed(255, true)), (238, 238, 238));
        assert!(color(vt100::Color::Default, true).is_none());
    }
}

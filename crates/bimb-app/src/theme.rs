use gpui::{Hsla, Rgba, rgb, rgba};

/// Warm neutral desktop palette for Bimb Studio.
pub struct Theme;

impl Theme {
    // Surfaces
    pub fn bg_sidebar() -> Rgba {
        rgb(0xeae8e8)
    }
    pub fn bg_canvas() -> Rgba {
        rgb(0xf5f4f3)
    }
    pub fn bg_stage_well() -> Rgba {
        rgb(0xecebea)
    }
    pub fn bg_card() -> Rgba {
        rgb(0xffffff)
    }
    pub fn bg_card_hover() -> Rgba {
        rgb(0xf8f7f7)
    }
    pub fn bg_pill() -> Rgba {
        rgb(0xefeded)
    }

    // Hairline borders (translucent ink)
    pub fn border() -> Rgba {
        rgba(0x211d2214)
    }
    pub fn border_strong() -> Rgba {
        rgba(0x211d2226)
    }

    // Text hierarchy
    pub fn text_primary() -> Rgba {
        rgb(0x232225)
    }
    pub fn text_secondary() -> Rgba {
        rgb(0x565458)
    }
    pub fn text_muted() -> Rgba {
        rgb(0x757376)
    }

    // Accents
    pub fn accent() -> Rgba {
        rgb(0x333136)
    }
    pub fn accent_soft() -> Rgba {
        rgba(0x322e3914)
    }
    pub fn success() -> Rgba {
        rgb(0x237450)
    }
    pub fn success_soft() -> Rgba {
        rgba(0x1e80541a)
    }
    // Timeline clip lanes
    pub fn clip_video() -> Rgba {
        rgb(0xe1e8f3)
    }
    pub fn clip_video_border() -> Rgba {
        rgb(0xb9c9df)
    }
    pub fn clip_caption() -> Rgba {
        rgb(0xfbfafa)
    }
    pub fn clip_caption_border() -> Rgba {
        rgb(0xd9d6d8)
    }

    /// Parses a `#RRGGBB` hex string for rendering style swatches on the 9:16 stage.
    pub fn parse_hex(hex: &str, fallback: u32) -> Hsla {
        let trimmed = hex.trim().trim_start_matches('#');
        if trimmed.len() == 6 {
            if let Ok(val) = u32::from_str_radix(trimmed, 16) {
                return rgb(val).into();
            }
        }
        rgb(fallback).into()
    }
}

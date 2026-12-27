use gpui::{AssetSource, SharedString, Styled, Svg, px, svg};
use std::borrow::Cow;

/// Monochrome paths on a 24-point grid. GPUI applies the foreground color.
pub struct Icons;
impl AssetSource for Icons {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        let drawing = match path {
            "panel" => r#"<rect x="3" y="3" width="18" height="18" rx="4"/><path d="M9 3v18"/>"#,
            "new" => {
                r#"<path d="M8 18H6a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3h12a3 3 0 0 1 3 3v9a3 3 0 0 1-3 3h-5l-5 4zM8 10h.2m3.8 0h.2m3.8 0h.2"/>"#
            }
            "library" => r#"<path d="M3 4h5v16H3zM8 4h5v16H8zM3 9h10M14 5l4-1 4 15-4 1z"/>"#,
            "styles" => {
                r#"<path d="M4 14l8-8 2 2 5-5a2 2 0 0 1 3 3l-5 5 2 2-8 8zM8 10l7 7M4 14l-2 2 7 7 2-2M5 19l2-2"/>"#
            }
            "folder" => r#"<path d="M2 7q0-3 3-3h5l3 3h6q3 0 3 3v7q0 3-3 3H5q-3 0-3-3z"/>"#,
            "down" => r#"<path d="M6 9l6 6 6-6"/>"#,
            "right" => r#"<path d="M9 6l6 6-6 6"/>"#,
            "plus" => r#"<path d="M12 5v14M5 12h14"/>"#,
            "close" => r#"<path d="M6 6l12 12M6 18L18 6"/>"#,
            "up" => r#"<path stroke-width="2.4" d="M12 20V4M5 11l7-7 7 7"/>"#,
            "frame" => r#"<rect x="6" y="2" width="12" height="20" rx="2"/>"#,
            "film" => {
                r#"<path d="M3 10h18v9q0 2-2 2H5q-2 0-2-2zM3 10L2 6l18-4 1 4zM7 5l4 3M14 4l4 3"/><path fill="black" stroke="none" d="M10 12l6 3.5-6 3.5z"/>"#
            }
            "play" => r#"<circle cx="12" cy="12" r="9"/><path d="M10 8l6 4-6 4z"/>"#,
            "check" => r#"<path d="M4 12l5 5L20 6"/>"#,
            "mark" => {
                r#"<path fill="black" stroke="none" fill-rule="evenodd" d="M2 6Q2 2 6 2H13Q21 2 19 10Q26 20 14 22H6Q2 22 2 18ZM9 7V17L17 12Z"/>"#
            }
            _ => return Ok(None),
        };
        Ok(Some(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">{drawing}</svg>"#).into_bytes().into()))
    }
    fn list(&self, _: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(vec![])
    }
}

pub fn icon(name: &'static str, size: f32) -> Svg {
    svg()
        .text_color(gpui::rgb(0x646266))
        .path(name)
        .size(px(size))
        .flex_none()
}

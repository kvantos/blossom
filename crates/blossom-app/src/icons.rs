//! Small outline icons (24×24, drawn in the text colour) for the diagram
//! tools and the editor's formatting toolbar.

use std::sync::LazyLock;

use iced::widget::svg;
use iced::{Element, Theme};

use crate::app::Message;

/// Starts an outline icon.
macro_rules! icon {
    ($name:ident, $body:literal) => {
        pub static $name: LazyLock<svg::Handle> = LazyLock::new(|| {
            svg::Handle::from_memory(
                concat!(
                    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">"##,
                    $body,
                    "</svg>"
                )
                .as_bytes(),
            )
        });
    };
}

// Diagram tools.
icon!(
    SELECT,
    r##"<path d="M5 3.5l13 7.2-5.6 1.6-2.6 5.6z"/><path d="M12.6 12.4l4.4 6.1"/>"##
);
icon!(
    PEN,
    r##"<path d="M4 18c2.5-4 4.5-9 7-9s1.5 7 4 7 3-4 5-6"/>"##
);
icon!(LINE, r##"<path d="M5 19L19 5"/>"##);
icon!(ARROW, r##"<path d="M5 19L19 5"/><path d="M10 5h9v9"/>"##);
icon!(
    RECT,
    r##"<rect x="4" y="6" width="16" height="12" rx="1.5"/>"##
);
icon!(ELLIPSE, r##"<ellipse cx="12" cy="12" rx="8.5" ry="6.5"/>"##);
icon!(DIAMOND, r##"<path d="M12 3.5l8.5 8.5-8.5 8.5L3.5 12z"/>"##);
icon!(TEXT, r##"<path d="M5 6V4.5h14V6M12 4.5v15M9 19.5h6"/>"##);

// Formatting.
icon!(
    LINK,
    r##"<path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1"/><path d="M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1"/>"##
);
icon!(
    LIST,
    r##"<path d="M9 6h11M9 12h11M9 18h11"/><circle cx="4.5" cy="6" r="1"/><circle cx="4.5" cy="12" r="1"/><circle cx="4.5" cy="18" r="1"/>"##
);
icon!(
    CHECKBOX,
    r##"<rect x="3.5" y="4" width="7" height="7" rx="1.2"/><path d="M5.3 7.6l1.4 1.4 2.4-3"/><rect x="3.5" y="14" width="7" height="7" rx="1.2"/><path d="M14 7.5h6.5M14 17.5h6.5"/>"##
);
icon!(
    INDENT,
    r##"<path d="M4 5h16M11 10h9M11 14h9M4 19h16"/><path d="M4 9l3 3-3 3"/>"##
);
icon!(
    OUTDENT,
    r##"<path d="M4 5h16M11 10h9M11 14h9M4 19h16"/><path d="M7 9l-3 3 3 3"/>"##
);
icon!(CODE, r##"<path d="M8.5 7L3.5 12l5 5M15.5 7l5 5-5 5"/>"##);

// Pictures (S31) and export (S32).
icon!(
    PICTURE,
    r##"<rect x="3.5" y="4.5" width="17" height="15" rx="2"/><circle cx="9" cy="10" r="1.6"/><path d="M20.5 15.5l-4.5-4.5L6.5 19.5"/>"##
);
icon!(
    CHECK,
    r##"<path d="M3.5 15l3.8-10h.8l3.8 10M5 11.5h5.4"/><path d="M12 17.5l3 3 6-7"/>"##
);
icon!(
    EXPORT,
    r##"<path d="M12 15V4M7.5 8.5L12 4l4.5 4.5M4.5 14v4a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-4"/>"##
);

// Folding in the outline and the sidebar (S04 R9).
icon!(CHEVRON_RIGHT, r##"<path d="M9 6l6 6-6 6"/>"##);
icon!(CHEVRON_DOWN, r##"<path d="M6 9l6 6 6-6"/>"##);

// The diagram editor's grid (S15).
icon!(
    GRID,
    r##"<circle cx="6" cy="6" r="1.2"/><circle cx="12" cy="6" r="1.2"/><circle cx="18" cy="6" r="1.2"/><circle cx="6" cy="12" r="1.2"/><circle cx="12" cy="12" r="1.2"/><circle cx="18" cy="12" r="1.2"/><circle cx="6" cy="18" r="1.2"/><circle cx="12" cy="18" r="1.2"/><circle cx="18" cy="18" r="1.2"/>"##
);

// Dates and the read view's actions (S14).
icon!(
    CALENDAR,
    r##"<rect x="3.5" y="5" width="17" height="15" rx="2"/><path d="M3.5 10h17M8 3v4M16 3v4"/>"##
);
icon!(
    UNDO,
    r##"<path d="M9 14L4 9l5-5"/><path d="M4 9h10.5a5.5 5.5 0 0 1 0 11H11"/>"##
);
icon!(
    REDO,
    r##"<path d="M15 14l5-5-5-5"/><path d="M20 9H9.5a5.5 5.5 0 0 0 0 11H13"/>"##
);
icon!(
    DIAGRAM,
    r##"<rect x="3" y="4" width="7" height="6" rx="1"/><circle cx="17.5" cy="17" r="3.5"/><path d="M6.5 10v4.5a2.5 2.5 0 0 0 2.5 2.5H14"/>"##
);
icon!(
    MOVE,
    r##"<path d="M3.5 7.5V18a1.5 1.5 0 0 0 1.5 1.5h14a1.5 1.5 0 0 0 1.5-1.5V9A1.5 1.5 0 0 0 19 7.5h-7L10 5H5a1.5 1.5 0 0 0-1.5 1.5z"/><path d="M9 13.5h6M12.5 11l2.5 2.5-2.5 2.5"/>"##
);
icon!(
    ARCHIVE,
    r##"<rect x="3" y="4" width="18" height="5" rx="1"/><path d="M5 9v9.5A1.5 1.5 0 0 0 6.5 20h11a1.5 1.5 0 0 0 1.5-1.5V9M10 13h4"/>"##
);
icon!(
    TRASH,
    r##"<path d="M4 6.5h16M9 6.5V4.5h6v2M6.5 6.5l1 13h9l1-13M10 10.5v6M14 10.5v6"/>"##
);
icon!(
    EDIT,
    r##"<path d="M4 20h4L19 9l-4-4L4 16z"/><path d="M13 7l4 4"/>"##
);

/// `handle` at `size` pixels, in the text colour (or the primary button's
/// text colour when `on_primary`).
/// `handle` at `size` in the faint text colour, for a disabled button.
pub fn dim<'a>(handle: &svg::Handle, size: f32) -> Element<'a, Message> {
    svg(handle.clone())
        .width(size)
        .height(size)
        .style(|theme: &Theme, _| svg::Style {
            color: Some(theme.palette().text.scale_alpha(0.4)),
        })
        .into()
}

pub fn view<'a>(handle: &svg::Handle, size: f32, on_primary: bool) -> Element<'a, Message> {
    svg(handle.clone())
        .width(size)
        .height(size)
        .style(move |theme: &Theme, _| svg::Style {
            color: Some(if on_primary {
                theme.extended_palette().primary.base.text
            } else {
                theme.palette().text
            }),
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_build() {
        for h in [
            &SELECT, &PEN, &LINE, &ARROW, &RECT, &ELLIPSE, &DIAMOND, &TEXT, &LINK, &LIST,
            &CHECKBOX, &CODE, &INDENT, &OUTDENT, &PICTURE, &EXPORT, &CHECK,
        ] {
            let _ = LazyLock::force(h);
        }
    }
}

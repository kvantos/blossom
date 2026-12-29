//! Draws the app's view into a PNG without a window (tests only), for
//! looking at a screen where there is no desktop to open one on:
//!
//! ```sh
//! BLOSSOM_SNAP_DIR=target/snaps cargo test -p blossom-app snap_
//! ```
//!
//! Without the variable nothing is drawn. Clicks and typing aren't
//! simulated there; a test puts the app in the state it wants to show.
//! [`play`] sends pointer events to a widget instead.

use std::path::PathBuf;

use iced::advanced::renderer::{Headless as _, Style};
use iced::advanced::widget::Tree;
use iced::advanced::{Layout, layout, mouse};
use iced::{Element, Font, Pixels, Point, Rectangle, Size, Theme};

/// Whether pictures are wanted.
pub fn wanted() -> Option<PathBuf> {
    std::env::var_os("BLOSSOM_SNAP_DIR").map(PathBuf::from)
}

/// Draws `view` at `width`×`height` into `<dir>/<name>.png`.
pub fn save<M>(name: &str, theme: &Theme, view: Element<'_, M>, (width, height): (u16, u16)) {
    let Some(dir) = wanted() else { return };
    let mut renderer = iced::futures::executor::block_on(iced::Renderer::new(
        Font::DEFAULT,
        Pixels(16.0),
        Some("tiny-skia"),
    ))
    .unwrap();
    let size = Size::new(f32::from(width), f32::from(height));
    let mut view = view;
    let mut tree = Tree::new(&view);
    let limits = layout::Limits::new(Size::ZERO, size);
    // Twice: `responsive` and the editor's colours settle on the first.
    let mut node = layout::Node::default();
    for _ in 0..2 {
        tree.diff(&view);
        node = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
    }
    let palette = theme.palette();
    view.as_widget().draw(
        &tree,
        &mut renderer,
        theme,
        &Style {
            text_color: palette.text,
        },
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        &Rectangle::new(Point::ORIGIN, size),
    );
    let (w, h) = (u32::from(width), u32::from(height));
    let pixels = renderer.screenshot(Size::new(w, h), 1.0, palette.background);
    std::fs::create_dir_all(&dir).unwrap();
    image::save_buffer(
        dir.join(format!("{name}.png")),
        &pixels,
        w,
        h,
        image::ExtendedColorType::Rgba8,
    )
    .unwrap();
}

/// Sends `events` (where the pointer is, then what it does) to `view` as
/// the window would, applying each message to `state` before the next one.
/// What was said.
pub fn play<S, M>(
    state: &mut S,
    view: impl Fn(&S) -> Element<'static, M>,
    apply: impl Fn(&mut S, &M),
    events: &[(Point, iced::Event)],
    size: Size,
) -> Vec<M> {
    let renderer = iced::futures::executor::block_on(iced::Renderer::new(
        Font::DEFAULT,
        Pixels(16.0),
        Some("tiny-skia"),
    ))
    .unwrap();
    let mut tree = Tree::new(view(state));
    let mut all = Vec::new();
    for (at, event) in events {
        let mut view = view(state);
        tree.diff(&view);
        let limits = layout::Limits::new(Size::ZERO, size);
        let node = view.as_widget_mut().layout(&mut tree, &renderer, &limits);
        let mut said = Vec::new();
        view.as_widget_mut().update(
            &mut tree,
            event,
            Layout::new(&node),
            mouse::Cursor::Available(*at),
            &renderer,
            &mut iced::advanced::clipboard::Null,
            &mut iced::advanced::Shell::new(&mut said),
            &Rectangle::new(Point::ORIGIN, size),
        );
        for m in &said {
            apply(state, m);
        }
        all.extend(said);
    }
    all
}

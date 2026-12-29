//! The read view: core's render blocks as iced widgets.
//!
//! Images are drawn from [`Picture`]s the app loads through the worker,
//! keyed by the link path as written; one not loaded yet shows its name.

use std::cell::Cell;
use std::collections::HashMap;

use blossom_core::render::{Block, Span, Style};
use iced::widget::text::Span as TextSpan;
use iced::widget::{
    button, checkbox, column, container, image, rich_text, row, rule, span, svg, text,
};
use iced::{Color, ContentFit, Element, Fill, Font, Length, Theme, font};

use crate::select::{Pick, Picked, Selectable};
use crate::settings::Settings;
use crate::{fonts, style};

/// Colours and fonts spans need (they are built without the theme).
#[derive(Clone, Copy, Debug)]
pub struct Ink {
    /// Links.
    pub link: Color,
    /// Timestamps.
    pub date: Color,
    /// Note text.
    pub body: Font,
    /// Code, drawers: the editor's font.
    pub code: Font,
    /// Note text size.
    pub size: u32,
    /// Chinese characters in percent of the letters beside them (S30 R3).
    pub cjk: u32,
    /// A dark theme: code blocks' syntax colours follow it (S23 R5).
    pub dark: bool,
}

impl Ink {
    /// The colours of `theme` and the fonts of `settings`.
    #[must_use]
    pub fn of(theme: &Theme, settings: &Settings) -> Ink {
        Ink {
            link: style::link(theme),
            date: theme.palette().warning,
            body: fonts::named(settings.read_font.as_deref(), Font::DEFAULT),
            code: fonts::named(settings.editor_font.as_deref(), Font::MONOSPACE),
            size: settings.read_size,
            cjk: settings.cjk_size,
            dark: theme.extended_palette().is_dark,
        }
    }

    /// The same colours with the app's own fonts and size, for note text
    /// shown outside the read view (the outline).
    #[must_use]
    pub fn ui(self) -> Ink {
        Ink {
            body: Font::DEFAULT,
            code: Font::MONOSPACE,
            size: 15,
            cjk: 100,
            ..self
        }
    }
}

/// What clicks in the read view produce.
pub struct Actions<M> {
    /// A link target was clicked.
    pub link: fn(String) -> M,
    /// The checkbox of the item at this byte offset (in the rendered text)
    /// was clicked.
    pub check: fn(usize) -> M,
    /// An image's button: the link path as written.
    pub image: fn(String) -> M,
    /// A code block's Copy button: its text (S23 R3).
    pub copy: fn(String) -> M,
    /// The pointer selects text (S27).
    pub pick: fn(Pick) -> M,
    /// A right click on a link or a picture: its target (S31 R5).
    pub menu: fn(String) -> M,
}

/// What every block needs to draw itself.
struct Page<'a, M> {
    ink: Ink,
    on: Actions<M>,
    pictures: &'a Pictures,
    picked: Option<Picked>,
    /// The next piece's number, as `share::pieces` counts them.
    next: Cell<usize>,
}

impl<'a, M: Clone + 'a> Page<'a, M> {
    /// The next piece of text.
    fn piece(&self, spans: Vec<TextSpan<'a, String, Font>>, size: u32) -> Selectable<'a, M> {
        let n = self.next.get();
        self.next.set(n + 1);
        Selectable::new(spans, size, n, self.picked, self.on.pick)
    }

    fn paragraph(&self, spans: &'a [Span]) -> Selectable<'a, M> {
        let size = self.ink.size;
        self.piece(rich(spans, size, self.ink), size)
            .on_link(self.on.link)
            .on_link_menu(self.on.menu)
    }
}

/// An image for the read view.
#[derive(Clone, Debug)]
pub enum Picture {
    /// Being read.
    Loading,
    /// A bitmap.
    Raster(image::Handle),
    /// An SVG.
    Svg(svg::Handle),
    /// The file isn't there or can't be read.
    Missing,
}

/// Loaded images, by link path.
pub type Pictures = HashMap<String, Picture>;

/// Widest an inline image is drawn.
const MAX_IMAGE_WIDTH: f32 = 760.0;

// Function pointers are `Copy` whatever `M` is, which a derive can't see.
impl<M> Clone for Actions<M> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<M> Copy for Actions<M> {}

/// The blocks as a column.
pub fn blocks<'a, M: Clone + 'a>(
    blocks: &'a [Block],
    ink: Ink,
    on: Actions<M>,
    pictures: &'a Pictures,
    picked: Option<Picked>,
) -> Element<'a, M> {
    let page = Page {
        ink,
        on,
        pictures,
        picked,
        next: Cell::new(0),
    };
    column(blocks.iter().map(|b| block(b, &page)))
        .spacing(10)
        .width(Fill)
        .into()
}

/// Every image path in `blocks`, nested ones included.
#[must_use]
pub fn image_paths(blocks: &[Block]) -> Vec<String> {
    let mut out = Vec::new();
    for b in blocks {
        match b {
            Block::Image { path, .. } => out.push(path.clone()),
            Block::ListItem { children, .. } | Block::Quote(children) => {
                out.extend(image_paths(children));
            }
            _ => {}
        }
    }
    out
}

fn picture<'a, M: Clone + 'a>(
    path: &'a str,
    on: Actions<M>,
    pictures: &'a Pictures,
) -> Element<'a, M> {
    let shown: Option<Element<'a, M>> = match pictures.get(path) {
        Some(Picture::Raster(h)) => Some(
            image(h.clone())
                .content_fit(ContentFit::ScaleDown)
                .width(Length::Shrink)
                .into(),
        ),
        Some(Picture::Svg(h)) => Some(
            svg(h.clone())
                .content_fit(ContentFit::ScaleDown)
                .width(Length::Shrink)
                .into(),
        ),
        Some(Picture::Missing) => None,
        Some(Picture::Loading) | None => Some(text("Loading image…").size(12).into()),
    };
    let is_svg = std::path::Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"));
    let dim = |t: &Theme| text::Style {
        color: Some(style::dim(t)),
    };
    let caption = row![
        text(if shown.is_some() {
            path.to_string()
        } else {
            format!("Missing image: {path}")
        })
        .size(11)
        .style(dim)
        .width(Fill),
        button(text(if is_svg { "Edit diagram" } else { "Open" }).size(11))
            .on_press((on.image)(path.to_string()))
            .padding([1, 6])
            .style(button::text),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let mut col = column![].spacing(2).max_width(MAX_IMAGE_WIDTH);
    if let Some(s) = shown {
        col = col.push(container(s).padding(6).style(style::picture));
    }
    col.push(caption).into()
}

fn block<'a, M: Clone + 'a>(b: &'a Block, page: &Page<'a, M>) -> Element<'a, M> {
    let (ink, on) = (page.ink, page.on);
    match b {
        Block::Image { path, target } => {
            let menu = on.menu;
            crate::watch::Watch::new(
                picture(path, on, page.pictures),
                move |event, bounds, cursor| {
                    let right = matches!(
                        event,
                        iced::Event::Mouse(iced::mouse::Event::ButtonPressed(
                            iced::mouse::Button::Right
                        ))
                    );
                    (right && cursor.is_over(bounds)).then(|| menu(target.clone()))
                },
            )
            .into()
        }
        Block::Paragraph(spans) => page.paragraph(spans).into(),
        Block::ListItem {
            bullet,
            checkbox: mark,
            offset,
            children,
        } => {
            let offset = *offset;
            let marker: Element<'a, M> = match mark {
                Some(c) => checkbox(*c == 'X')
                    .size(14)
                    .on_toggle(move |_| (on.check)(offset))
                    .into(),
                None => text(if bullet.ends_with(['.', ')']) {
                    bullet.as_str()
                } else {
                    "•"
                })
                .size(ink.size)
                .font(ink.body)
                .into(),
            };
            row![
                container(marker).width(22),
                column(children.iter().map(|c| block(c, page)))
                    .spacing(4)
                    .width(Fill)
            ]
            .spacing(4)
            .into()
        }
        Block::Code {
            language,
            text: code,
        } => {
            let language = language.as_deref();
            let size = ink.size.saturating_sub(1);
            let text = page.piece(crate::code::spans(language, code, ink), size);
            crate::code::view(language, text, (on.copy)(code.clone()))
        }
        Block::Quote(inner) => container(column(inner.iter().map(|c| block(c, page))).spacing(8))
            .padding([8, 14])
            .width(Fill)
            .style(style::quote)
            .into(),
        Block::Table(rows) => column(rows.iter().map(|cells| {
            row(cells.iter().map(|c| {
                container(page.paragraph(c).cell(true))
                    .width(Fill)
                    .padding([2, 6])
                    .into()
            }))
            .into()
        }))
        .into(),
        Block::Rule => rule::horizontal(1).into(),
        Block::Drawer { name, text } => {
            let shown = blossom_core::share::drawer_text(name, text);
            let size = ink.size.saturating_sub(2);
            page.piece(vec![span(shown).font(ink.code)], size)
                .dim()
                .into()
        }
    }
}

/// Styled spans as rich text at body size.
pub fn paragraph<'a, M: Clone + 'a>(
    spans: &'a [Span],
    ink: Ink,
    on_link: fn(String) -> M,
) -> Element<'a, M> {
    sized(spans, ink.size, ink, on_link)
}

/// Styled spans as rich text at `size`.
pub fn sized<'a, M: Clone + 'a>(
    spans: &'a [Span],
    size: u32,
    ink: Ink,
    on_link: fn(String) -> M,
) -> Element<'a, M> {
    rich_text(rich(spans, size, ink))
        .size(size)
        .on_link_click(on_link)
        .into()
}

fn rich(spans: &[Span], size: u32, ink: Ink) -> Vec<TextSpan<'_, String, Font>> {
    spans
        .iter()
        .flat_map(|s| larger(styled(s, ink), &s.text, size, ink.cjk))
        .collect()
}

/// `span` (of `text`, at `size`) cut so that its Chinese parts are `percent`
/// as large as the rest (S30 R3).
pub fn larger<'a, L: Clone>(
    span: TextSpan<'a, L, Font>,
    text: &'a str,
    size: u32,
    percent: u32,
) -> Vec<TextSpan<'a, L, Font>> {
    if percent <= 100 || !text.chars().any(crate::cjk::is_cjk) {
        return vec![span];
    }
    #[allow(clippy::cast_precision_loss)] // tens of pixels
    let large = (size * percent) as f32 / 100.0;
    crate::cjk::runs(text)
        .into_iter()
        .map(|(at, cjk)| {
            let mut piece = span.clone();
            piece.text = text[at].into();
            if cjk { piece.size(large) } else { piece }
        })
        .collect()
}

fn styled(s: &Span, ink: Ink) -> TextSpan<'_, String, Font> {
    let Style {
        bold,
        italic,
        underline,
        strike,
        code,
        date,
    } = s.style;
    let mut font = if code { ink.code } else { ink.body };
    if bold {
        font.weight = font::Weight::Bold;
    }
    if italic {
        font.style = font::Style::Italic;
    }
    let mut out = span(s.text.as_str())
        .font(font)
        .underline(underline || s.link.is_some())
        .strikethrough(strike);
    if date {
        out = out.color(ink.date);
    }
    if let Some(link) = &s.link {
        out = out.link(link.clone()).color(ink.link);
    }
    out
}

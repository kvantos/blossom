//! Note text that can be selected (S27). iced's own text can't be, so this
//! draws a paragraph as `rich_text` does and tells the app where the
//! pointer presses and drags. The app keeps the selection: it runs across
//! paragraphs, each numbered in reading order (`blossom_core::share`).

use std::ops::Range;

use blossom_core::share::Place;
use iced::advanced::graphics::text::cosmic_text::{Affinity, Cursor};
use iced::advanced::text::{
    Alignment, Difference, LineHeight, Paragraph as _, Shaping, Span, Text as Shape, Wrapping,
};
use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, renderer};
use iced::{
    Element, Event, Fill, Font, Length, Pixels, Point, Rectangle, Renderer, Shrink, Size, Theme,
    Vector, alignment,
};

use crate::style;
use crate::watch::Watch;

type Paragraph = <Renderer as iced::advanced::text::Renderer>::Paragraph;

/// What the pointer does in the text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    /// Pressed here: a selection may begin.
    Start(Place),
    /// Dragged to here.
    To(Place),
    /// Dragged below this place, the end of a paragraph.
    Past(Place),
    /// Dragged above this place, the start of a paragraph.
    Before(Place),
    /// These two places: a word or a paragraph.
    Exactly(Place, Place),
}

/// The selection in a note.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picked {
    /// Where it began.
    pub anchor: Place,
    /// Where it ends now, before or after `anchor`.
    pub head: Place,
    /// The button is still down.
    pub held: bool,
}

impl Picked {
    /// The selection after `pick`.
    #[must_use]
    pub fn after(now: Option<Picked>, pick: Pick) -> Option<Picked> {
        let moved = |to: fn(Place, Place) -> Place, p| {
            now.map(|n| Picked {
                head: to(n.head, p),
                ..n
            })
        };
        match pick {
            Pick::Start(p) => Some(Picked {
                anchor: p,
                head: p,
                held: true,
            }),
            Pick::To(p) => moved(|_, p| p, p),
            Pick::Past(p) => moved(Place::max, p),
            Pick::Before(p) => moved(Place::min, p),
            Pick::Exactly(a, b) => Some(Picked {
                anchor: a,
                head: b,
                held: false,
            }),
        }
    }

    /// Nothing between its ends.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// The bytes selected of piece `n`, `len` long.
    fn within(&self, n: usize, len: usize) -> Option<Range<usize>> {
        let (from, to) = (self.anchor.min(self.head), self.anchor.max(self.head));
        if n < from.piece || n > to.piece {
            return None;
        }
        let start = if n == from.piece { from.at } else { 0 };
        let end = if n == to.piece { to.at } else { len };
        (start < end).then_some(start..end)
    }
}

/// The word around byte `at` of `text`; a sign or a gap counts alone.
fn word(text: &str, at: usize) -> Range<usize> {
    let kind = |c: char| {
        if crate::cjk::is_cjk(c) {
            1
        } else if c.is_alphanumeric() || matches!(c, '_' | '\'' | '’') {
            2
        } else if c.is_whitespace() {
            3
        } else {
            4
        }
    };
    let (before, after) = text.split_at_checked(at).unwrap_or((text, ""));
    let Some(k) = after
        .chars()
        .next()
        .or(before.chars().next_back())
        .map(kind)
    else {
        return at..at;
    };
    let same = |c: &char| kind(*c) == k;
    let back: usize = before
        .chars()
        .rev()
        .take_while(same)
        .map(char::len_utf8)
        .sum();
    let on: usize = after.chars().take_while(same).map(char::len_utf8).sum();
    before.len() - back..before.len() + on
}

/// One piece of selectable text.
pub struct Selectable<'a, M> {
    spans: Vec<Span<'a, String, Font>>,
    size: Pixels,
    piece: usize,
    picked: Option<Picked>,
    on_pick: fn(Pick) -> M,
    on_link: Option<fn(String) -> M>,
    on_link_menu: Option<fn(String) -> M>,
    /// Greyer than the note's text.
    dim: bool,
    /// Beside other text, so only a pointer right over it counts.
    cell: bool,
}

impl<'a, M> Selectable<'a, M> {
    /// The text `spans`, piece number `piece` of the note.
    pub fn new(
        spans: Vec<Span<'a, String, Font>>,
        size: u32,
        piece: usize,
        picked: Option<Picked>,
        on_pick: fn(Pick) -> M,
    ) -> Self {
        Selectable {
            spans,
            size: size.into(),
            piece,
            picked,
            on_pick,
            on_link: None,
            on_link_menu: None,
            dim: false,
            cell: false,
        }
    }

    /// What a click on a link sends.
    #[must_use]
    pub fn on_link(mut self, on_link: fn(String) -> M) -> Self {
        self.on_link = Some(on_link);
        self
    }

    /// What a right click on a link sends, before the note's menu opens.
    #[must_use]
    pub fn on_link_menu(mut self, on_menu: fn(String) -> M) -> Self {
        self.on_link_menu = Some(on_menu);
        self
    }

    /// Greyer than the note's text.
    #[must_use]
    pub fn dim(mut self) -> Self {
        self.dim = true;
        self
    }

    /// A table's cell.
    #[must_use]
    pub fn cell(mut self, cell: bool) -> Self {
        self.cell = cell;
        self
    }

    fn text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_ref()).collect()
    }

    fn len(&self) -> usize {
        self.spans.iter().map(|s| s.text.len()).sum()
    }

    fn place(&self, at: usize) -> Place {
        Place {
            piece: self.piece,
            at,
        }
    }

    /// The link under `at`, by span.
    fn link_at(&self, paragraph: &Paragraph, at: Point) -> Option<usize> {
        self.on_link?;
        let n = paragraph.hit_span(at)?;
        self.spans.get(n)?.link.is_some().then_some(n)
    }

    /// What dragging to `at` (from the text's corner) means for this piece.
    fn dragged(&self, state: &State, at: Point, size: Size) -> Option<Pick> {
        let picked = self.picked.filter(|p| p.held)?;
        let head = picked.head;
        if at.y < 0.0 {
            let start = self.place(0);
            return (start < head).then_some(Pick::Before(start));
        }
        if at.y >= size.height {
            let end = self.place(self.len());
            return (end > head).then_some(Pick::Past(end));
        }
        if self.cell && !(0.0..size.width).contains(&at.x) {
            return None;
        }
        let to = self.place(offset(&state.paragraph, at)?);
        (to != head).then_some(Pick::To(to))
    }
}

/// The byte offset under `at`: iced only tells the one within the line.
fn offset(paragraph: &Paragraph, at: Point) -> Option<usize> {
    let buffer = paragraph.buffer();
    let c = buffer.hit(at.x.max(0.0), at.y)?;
    Some(line_start(paragraph, c.line) + c.index)
}

/// Where line `n` starts in the text.
fn line_start(paragraph: &Paragraph, n: usize) -> usize {
    let lines = &paragraph.buffer().lines;
    lines
        .iter()
        .take(n)
        .map(|l| l.text().len() + l.ending().as_str().len())
        .sum()
}

/// The boxes behind the bytes `range`.
fn boxes(paragraph: &Paragraph, range: &Range<usize>) -> Vec<Rectangle> {
    let mut start = 0;
    let mut line = 0;
    let mut out = Vec::new();
    for run in paragraph.buffer().layout_runs() {
        if run.line_i != line {
            line = run.line_i;
            start = line_start(paragraph, line);
        }
        let len = run.text.len();
        if range.end <= start || range.start > start + len {
            continue;
        }
        let from = range.start.saturating_sub(start);
        let to = (range.end - start).min(len);
        let bounds = run.highlight(
            Cursor::new_with_affinity(line, from, Affinity::After),
            Cursor::new_with_affinity(line, to, Affinity::Before),
        );
        if let Some((x, width)) = bounds.filter(|(_, w)| *w > 0.0) {
            out.push(Rectangle::new(
                Point::new(x, run.line_top),
                Size::new(width, run.line_height),
            ));
        }
    }
    out
}

#[derive(Default)]
struct State {
    spans: Vec<Span<'static, String, Font>>,
    paragraph: Paragraph,
    /// The link the button went down on.
    pressed: Option<usize>,
    click: Option<mouse::Click>,
}

impl<M> Widget<M, Theme, Renderer> for Selectable<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Shrink)
    }

    fn layout(&mut self, tree: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        let state = tree.state.downcast_mut::<State>();
        layout::sized(limits, Fill, Shrink, |limits| {
            let bounds = limits.max();
            let same = state.spans == self.spans;
            let change = state.paragraph.compare(shape((), bounds, self.size));
            if !same || matches!(change, Difference::Shape) {
                state.paragraph =
                    Paragraph::with_spans(shape(self.spans.as_slice(), bounds, self.size));
            } else if matches!(change, Difference::Bounds) {
                state.paragraph.resize(bounds);
            }
            if !same {
                state.spans = self.spans.iter().cloned().map(Span::to_static).collect();
            }
            state.paragraph.min_bounds()
        })
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        defaults: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let bounds = layout.bounds();
        if !bounds.intersects(viewport) {
            return;
        }
        let paragraph = &tree.state.downcast_ref::<State>().paragraph;
        let origin = Vector::new(bounds.x, bounds.y);
        let color = self.dim.then(|| style::dim(theme));
        let mut fill = |bounds: Rectangle, color| {
            let quad = renderer::Quad {
                bounds: bounds + origin,
                ..renderer::Quad::default()
            };
            renderer.fill_quad(quad, color);
        };
        if let Some(range) = self.picked.and_then(|p| p.within(self.piece, self.len())) {
            let behind = theme.extended_palette().primary.weak.color;
            for b in boxes(paragraph, &range) {
                // Whole pixels, or lines show seams between them.
                let top = (bounds.y + b.y).round();
                let bottom = (bounds.y + b.y + b.height).round();
                let b = Rectangle {
                    y: top - bounds.y,
                    height: bottom - top,
                    ..b
                };
                fill(b, behind);
            }
        }
        for (n, span) in self.spans.iter().enumerate() {
            if !span.underline && !span.strikethrough {
                continue;
            }
            let size = span.size.unwrap_or(self.size).0;
            let height = LineHeight::default().to_absolute(size.into()).0;
            let base = size + (height - size) / 2.0;
            let ink = span.color.or(color).unwrap_or(defaults.text_color);
            for b in paragraph.span_bounds(n) {
                let line = |up: f32| Rectangle {
                    y: b.y + base - up,
                    height: 1.0,
                    ..b
                };
                if span.underline {
                    fill(line(size * 0.08), ink);
                }
                if span.strikethrough {
                    fill(line(size / 2.0), ink);
                }
            }
        }
        iced::advanced::widget::text::draw(
            renderer,
            defaults,
            bounds,
            paragraph,
            iced::advanced::widget::text::Style { color },
            viewport,
        );
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        _: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(at) = cursor.position_in(bounds) else {
                    return;
                };
                let click = mouse::Click::new(at, mouse::Button::Left, state.click);
                state.click = Some(click);
                state.pressed = self.link_at(&state.paragraph, at);
                let Some(here) = offset(&state.paragraph, at) else {
                    return;
                };
                shell.publish((self.on_pick)(match click.kind() {
                    mouse::click::Kind::Single => Pick::Start(self.place(here)),
                    mouse::click::Kind::Double => {
                        let w = word(&self.text(), here);
                        Pick::Exactly(self.place(w.start), self.place(w.end))
                    }
                    mouse::click::Kind::Triple => {
                        Pick::Exactly(self.place(0), self.place(self.len()))
                    }
                }));
                if state.pressed.is_some() {
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                let link = cursor
                    .position_in(bounds)
                    .and_then(|at| self.link_at(&state.paragraph, at))
                    .and_then(|n| self.spans.get(n)?.link.clone());
                if let (Some(link), Some(on_menu)) = (link, self.on_link_menu) {
                    shell.publish(on_menu(link));
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some(at) = cursor.position_from(bounds.position())
                    && let Some(pick) = self.dragged(state, at, bounds.size())
                {
                    shell.publish((self.on_pick)(pick));
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let Some(pressed) = state.pressed.take() else {
                    return;
                };
                // A drag that began on a link selects; only a click opens.
                let still = cursor
                    .position_in(bounds)
                    .and_then(|at| self.link_at(&state.paragraph, at))
                    == Some(pressed);
                if still
                    && self.picked.is_none_or(|p| p.is_empty())
                    && let Some(on_link) = self.on_link
                    && let Some(link) = self.spans.get(pressed).and_then(|s| s.link.clone())
                {
                    shell.publish(on_link(link));
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        let paragraph = &tree.state.downcast_ref::<State>().paragraph;
        match cursor.position_in(layout.bounds()) {
            Some(at) if self.link_at(paragraph, at).is_some() => mouse::Interaction::Pointer,
            Some(_) => mouse::Interaction::Text,
            None => mouse::Interaction::None,
        }
    }
}

impl<'a, M: 'a> From<Selectable<'a, M>> for Element<'a, M> {
    fn from(s: Selectable<'a, M>) -> Self {
        Element::new(s)
    }
}

fn shape<C>(content: C, bounds: Size, size: Pixels) -> Shape<C, Font> {
    Shape {
        content,
        bounds,
        size,
        line_height: LineHeight::default(),
        font: Font::DEFAULT,
        align_x: Alignment::Default,
        align_y: alignment::Vertical::Top,
        shaping: Shaping::Advanced,
        wrapping: Wrapping::default(),
    }
}

/// Tells where in the window a right click on `content` was; put around
/// what scrolls, as positions inside move with the scrolling.
pub fn right_click<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    on_press: fn(Point) -> M,
) -> Element<'a, M> {
    Watch::new(content, move |event, bounds, cursor| match event {
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
            cursor.position_over(bounds).map(on_press)
        }
        _ => None,
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(piece: usize, at: usize) -> Place {
        Place { piece, at }
    }

    #[test]
    fn words_and_gaps() {
        // S27 R1.
        let t = "ls -la foo_bar, 学习 now";
        let w = |s: &str| &t[word(t, t.find(s).unwrap())];
        assert_eq!(
            (w("ls"), w("oo_"), w("习"), w("ow")),
            ("ls", "foo_bar", "学习", "now")
        );
        assert_eq!(&t[word(t, t.len())], "now");
        assert_eq!(word("", 0), 0..0);
    }

    #[test]
    fn a_drag_runs_over_paragraphs_in_any_order() {
        let p = Picked::after(None, Pick::Start(at(2, 5)));
        // Pieces above and below the pointer speak too, in any order.
        for order in [[0, 1, 2], [2, 1, 0]] {
            let said = [
                Pick::Past(at(3, 9)),
                Pick::To(at(4, 1)),
                Pick::Before(at(5, 0)),
            ];
            let end = order.iter().fold(p, |p, i| Picked::after(p, said[*i]));
            assert_eq!(end.unwrap().head, at(4, 1), "{order:?}");
        }
        let p = Picked::after(p, Pick::Past(at(4, 7))).unwrap();
        assert_eq!(p.within(2, 9), Some(5..9));
        assert_eq!(p.within(3, 4), Some(0..4));
        assert_eq!(p.within(4, 9), Some(0..7));
        assert_eq!((p.within(1, 9), p.within(5, 9)), (None, None));
        // Without a press nothing is selected.
        assert_eq!(Picked::after(None, Pick::To(at(0, 1))), None);
    }

    fn play(events: &[(Point, Event)]) -> Vec<Said> {
        let apply = |picked: &mut Option<Picked>, said: &Said| {
            if let Said::Pick(p) = said {
                *picked = Picked::after(*picked, *p);
            }
        };
        let view = |picked: &Option<Picked>| two_paragraphs(*picked);
        crate::snap::play(&mut None, view, apply, events, Size::new(400.0, 300.0))
    }

    #[derive(Clone, Debug, PartialEq)]
    enum Said {
        Pick(Pick),
        Link(String),
        Menu(Point),
    }

    fn two_paragraphs(picked: Option<Picked>) -> Element<'static, Said> {
        let link = Span::new("a link").link("https://x.org".to_string());
        let one = Selectable::new(vec![link, Span::new(" here")], 16, 0, picked, Said::Pick);
        let two = Selectable::new(vec![Span::new("second")], 16, 1, picked, Said::Pick);
        right_click(
            iced::widget::column![one.on_link(Said::Link), two].spacing(10),
            Said::Menu,
        )
    }

    #[test]
    fn links_open_on_a_click_and_select_on_a_drag() {
        // S27 R1, R3, R5.
        let left = mouse::Button::Left;
        let down = Event::Mouse(mouse::Event::ButtonPressed(left));
        let up = Event::Mouse(mouse::Event::ButtonReleased(left));
        let on = Point::new(10.0, 8.0);
        let moved = |position| {
            (
                position,
                Event::Mouse(mouse::Event::CursorMoved { position }),
            )
        };
        let said = play(&[(on, down.clone()), (on, up.clone())]);
        assert_eq!(said.last(), Some(&Said::Link("https://x.org".into())));
        // Pressed at the link's start, dragged into the second paragraph.
        let start = Point::new(0.0, 8.0);
        let below = Point::new(390.0, 40.0);
        let said = play(&[(start, down.clone()), moved(below), (below, up)]);
        assert_eq!(said[0], Said::Pick(Pick::Start(at(0, 0))));
        assert_eq!(said.last(), Some(&Said::Pick(Pick::To(at(1, 6)))));
        // Twice: the word.
        let on = Point::new(3.0, 8.0);
        let said = play(&[(on, down.clone()), (on, down)]);
        assert_eq!(said[1], Said::Pick(Pick::Exactly(at(0, 0), at(0, 1))));
        let right = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right));
        assert_eq!(play(&[(below, right)]), [Said::Menu(below)]);
    }

    #[test]
    fn places_count_lines_and_wide_characters() {
        // The offset under the pointer is in the whole text, not its line.
        let spans = [Span::<(), Font>::new("one\n"), Span::new("学习 two")];
        let p = Paragraph::with_spans(shape(&spans[..], Size::new(400.0, 200.0), 16.into()));
        assert_eq!(offset(&p, Point::new(-3.0, 5.0)), Some(0));
        assert_eq!(offset(&p, Point::new(399.0, 5.0)), Some(3));
        assert_eq!(offset(&p, Point::new(0.0, 30.0)), Some(4));
        assert_eq!(offset(&p, Point::new(399.0, 30.0)), Some(14));
        // One box a line, and none for the part left out.
        let b = boxes(&p, &(1..10));
        assert_eq!(b.len(), 2);
        assert!(b[0].x > 0.0 && b[1].x < 0.1 && b[1].y > b[0].y, "{b:?}");
        // Two characters wide; narrower boxes stand in without a Chinese font.
        assert!(b[1].width > 15.0 && b[1].width < 40.0, "{b:?}");
        assert_eq!(boxes(&p, &(4..4)).len(), 0);
    }
}

//! The week's layout (S29): what is above the ongoing items, their bars,
//! the "Due & planned" row, and the hour grid in what is left. The border
//! above the grid can be dragged to give the bars more or less room.

use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{Element, Event, Fill, Length, Point, Rectangle, Renderer, Size, Theme, Vector};

use super::{AgendaMsg, week};
use crate::app::Message;

/// A row of bars and the gap below it.
pub const ROW: f32 = 27.0;

/// One row.
const ONE: f32 = 24.0;

/// The gap between the parts.
const GAP: f32 = 4.0;

/// How high the border is for the pointer; the line drawn is thinner.
const BORDER: f32 = 9.0;

/// How `free` pixels are shared between `rows` rows of bars and the hours:
/// the bars' height and an hour's. The bars get all they need while the
/// hours keep [`week::MIN_HOUR`] (R1, R2); in a window too low for that,
/// four rows or a quarter of it. `chosen` is the height the border was
/// dragged to (R3, R4).
#[must_use]
pub fn split(free: f32, rows: usize, chosen: Option<f32>) -> (f32, f32) {
    if rows == 0 {
        return (0.0, week::hour_for(free));
    }
    #[allow(clippy::cast_precision_loss)] // tens of rows
    let need = rows as f32 * ROW - (ROW - ONE);
    let limit = (free - week::least())
        .max((4.0 * ROW).min(free * 0.25))
        .max(ONE);
    let bars = chosen.map_or(need, |c| c.max(ONE)).min(need).min(limit);
    (bars, week::hour_for(free - bars))
}

/// The week page; see the module.
pub struct Split<'a> {
    /// Above the bars, the bars, below them, the grid.
    parts: [Element<'a, Message>; 4],
    rows: usize,
    chosen: Option<f32>,
}

impl<'a> Split<'a> {
    /// `rows` is how many rows `bars` has; the last part fills the rest.
    pub fn new(
        above: Element<'a, Message>,
        (bars, rows): (Element<'a, Message>, usize),
        below: Element<'a, Message>,
        grid: Element<'a, Message>,
        chosen: Option<f32>,
    ) -> Self {
        Split {
            parts: [above, bars, below, grid],
            rows,
            chosen,
        }
    }

    /// The border's place: just above the grid. None without bars.
    fn border(&self, layout: Layout<'_>) -> Option<Rectangle> {
        let grid = layout.children().nth(3)?.bounds();
        (self.rows > 0).then(|| Rectangle {
            y: grid.y - BORDER,
            height: BORDER,
            ..layout.bounds()
        })
    }
}

#[derive(Default)]
struct State {
    /// While dragging: the pointer's height and the bars' at the press.
    drag: Option<(f32, f32)>,
    click: Option<mouse::Click>,
}

impl Widget<Message, Theme, Renderer> for Split<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        let size = limits.max();
        let up_to = |h: f32| layout::Limits::new(Size::ZERO, Size::new(size.width, h.max(0.0)));
        let [above, bars, below, grid] = &mut self.parts;
        let [t0, t1, t2, t3] = &mut tree.children[..] else {
            return layout::Node::new(size);
        };
        let lay = |e: &mut Element<'_, Message>, t: &mut Tree, l: &layout::Limits| {
            e.as_widget_mut().layout(t, r, l)
        };
        let above = lay(above, t0, &up_to(size.height));
        let below = lay(below, t2, &up_to(size.height));
        let edge = if self.rows > 0 { BORDER } else { 0.0 };
        let gaps = if self.rows > 0 { 2.0 * GAP } else { GAP };
        let free = size.height - above.size().height - below.size().height - edge - gaps;
        let (height, _) = split(free, self.rows, self.chosen);
        let bars = lay(bars, t1, &up_to(height));
        let mut y = above.size().height + GAP;
        let bars_at = y;
        if self.rows > 0 {
            y += height + GAP;
        }
        let below_at = y;
        y += below.size().height + edge;
        let grid = lay(grid, t3, &up_to(size.height - y));
        layout::Node::with_children(
            size,
            vec![
                above,
                bars.move_to(Point::new(0.0, bars_at)),
                below.move_to(Point::new(0.0, below_at)),
                grid.move_to(Point::new(0.0, y)),
            ],
        )
    }

    fn operate(&mut self, tree: &mut Tree, l: Layout<'_>, r: &Renderer, op: &mut dyn Operation) {
        for ((part, tree), l) in self
            .parts
            .iter_mut()
            .zip(&mut tree.children)
            .zip(l.children())
        {
            part.as_widget_mut().operate(tree, l, r, op);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let border = self.border(layout);
        let bars = layout.children().nth(1).map_or(0.0, |l| l.bounds().height);
        let send = |m| Message::Agenda(m);
        let state = tree.state.downcast_mut::<State>();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(at) = border.and_then(|b| cursor.position_over(b)) {
                    let click = mouse::Click::new(at, mouse::Button::Left, state.click);
                    state.click = Some(click);
                    if click.kind() == mouse::click::Kind::Double {
                        shell.publish(send(AgendaMsg::Bars(None)));
                        shell.publish(send(AgendaMsg::BarsDone));
                    } else {
                        state.drag = Some((at.y, bars));
                    }
                    shell.capture_event();
                    return;
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let (Some((from, height)), Some(at)) = (state.drag, cursor.position()) {
                    let to = (height + at.y - from).max(ONE);
                    if (to - bars).abs() >= 1.0 {
                        shell.publish(send(AgendaMsg::Bars(Some(to))));
                    }
                    shell.capture_event();
                    return;
                }
                shell.request_redraw(); // the border lights up under the pointer
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.drag.take().is_some() =>
            {
                shell.publish(send(AgendaMsg::BarsDone));
                shell.capture_event();
                return;
            }
            _ => {}
        }
        for ((part, tree), l) in self
            .parts
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            part.as_widget_mut()
                .update(tree, event, l, cursor, renderer, clipboard, shell, viewport);
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let dragging = tree.state.downcast_ref::<State>().drag.is_some();
        if dragging || self.border(layout).is_some_and(|b| cursor.is_over(b)) {
            return mouse::Interaction::ResizingVertically;
        }
        self.parts
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((part, tree), l)| {
                part.as_widget()
                    .mouse_interaction(tree, l, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        for ((part, tree), l) in self.parts.iter().zip(&tree.children).zip(layout.children()) {
            part.as_widget()
                .draw(tree, renderer, theme, style, l, cursor, viewport);
        }
        if let Some(b) = self.border(layout) {
            use iced::advanced::Renderer as _;
            let dragging = tree.state.downcast_ref::<State>().drag.is_some();
            let palette = theme.extended_palette();
            // A short grip in the middle shows that the border moves.
            let (color, width) = if dragging || cursor.is_over(b) {
                (palette.primary.base.color, b.width)
            } else {
                (palette.background.strong.color, 48.0)
            };
            let thick = 3.0;
            let quad = renderer::Quad {
                bounds: Rectangle {
                    x: b.x + (b.width - width) / 2.0,
                    y: b.y + (b.height - thick) / 2.0,
                    width,
                    height: thick,
                },
                border: iced::border::rounded(thick / 2.0),
                ..renderer::Quad::default()
            };
            renderer.fill_quad(quad, color);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        overlay::from_children(
            &mut self.parts,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a> From<Split<'a>> for Element<'a, Message> {
    fn from(s: Split<'a>) -> Self {
        Element::new(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEAST: f32 = 24.0 * week::MIN_HOUR + 10.0;

    #[test]
    fn the_bars_get_what_they_need_while_the_day_fits() {
        // S29 R1, R2.
        let close = |a: f32, b: f32| assert!((a - b).abs() < 0.01, "{a} {b}");
        // A tall window: every row, and hours as large as they get.
        let (bars, hour) = split(1400.0, 10, None);
        close(bars, 267.0);
        close(hour, week::HOUR);
        // Less room: the hours shrink, the bars don't.
        let (bars, hour) = split(LEAST + 270.0, 10, None);
        close(bars, 267.0);
        assert!((week::MIN_HOUR..19.0).contains(&hour), "{hour}");
        // The hours can't shrink more: the bars scroll.
        let (bars, hour) = split(LEAST + 150.0, 10, None);
        close(bars, 150.0);
        close(hour, week::MIN_HOUR);
        // Too low a window even for the day: four rows or a quarter.
        close(split(400.0, 10, None).0, 100.0);
        close(split(400.0, 2, None).0, 51.0);
        assert_eq!(split(400.0, 2, None).1, week::MIN_HOUR);
        // Nothing going on: all for the hours.
        assert_eq!(split(500.0, 0, Some(90.0)).0, 0.0);
    }

    #[test]
    fn a_dragged_border_stays_in_bounds() {
        // S29 R3, R4.
        assert_eq!(split(1400.0, 10, Some(100.0)).0, 100.0);
        assert_eq!(split(1400.0, 10, Some(3.0)).0, 24.0, "one row");
        assert_eq!(split(1400.0, 10, Some(900.0)).0, 267.0, "no more than rows");
        let (bars, hour) = split(LEAST + 150.0, 10, Some(900.0));
        assert_eq!((bars, hour), (150.0, week::MIN_HOUR));
    }

    #[test]
    fn the_border_drags_and_springs_back() {
        // S29 R3: with the real layout, 600 px high.
        use iced::widget::space;
        let block = |h: f32| -> Element<'static, Message> { space().height(h).into() };
        let view = move |chosen: &Option<f32>| -> Element<'static, Message> {
            let bars = (block(267.0), 10);
            let grid = space().height(Fill).into();
            Split::new(block(40.0), bars, block(30.0), grid, *chosen).into()
        };
        let apply = |chosen: &mut Option<f32>, m: &Message| {
            if let Message::Agenda(AgendaMsg::Bars(h)) = m {
                *chosen = *h;
            }
        };
        let left = mouse::Button::Left;
        let down = Event::Mouse(mouse::Event::ButtonPressed(left));
        let up = Event::Mouse(mouse::Event::ButtonReleased(left));
        // free = 600 - 40 - 30 - 9 - 8 = 513, so the bars get 108 and the
        // border is at 40 + 4 + 108 + 4 + 30.
        let at = |y: f32| Point::new(300.0, y);
        let moved = |y| {
            (
                at(y),
                Event::Mouse(mouse::Event::CursorMoved { position: at(y) }),
            )
        };
        let mut chosen = None;
        let events = [(at(190.0), down.clone()), moved(160.0), (at(160.0), up)];
        let said = crate::snap::play(&mut chosen, view, apply, &events, Size::new(600.0, 600.0));
        assert_eq!(chosen, Some(78.0));
        assert!(matches!(
            said.last(),
            Some(Message::Agenda(AgendaMsg::BarsDone))
        ));
        // Two quick clicks: automatic again. The border is 30 higher now.
        let events = [(at(160.0), down.clone()), (at(160.0), down)];
        crate::snap::play(&mut chosen, view, apply, &events, Size::new(600.0, 600.0));
        assert_eq!(chosen, None);
    }
}

//! A wrapper that sees the pointer over what it holds, with places iced's
//! `mouse_area` doesn't give: where in the window (S27 R3), and which part
//! of a row (S28 R3). It can also draw a line at the content's edge
//! without changing the widgets, which would reset their state.

use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector};

/// What an event means: the event, the content's bounds and the pointer.
type See<'a, M> = Box<dyn Fn(&Event, Rectangle, mouse::Cursor) -> Option<M> + 'a>;

/// Which edge the line is at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// Above the content.
    Top,
    /// Below it.
    Bottom,
}

/// How thick the line is.
const LINE: f32 = 2.0;

/// `content`, watched; see the module.
pub struct Watch<'a, M> {
    content: Element<'a, M>,
    see: See<'a, M>,
    edge: Option<Edge>,
    /// How far from the left the line starts.
    inset: f32,
}

impl<'a, M> Watch<'a, M> {
    /// Sends what `see` makes of each event.
    pub fn new(
        content: impl Into<Element<'a, M>>,
        see: impl Fn(&Event, Rectangle, mouse::Cursor) -> Option<M> + 'a,
    ) -> Self {
        Watch {
            content: content.into(),
            see: Box::new(see),
            edge: None,
            inset: 0.0,
        }
    }

    /// Draws a line at this edge, starting `inset` from the left.
    #[must_use]
    pub fn edge(mut self, edge: Option<Edge>, inset: f32) -> Self {
        self.edge = edge;
        self.inset = inset;
        self
    }
}

impl<M> Widget<M, Theme, Renderer> for Watch<'_, M> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], r, limits)
    }

    fn operate(&mut self, tree: &mut Tree, l: Layout<'_>, r: &Renderer, op: &mut dyn Operation) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], l, r, op);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if let Some(message) = (self.see)(event, layout.bounds(), cursor) {
            shell.publish(message);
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
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
        if let Some(edge) = self.edge {
            use iced::advanced::Renderer as _;
            let b = layout.bounds();
            let bounds = Rectangle {
                y: match edge {
                    Edge::Top => b.y,
                    Edge::Bottom => b.y + b.height - LINE,
                },
                x: b.x + self.inset,
                width: (b.width - self.inset).max(0.0),
                height: LINE,
            };
            let quad = renderer::Quad {
                bounds,
                ..renderer::Quad::default()
            };
            renderer.fill_quad(quad, theme.palette().primary);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, M: 'a> From<Watch<'a, M>> for Element<'a, M> {
    fn from(w: Watch<'a, M>) -> Self {
        Element::new(w)
    }
}

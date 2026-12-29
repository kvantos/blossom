//! Dragging a heading from the outline onto a file in the sidebar moves it
//! there (spec S13 R6–R9); onto another heading, inside that one (R10) or
//! before or after it (S28 R3). iced has no drag and drop between widgets, so
//! the app tracks it: rows report the pointer entering and leaving them,
//! a window-wide listener reports presses, releases and (only while a drag
//! may start) moves. A press on a heading arms a drag; it starts once the
//! pointer has moved [`THRESHOLD`] away, so a click still just selects.

use std::ops::Range;

use iced::Point;

use blossom_vault::ops::HeadingRef;

/// How far the pointer moves, in logical pixels, before a press is a drag.
pub const THRESHOLD: f32 = 6.0;

/// A pointer event from the window-wide listener.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pointer {
    /// The left button went down.
    Pressed,
    /// The left button went up.
    Released,
    /// The right button went down (a menu, S19).
    RightPressed,
    /// The pointer moved (sent only while a drag is armed).
    Moved(Point),
}

/// Which part of a heading's row the pointer is over, so where a dragged
/// heading would go (S28 R3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Part {
    /// The top quarter: before it.
    Before,
    /// The middle: inside it.
    #[default]
    Inside,
    /// The bottom quarter: after it and everything in it.
    After,
}

impl Part {
    /// The part at `y` of a row `height` high.
    #[must_use]
    pub fn at(y: f32, height: f32) -> Part {
        if y < height * 0.25 {
            Part::Before
        } else if y > height * 0.75 {
            Part::After
        } else {
            Part::Inside
        }
    }

    /// The word for it: "→ after Plants".
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Part::Before => "before",
            Part::Inside => "under",
            Part::After => "after",
        }
    }
}

/// A heading being dragged.
#[derive(Clone, Debug, PartialEq)]
pub struct Drag {
    /// The heading.
    pub heading: HeadingRef,
    /// Where the pointer was first seen after the press.
    start: Option<Point>,
    /// Where it is now.
    pub at: Option<Point>,
    /// Moved far enough to count as a drag.
    pub active: bool,
}

impl Drag {
    /// A press on `heading`: armed, not dragging yet.
    #[must_use]
    pub fn armed(heading: HeadingRef) -> Drag {
        Drag {
            heading,
            start: None,
            at: None,
            active: false,
        }
    }

    /// The pointer moved to `p`.
    pub fn moved(&mut self, p: Point) {
        let start = *self.start.get_or_insert(p);
        self.at = Some(p);
        if start.distance(p) >= THRESHOLD {
            self.active = true;
        }
    }

    /// The file a release over `hovered` moves the heading to: none unless
    /// dragging, over a file, and that file isn't the heading's own (R8).
    #[must_use]
    pub fn target<'a>(&self, hovered: Option<&'a str>) -> Option<&'a str> {
        hovered.filter(|f| self.active && *f != self.heading.path)
    }

    /// The heading of the same file a release over heading `hovered` moves
    /// this one to: none unless dragging, and never the heading itself
    /// or one in its `own_subtree` (its descendants, R10).
    #[must_use]
    pub fn onto(&self, hovered: Option<usize>, own_subtree: &Range<usize>) -> Option<usize> {
        hovered.filter(|&i| self.active && i != self.heading.index && !own_subtree.contains(&i))
    }
}

/// Keeps `hovered` in step with a row's enter (`inside`) or leave message.
/// A leave only clears its own row: the next row's enter may come first.
pub fn hover<T: PartialEq>(hovered: &mut Option<T>, row: T, inside: bool) {
    if inside {
        *hovered = Some(row);
    } else if hovered.as_ref() == Some(&row) {
        *hovered = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heading() -> HeadingRef {
        HeadingRef {
            path: "a.org".into(),
            index: 0,
            title: "one".into(),
        }
    }

    #[test]
    fn starts_after_the_threshold_and_skips_its_own_file() {
        let mut d = Drag::armed(heading());
        assert_eq!(d.target(Some("b.org")), None, "a click isn't a drag");
        d.moved(Point::new(10.0, 10.0));
        d.moved(Point::new(13.0, 12.0));
        assert!(!d.active);
        d.moved(Point::new(17.0, 10.0));
        assert!(d.active);
        assert_eq!(d.target(Some("b.org")), Some("b.org"));
        assert_eq!(d.target(Some("a.org")), None);
        assert_eq!(d.target(None), None);
    }

    #[test]
    fn rows_have_three_parts() {
        // S28 R3.
        let parts = [2.0, 10.0, 20.0, 30.0, 38.0].map(|y| Part::at(y, 40.0));
        assert_eq!(
            parts,
            [
                Part::Before,
                Part::Inside,
                Part::Inside,
                Part::Inside,
                Part::After
            ]
        );
    }

    #[test]
    fn drops_onto_another_heading_only() {
        let mut d = Drag::armed(heading());
        assert_eq!(d.onto(Some(3), &(1..3)), None, "a click isn't a drag");
        d.moved(Point::new(0.0, 0.0));
        d.moved(Point::new(0.0, 8.0));
        assert_eq!(d.onto(Some(3), &(1..3)), Some(3));
        assert_eq!(d.onto(Some(0), &(1..3)), None, "itself");
        assert_eq!(d.onto(Some(2), &(1..3)), None, "under itself");
        assert_eq!(d.onto(None, &(1..3)), None);
    }

    #[test]
    fn a_leave_clears_only_its_own_row() {
        let mut h = None;
        hover(&mut h, 1, true);
        hover(&mut h, 2, true);
        hover(&mut h, 1, false);
        assert_eq!(h, Some(2));
        hover(&mut h, 2, false);
        assert_eq!(h, None);
    }
}

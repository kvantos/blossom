//! Right-click menus on outline headings and sidebar files (spec S19).
//! iced has no context menu, so the app keeps one open menu, drawn in the
//! window's top layer at the pointer, and closes it on Esc, a choice, or a
//! press anywhere outside it.

use iced::widget::{Column, button, container, mouse_area, text};
use iced::{Element, Point};

use crate::app::{Message, with_hint};
use crate::style;

/// What was right-clicked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A heading of the open file, by index.
    Heading(usize),
    /// A file, by vault-relative path.
    File(String),
    /// The note's text (S27 R3).
    Text,
    /// A picture or a link to an attached file, by its path as written
    /// (S31 R5).
    Attachment(String),
    /// The formats a heading can be exported to (S32 R1).
    Export(usize),
}

/// What a heading's menu does (R1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadingAction {
    /// Open the section editor on it.
    Edit,
    /// Add a heading inside it (S28 R1).
    AddInside,
    /// The "Move to…" picker.
    Move,
    /// Mark done, or not done when it is.
    ToggleDone,
    /// Save it as Markdown or PDF (S32 R1).
    Export,
    /// Archive it.
    Archive,
    /// Delete it with everything under it (Undo brings it back).
    Delete,
}

/// What a file's menu does (R2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileAction {
    /// Type a new name in place.
    Rename,
    /// Type a new folder and name in place.
    MoveToFolder,
    /// Open its folder in the file manager.
    Show,
    /// Move it to the system trash.
    Trash,
}

/// The open menu.
#[derive(Clone, Debug, PartialEq)]
pub struct ContextMenu {
    /// What it is for.
    pub target: Target,
    /// Its top-left corner, in window coordinates.
    pub at: Point,
    /// The item the keyboard is on.
    pub pick: Option<usize>,
    /// The pointer is over it, so a press there isn't "outside".
    pub hovered: bool,
    /// The press that opened it is still to be reported by the window,
    /// and must not close it.
    pub fresh: bool,
}

/// One line of a menu.
#[derive(Clone, Debug)]
pub struct Item {
    /// Its words.
    pub label: &'static str,
    /// What choosing it sends; `None` greys it out.
    pub message: Option<Message>,
    /// The hover hint: what it does, or why it can't (R6).
    pub hint: String,
    /// It destroys something (Delete): set apart by a divider and drawn in
    /// the danger colour (R7, UX review F22).
    pub danger: bool,
}

/// The next enabled item from `pick`, `forward` or back, round the ends.
#[must_use]
pub fn step(items: &[Item], pick: Option<usize>, forward: bool) -> Option<usize> {
    let n = items.len();
    if n == 0 {
        return None;
    }
    let mut i = pick.unwrap_or(if forward { n - 1 } else { 0 });
    for _ in 0..n {
        i = if forward {
            (i + 1) % n
        } else {
            (i + n - 1) % n
        };
        if items[i].message.is_some() {
            return Some(i);
        }
    }
    None
}

/// The menu, placed at its corner.
pub fn view<'a>(m: &ContextMenu, items: Vec<Item>) -> Element<'a, Message> {
    let mut lines: Vec<Element<'a, Message>> = Vec::new();
    for (i, item) in items.into_iter().enumerate() {
        let chosen = m.pick == Some(i);
        if item.danger {
            lines.push(iced::widget::rule::horizontal(1).into());
        }
        let danger = item.danger;
        let label = text(item.label)
            .size(13)
            .style(move |theme: &iced::Theme| text::Style {
                color: danger.then(|| theme.palette().danger),
            });
        lines.push(with_hint(
            button(label)
                .on_press_maybe(item.message.map(|msg| Message::MenuChoose(Box::new(msg))))
                .width(190)
                .padding([4, 10])
                .style(style::row(chosen)),
            item.hint,
        ));
    }
    let menu = mouse_area(
        // A fixed width: the divider before Delete would stretch it otherwise.
        container(Column::with_children(lines).spacing(1).width(190))
            .padding(4)
            .style(style::modal),
    )
    .on_enter(Message::MenuHover(true))
    .on_exit(Message::MenuHover(false));
    container(menu)
        .padding(iced::Padding {
            top: m.at.y,
            left: m.at.x,
            ..iced::Padding::ZERO
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(on: bool) -> Item {
        Item {
            label: "x",
            message: on.then_some(Message::Undo),
            hint: String::new(),
            danger: false,
        }
    }

    #[test]
    fn steps_skip_greyed_items() {
        // S19 R5, R6.
        let items = [item(true), item(false), item(true)];
        assert_eq!(step(&items, None, true), Some(0));
        assert_eq!(step(&items, Some(0), true), Some(2));
        assert_eq!(step(&items, Some(2), true), Some(0));
        assert_eq!(step(&items, None, false), Some(2));
        assert_eq!(step(&items, Some(2), false), Some(0));
        assert_eq!(step(&[item(false)], None, true), None);
    }
}

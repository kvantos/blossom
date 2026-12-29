//! Selecting and copying a note's text (S27).

use blossom_core::render::Block;
use blossom_core::share::{self, Place};
use iced::Task;
use iced::keyboard::{self, Key};

use super::{App, Message, View};
use crate::menu::Item;
use crate::select::{Pick, Picked};

/// What the menu and the keys do with the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAction {
    /// Copy it as plain text.
    Copy,
    /// Copy it with bold, lists, links and tables.
    CopyFormatted,
    /// Select the whole note.
    All,
}

impl App {
    /// Messages of the open note's text: its selection, menu and size.
    pub(super) fn note_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Pick(pick) => self.on_pick(pick),
            Message::TextMenu(at) => self.text_menu(at),
            Message::TextAction(action) => return self.text_action(action),
            Message::TextSize(step) => self.change_text_size(step),
            Message::CjkLoaded(percent, base, family) => self.cjk_loaded(percent, base, family),
            other => return self.picture_message(other),
        }
        Task::none()
    }

    /// The pointer pressed or dragged in the note's text.
    pub(super) fn on_pick(&mut self, pick: Pick) {
        // A press beside an open menu only closes the menu.
        if self.menu.is_some() {
            return;
        }
        if let Some(f) = &mut self.file {
            f.picked = Picked::after(f.picked, pick);
        }
    }

    /// The button is up: the selection stays as it is.
    pub(super) fn pick_done(&mut self) {
        if let Some(p) = self.file.as_mut().and_then(|f| f.picked.as_mut()) {
            p.held = false;
        }
    }

    /// The selected part of the note, unless empty.
    fn selected_blocks(&self) -> Option<Vec<Block>> {
        let f = self.file.as_ref().filter(|f| f.editor.is_none())?;
        let p = f.picked.filter(|p| !p.is_empty())?;
        let blocks = share::cut(&f.blocks, p.anchor, p.head);
        (!blocks.is_empty()).then_some(blocks)
    }

    /// Copy, Copy with formatting, Select all.
    pub(super) fn text_action(&mut self, action: TextAction) -> Task<Message> {
        if action == TextAction::All {
            if let Some(f) = &mut self.file {
                let last = share::pieces(&f.blocks);
                f.picked = last.last().map(|text| Picked {
                    anchor: Place::default(),
                    head: Place {
                        piece: last.len() - 1,
                        at: text.len(),
                    },
                    held: false,
                });
            }
            return Task::none();
        }
        let Some(blocks) = self.selected_blocks() else {
            return Task::none();
        };
        let plain = share::plain(&blocks);
        if action == TextAction::CopyFormatted {
            if self.copy_html(&share::html(&blocks), &plain) {
                self.say("Copied with formatting");
                return Task::none();
            }
            self.say("This desktop didn't take the formatting; copied as plain text");
        } else {
            self.say("Copied");
        }
        iced::clipboard::write(plain)
    }

    /// Puts HTML and the same as plain text on the clipboard; whether it
    /// worked.
    fn copy_html(&mut self, html: &str, plain: &str) -> bool {
        self.clipboard()
            .is_some_and(|c| c.set_html(html, Some(plain)).is_ok())
    }

    /// The clipboard, for more than plain text.
    pub(super) fn clipboard(&mut self) -> Option<&mut arboard::Clipboard> {
        // Kept: on X11 what was copied is gone once the last handle is.
        if self.clipboard.is_none() {
            self.clipboard = arboard::Clipboard::new().ok();
        }
        self.clipboard.as_mut()
    }

    /// Ctrl+C, Ctrl+A and Esc in a note that is being read (R2). A text
    /// field or editor with the focus takes them before the app sees them.
    pub(super) fn text_key(
        &mut self,
        key: &Key,
        physical: keyboard::key::Physical,
        m: keyboard::Modifiers,
    ) -> Option<Task<Message>> {
        let reading = self.view == View::Files
            && self.capture.is_none()
            && self.refile.is_none()
            && self.settings_panel.is_none()
            && self.file.as_ref().is_some_and(|f| f.editor.is_none());
        if !reading {
            return None;
        }
        if matches!(key, Key::Named(keyboard::key::Named::Escape)) {
            let had = self.file.as_mut()?.picked.take()?;
            return (!had.is_empty()).then(Task::none);
        }
        if !m.command() || m.shift() || m.alt() {
            return None;
        }
        match key.to_latin(physical)?.to_ascii_lowercase() {
            'c' => Some(self.text_action(TextAction::Copy)),
            'a' => Some(self.text_action(TextAction::All)),
            _ => None,
        }
    }

    /// A right click in the note's text (R3).
    pub(super) fn text_menu(&mut self, at: iced::Point) {
        let target = self.text_target();
        self.open_menu(target, at);
        // The same press also reaches `open_menu_here`.
        if let Some(m) = &mut self.menu {
            m.fresh = true;
        }
    }

    /// The items of the text's menu.
    pub(super) fn text_items(&self) -> Vec<Item> {
        let some = self.selected_blocks().is_some();
        let copy = |label, action, hint: &str| Item {
            label,
            message: some.then_some(Message::TextAction(action)),
            danger: false,
            hint: if some {
                hint.to_string()
            } else {
                "Select some text first: drag over it, or double-click a word".into()
            },
        };
        vec![
            copy(
                "Copy",
                TextAction::Copy,
                "Copy as plain text, for a terminal or anywhere",
            ),
            copy(
                "Copy with formatting",
                TextAction::CopyFormatted,
                "Keep bold, lists, links and tables, for an email or a document",
            ),
            Item {
                label: "Select all",
                message: Some(Message::TextAction(TextAction::All)),
                danger: false,
                hint: "Select this heading's whole text".into(),
            },
        ]
    }
}

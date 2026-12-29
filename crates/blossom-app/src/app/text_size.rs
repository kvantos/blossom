//! The text size of the open file (S30 R1, R2) and the font for larger
//! Chinese characters (R3).

use blossom_core::render::Span;
use iced::widget::{button, container, row, text};
use iced::{Element, Fill, Font, Task};

use super::{App, Message, with_hint};
use crate::read::{self, Ink};
use crate::{cjk, fonts, settings};

/// The scaled Chinese font the editor uses, and what it was made for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Scaled {
    /// The size in percent and the font it goes with, once asked for.
    asked: Option<(u32, Font)>,
    /// Its family, once loaded.
    family: Option<&'static str>,
}

/// A size `by` pixels from `default`, within what Settings offers.
fn sized(default: u32, by: i32) -> u32 {
    default
        .saturating_add_signed(by)
        .clamp(*settings::SIZES.start(), *settings::SIZES.end())
}

impl App {
    /// How much larger than the default `file`'s text is, in pixels.
    fn enlarged(&self, file: Option<&str>) -> i32 {
        match (&self.root, file) {
            (Some(root), Some(f)) => self.state.text_size(&root.join(f)),
            _ => 0,
        }
    }

    /// The open file's path in the notes folder.
    fn open_path(&self) -> Option<&str> {
        self.file.as_ref().map(|f| f.path.as_str())
    }

    /// The note view's size for the open file.
    pub(super) fn read_size(&self) -> u32 {
        sized(self.settings.read_size, self.enlarged(self.open_path()))
    }

    /// The editor's size for `file`, else for the open one.
    pub(super) fn editor_size(&self, file: Option<&str>) -> u32 {
        let file = file.or(self.open_path());
        sized(self.settings.editor_size, self.enlarged(file))
    }

    /// A−, A+ (`Some` step) or back to the default (S30 R1).
    pub(super) fn change_text_size(&mut self, step: Option<i32>) {
        let (Some(root), Some(f)) = (&self.root, &self.file) else {
            return;
        };
        let path = root.join(&f.path);
        let now = self.state.text_size(&path);
        let new = step.map_or(0, |s| now + s);
        // Past the smallest or largest size nothing would change.
        if step.is_some()
            && sized(self.settings.read_size, new) == sized(self.settings.read_size, now)
        {
            return;
        }
        self.state.set_text_size(&path, new);
        self.save_app_state();
    }

    /// The size buttons above a note, in view and while editing.
    pub(super) fn size_buttons(&self, editing: bool) -> Element<'_, Message> {
        let size = if editing {
            self.editor_size(None)
        } else {
            self.read_size()
        };
        let changed = self.enlarged(self.open_path()) != 0;
        let small = |label: String, to: Option<Option<i32>>, hint: &'static str| {
            with_hint(
                button(text(label).size(13))
                    .on_press_maybe(to.map(Message::TextSize))
                    .padding([3, 6])
                    .style(button::text),
                hint,
            )
        };
        row![
            small(
                "A−".into(),
                Some(Some(-1)),
                "Smaller text in this file, in view and editor"
            ),
            small(
                size.to_string(),
                changed.then_some(None),
                if changed {
                    "This file's text size. Click for the default from Settings"
                } else {
                    "The text size, the default from Settings"
                }
            ),
            small(
                "A+".into(),
                Some(Some(1)),
                "Larger text in this file, in view and editor"
            ),
        ]
        .align_y(iced::Center)
        .into()
    }

    /// A heading's title with the size buttons beside it.
    pub(super) fn title_row<'a>(&'a self, title: &'a [Span], ink: Ink) -> Element<'a, Message> {
        row![
            container(read::sized(title, ink.size * 8 / 5, ink, Message::Link)).width(Fill),
            self.size_buttons(false),
        ]
        .spacing(8)
        .align_y(iced::Center)
        .into()
    }

    /// Loads the scaled Chinese font when the setting or the editor's font
    /// changed (S30 R3), off the window's thread.
    pub(super) fn cjk_font(&mut self) -> Task<Message> {
        let base = fonts::named(self.settings.editor_font.as_deref(), Font::MONOSPACE);
        let want = (self.settings.cjk_size, base);
        if self.cjk.asked == Some(want) {
            return Task::none();
        }
        self.cjk = Scaled {
            asked: Some(want),
            family: None,
        };
        if want.0 == 100 {
            return Task::none();
        }
        Task::perform(async move { cjk::load(base, want.0) }, move |family| {
            Message::CjkLoaded(want.0, base, family)
        })
    }

    /// The scaled font is there, or can't be had.
    pub(super) fn cjk_loaded(&mut self, percent: u32, base: Font, family: Option<&'static str>) {
        if self.cjk.asked != Some((percent, base)) {
            return; // the setting changed meanwhile
        }
        self.cjk.family = family;
        if family.is_none() {
            self.say(
                "The editor can't draw Chinese characters larger: no installed font for them \
                 could be scaled. The note view does.",
            );
        }
    }

    /// The editor's font for Chinese characters, when they are larger.
    pub(super) fn cjk_family(&self) -> Option<&'static str> {
        self.cjk.family
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_stay_in_range() {
        assert_eq!(sized(15, 4), 19);
        assert_eq!(sized(15, -20), *settings::SIZES.start());
        assert_eq!(sized(27, 5), *settings::SIZES.end());
    }
}

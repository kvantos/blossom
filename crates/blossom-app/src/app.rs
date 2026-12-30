//! The application: state, messages, update and view.
//!
//! Three panes: the notebooks tree, the outline of the selected file, and the
//! read view of the selected heading (or the file's top). The read view turns
//! into a section editor on demand. All file access happens in the
//! [`worker`]; this module holds what is on screen and the unsaved text.
//!
//! Every local change goes through [`OpenFile::change`] (undo) and
//! [`App::save_open`] (autosave). Disk versions arrive as worker events and
//! go through [`App::on_disk`], which adopts, merges or reports a conflict.
//!
//! The agenda replaces the outline and read view when chosen in the sidebar.
//! Operations that may touch other files (checking off agenda entries,
//! capture, refile, archive) run in the worker as an [`Op`]; the message line
//! then offers to undo them, which restores the files only if nothing
//! changed them since.
//!
//! Images in the read view are read by the worker and cached per open file.
//! A file dropped on the window, or an image pasted with Ctrl/Cmd+V, is
//! stored as an attachment and linked at the cursor (when editing) or at
//! the end of the selected heading. Diagrams open in their own editor in
//! the main area.

mod checking;
mod exporting;
mod pictures;
mod placing;
mod selection;
mod text_size;

pub use checking::Check;
pub use pictures::{AttachmentAction, TextFound};
pub use selection::TextAction;

/// The hint of the Picture… buttons.
pub const PICTURE_HINT: &str = "Copy pictures into your notes folder and show them here";

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use blossom_core::editing;
use blossom_core::render::Span;
use blossom_core::{Document, EditError, Heading, PlanningKind, Timestamp};
use blossom_index::calendar::Calendar;
use blossom_vault::Revision;
use blossom_vault::ops::HeadingRef;
use chrono::{Datelike, NaiveDate, NaiveTime};
use iced::keyboard::{self, Key};
use iced::theme::Mode;
use iced::widget::text_editor::{Action, Edit};
use iced::widget::{
    Column, button, column, container, mouse_area, pick_list, row, rule, scrollable, space, stack,
    text, text_editor, text_input,
};
use iced::{Element, Fill, Font, Length, Subscription, Task, Theme, font, mouse, window};

use crate::agenda;
use crate::capture_editor::{self, CaptureEditor};
use crate::drag::{self, Drag, Pointer};
use crate::draw::{self, DiagramEditor};
use crate::editor::{self, Command};
use crate::file::{DiskCopy, DiskState, Group, OpenFile, SectionEditor, Selected};
use crate::fonts;
use crate::icons;
use crate::keys::{self, AppKey};
use crate::log::{self, Log};
use crate::meaning;
use crate::menu::{self, ContextMenu};
use crate::meta;
use crate::newfile::{self, NewFile, NewFileMsg};
use crate::outline;
use crate::panels::{self, RefilePicker};
use crate::read::{self, Actions, Ink, Picture};
use crate::script::{self, Script, Step};
use crate::search;
use crate::settings::Settings;
use crate::settings_panel::{self, Setting};
use crate::shot;
use crate::state::{self, State};
use crate::style::Colours;
use crate::style::{self, Chip};
use crate::topbar;
use crate::tree::{self, FileInfo};
use crate::worker::{self, Event, Handle, Op, OpenVault, Request, SearchResults};
use blossom_vault::config::{self, Config, edit};

/// How many times a stopped worker is restarted before edits are written
/// directly for the rest of the session.
const WORKER_RESTARTS: u32 = 2;

/// The section editor's widget id, for focusing it.
const EDITOR_ID: &str = "section-editor";

/// Shown in the keyword and priority pickers for "none".
/// "None" in the keyword and priority pickers (S14 R14).
const NONE: &str = meta::NONE;

/// The welcome screen's suggested folder, created on Open if missing.
const DEFAULT_FOLDER: &str = "~/Notes";

/// The app.
#[allow(clippy::struct_excessive_bools)] // independent switches
pub struct App {
    /// The system's light/dark mode; `Mode::None` until known.
    system: Mode,
    /// The appearance choices, from the config's `[appearance]`.
    settings: Settings,
    /// The config as last read, to tell what a hand edit changed.
    config: Config,
    /// `config.toml`, which the app watches and writes choices to; `None`
    /// in tests.
    config_path: Option<PathBuf>,
    /// The Settings panel, when open.
    settings_panel: Option<settings_panel::Panel>,
    /// The summary model's download, while it runs (S20 R15).
    summary_download: Option<SummaryDownload>,
    /// The sidebar is shown.
    sidebar: bool,
    /// The sidebar's "New file" form, when open.
    new_file: Option<NewFile>,
    /// The text of the last kill (C-k, M-d, M-DEL), for C-y.
    kill_ring: editor::KillRing,
    /// The file last open in each folder.
    state: State,
    /// Where `state` is saved; `None` in tests.
    state_path: Option<PathBuf>,
    /// The `AppImage` this runs from, if it does (S24 R3).
    appimage: Option<PathBuf>,
    /// A folder just opened: open its start file once the list arrives.
    choose_start: bool,
    /// The installed fonts, once read for the Settings panel.
    fonts: Option<Arc<fonts::Installed>>,
    worker: Option<Handle>,
    /// A vault to open as soon as the worker is ready.
    pending: Option<OpenVault>,
    /// Used to open a typed-in or picked folder.
    template: OpenVault,
    vault_input: String,
    /// Whether `vault_input` names a folder that already exists.
    vault_exists: bool,
    root: Option<PathBuf>,
    files: Arc<Vec<FileInfo>>,
    collapsed_folders: HashSet<String>,
    /// The filter chips and the search results' order (S21 R4, R7).
    arranging: crate::headings::Arranging,
    /// The code block language box's list (S23 R2).
    code_languages: iced::widget::combo_box::State<String>,
    /// Files dropped or picked for import (S20 R8).
    imports: Imports,
    file: Option<OpenFile>,
    /// Disk state of files with unsaved or conflicting edits, and of the open file.
    disk: HashMap<String, DiskState>,
    /// Every message, and the line at the bottom (S12).
    log: Log,
    /// The log panel's text, kept while it is open.
    log_content: text_editor::Content,
    /// Closing: waiting for the worker to write pending saves.
    closing: bool,
    /// A vault to open once the flushes of the current one are done.
    opening: Option<OpenVault>,
    /// `Flush` requests not yet answered with `Flushed`.
    flushes: u32,
    /// A close was refused once because of an unresolved conflict.
    close_warned: bool,
    today: NaiveDate,
    /// The screenshot developer hook, when on.
    shot: Option<shot::Plan>,
    /// What the main area shows.
    view: View,
    /// The latest agenda from the worker.
    agenda: Option<Arc<Calendar>>,
    /// The agenda with only the chosen files.
    agenda_shown: Option<Arc<Calendar>>,
    /// Where the agenda is: scope, the day it shows, the timeline open.
    agenda_place: agenda::Place,
    /// The search field's text.
    search_input: String,
    /// The query the results are for: what's typed, and still the search
    /// run with Enter after the field is cleared (S24 R6).
    search_query: String,
    /// Results for `search_query`, once they arrive.
    search: Option<Arc<SearchResults>>,
    /// The search screen's "By meaning" switch.
    search_meaning: bool,
    /// How search by meaning is getting on, once started.
    meaning: Option<meaning::Status>,
    /// What to select once its file has loaded: a heading or the intro.
    pending_heading: Option<(String, Selected)>,
    /// Workers started so far, less one: the worker subscription's id.
    worker_runs: u32,
    /// The worker kept stopping: edits are written directly.
    worker_failed: bool,
    /// After a worker restart: the file to show again and the message.
    restarted: Option<(Option<(String, Selected)>, String)>,
    /// The last operation's message, and its changes while it can be undone.
    /// Capture, while open.
    capture: Option<CaptureEditor>,
    /// A capture or diagram save was sent and its result is awaited.
    awaiting: Awaiting,
    /// The refile picker, while open.
    refile: Option<RefilePicker>,
    /// The diagram editor, while open.
    diagram: Option<DiagramEditor>,
    /// The outline heading under the pointer.
    hover_heading: Option<usize>,
    /// Where headings go, and when they were edited (S28).
    placing: placing::Placing,
    /// Attached files' menu and text (S31).
    pictures: pictures::Pictures,
    /// The sidebar file under the pointer.
    hover_file: Option<String>,
    /// A heading pressed on or being dragged to a sidebar file.
    drag: Option<Drag>,
    /// Dragging the log panel's top edge: the pointer's first height
    /// (once seen) and the panel's height when the drag began.
    log_resize: Option<(Option<f32>, f32)>,
    /// The sidebar shows every file, past what fits (S18 R3).
    files_expanded: bool,
    /// The notes folder's tags, most used first (S14 R11).
    tags: Arc<Vec<(String, usize)>>,
    /// The thread writing import summaries (S20 R11).
    summaries: crate::summaries::Summaries,
    /// The answer to the search, once asked for (S35).
    asked: Option<crate::answers::Asked>,
    /// The last summary job's id.
    summary_jobs: u64,
    /// The open right-click menu (S19).
    menu: Option<ContextMenu>,
    /// The clipboard, once used for formatted text (S27 R4).
    clipboard: Option<arboard::Clipboard>,
    /// Where the pointer last was, while over the lists (for menus).
    pointer_at: Option<iced::Point>,
    /// A file being renamed in place in the sidebar (S19 R3).
    renaming: Option<Rename>,
    /// A renamed file was open: open it under its new name when done.
    follow_rename: Option<String>,
    /// The window's size, to keep menus inside it.
    window_size: Option<iced::Size>,
    /// A walkthrough being played (debug builds, S17 R3).
    script: Option<Script>,
    /// The editor's font for larger Chinese characters (S30 R3).
    cjk: text_size::Scaled,
}

/// A file being renamed in the sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Rename {
    /// Its path now.
    from: String,
    /// What is typed.
    input: String,
    /// The folder kept in front of what is typed (Rename), or `None` when
    /// the whole path is typed (Move to folder).
    folder: Option<String>,
}

impl Rename {
    /// The new path, or why it can't be.
    fn target(&self, files: &[FileInfo]) -> Result<String, String> {
        let typed = match &self.folder {
            Some(folder) => format!("{folder}{}", self.input.trim()),
            None => self.input.clone(),
        };
        let path = blossom_vault::ops::new_file_path(&typed)?;
        if path == self.from {
            return Err("That is its name now".to_string());
        }
        let lower = path.to_lowercase();
        if files
            .iter()
            .any(|f| f.path != self.from && f.path.to_lowercase() == lower)
        {
            return Err(format!("{path} exists already"));
        }
        Ok(path)
    }
}

/// A save whose result closes its panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Awaiting {
    /// Nothing.
    Nothing,
    /// A capture.
    Capture,
    /// A new file.
    NewFile,
    /// A diagram.
    Diagram,
}

/// What the main area shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// The outline and read view of a file.
    Files,
    /// The agenda.
    Agenda,
    /// The search screen.
    Search,
}

/// Everything that can happen.
#[derive(Clone, Debug)]
pub enum Message {
    /// The open file's text larger or smaller by so many pixels, or back
    /// to the default (S30 R1).
    TextSize(Option<i32>),
    /// The pointer selects in the note's text (S27 R1).
    Pick(crate::select::Pick),
    /// A right click in the note's text, at this place in the window.
    TextMenu(iced::Point),
    /// Copy the selection, or select all (S27 R2, R3).
    TextAction(TextAction),
    /// Check in the editor (S33).
    Check(Check),
    /// Offer the formats to export the selected heading to (S32 R1).
    OfferExport,
    /// Ask where the heading goes in this format.
    Export(usize, exporting::Format),
    /// Export to the file picked.
    ExportTo(Box<exporting::Export>, PathBuf),
    /// How it went; `None` when no file was picked.
    Exported(Option<exporting::Exported>),
    /// Open the folder of the file just exported (S32 R6).
    ShowMade,
    /// Pick pictures to put into the note (S31 R1).
    InsertPicture,
    /// The pictures picked.
    PicturesPicked(Vec<PathBuf>),
    /// A right click on this link or picture (S31 R5).
    LinkMenu(String),
    /// An item of an attached file's menu.
    Attachment(String, AttachmentAction),
    /// The pixels to copy.
    PictureRead(Result<Arc<pictures::Pixels>, String>),
    /// The text read from a picture (S31 R2).
    TextRead(Result<String, String>),
    /// A button of the panel with that text.
    TextFound(TextFound),
    /// The scaled Chinese font: percent, the font it goes with, its family.
    CjkLoaded(u32, Font, Option<&'static str>),
    /// From the worker.
    Worker(Event),
    /// The system switched light/dark.
    Mode(Mode),
    /// The welcome screen's folder field.
    VaultInput(String),
    /// Open the typed folder, creating it if it doesn't exist.
    OpenTyped,
    /// Show the system folder picker.
    PickFolder,
    /// The folder picker closed.
    Picked(Option<PathBuf>),
    /// `config.toml` changed on disk.
    ConfigChanged,
    /// Fold or unfold a folder in the tree.
    ToggleFolder(String),
    /// Show a file's outline.
    SelectFile(String),
    /// Fold or unfold a heading in the outline.
    ToggleFold(usize),
    /// Show something in the read view.
    Select(Selected),
    /// A link was clicked.
    Link(String),
    /// A checkbox in the read view, at this offset of the rendered text.
    ToggleCheckbox(usize),
    /// Open the section editor on the selection.
    StartEditing,
    /// Close the section editor.
    StopEditing,
    /// The editor's cursor, selection or text.
    EditorAction(Action),
    /// One of the editor's own keys.
    EditorCommand(Command),
    /// Undo the last change.
    Undo,
    /// Redo.
    Redo,
    /// Metadata panel: TODO keyword.
    SetKeyword(String),
    /// Metadata panel: priority.
    SetPriority(String),
    /// Metadata panel: a text field changed.
    Input(Field, String),
    /// Metadata panel: apply a text field.
    Apply(Field),
    /// Metadata panel: remove a tag chip (S14 R10).
    TagRemove(String),
    /// Metadata panel: take a suggested tag (S14 R11).
    TagPick(String),
    /// Metadata panel: the date picker (S14 R7).
    Picker(meta::PickerMsg),
    /// A right-click menu item was chosen: close the menu, then this.
    MenuChoose(Box<Message>),
    /// The pointer is over the open menu (`true`) or left it.
    MenuHover(bool),
    /// The window opened or was resized.
    WindowSize(iced::Size),
    /// Play the walkthrough's next step.
    ScriptStep,
    /// A walkthrough screenshot arrived, for the named shot.
    ScriptShot(String, window::Screenshot),
    /// A heading's menu item (S19 R1).
    HeadingAction(usize, menu::HeadingAction),
    /// A file's menu item (S19 R2).
    FileAction(String, menu::FileAction),
    /// The in-place rename field.
    RenameInput(String),
    /// Rename the file as typed.
    RenameSubmit,
    /// Conflict: overwrite the disk version with the unsaved edits.
    KeepMine,
    /// Conflict: drop the unsaved edits (they stay in undo).
    UseDisk,
    /// A key nothing else handled.
    Key(keyboard::Event),
    /// The window's close button.
    CloseRequested,
    /// A second passed while the message line may fade.
    Tick,
    /// A minute passed: the date may have changed (S22 R1).
    Clock,
    /// Enter in the search field: remember the search, clear the field,
    /// keep the results (S24 R6, R7).
    SubmitSearch,
    /// Run an earlier search (S24 R7).
    RunSearch(String),
    /// Put the shown search back in the field to change it (S24 R6).
    EditQuery,
    /// Open or close the message log (`~`, Ctrl+Shift+M, the line's button).
    ToggleLog,
    /// Selecting and scrolling in the log (edits are ignored).
    LogAction(Action),
    /// Copy the whole log.
    CopyLog,
    /// Empty the log.
    ClearLog,
    /// Save the log to a file the user picks.
    SaveLog,
    /// The log's filter text.
    LogFilter(String),
    /// Order the sidebar's files.
    SortFiles(tree::Sort),
    /// Order the open file's heading list (S21 R1).
    SortHeadings(crate::headings::Sort),
    /// Turn a heading filter chip on or off; `None` shows all (S21 R4).
    FilterHeadings(Option<crate::headings::Show>),
    /// Order the search results (S21 R7).
    SortSearch(crate::headings::Sort),
    /// Copy this text: a code block's Copy button (S23 R3).
    CopyText(String),
    /// Put the editor's lines in a code block for this language (S23 R2).
    CodeBlock(String),
    /// Import: pick files to import as notes (S20 R8).
    ImportPick,
    /// Files to import, one after the other.
    Import(Vec<PathBuf>),
    /// The dropped files: attach them (`true`) or import them (`false`).
    DropChoose(bool),
    /// Neither: forget the dropped files.
    DropCancel,
    /// Show every file in the sidebar (`true`) or only what fits.
    ExpandFiles(bool),
    /// The log panel's top edge was pressed: resizing starts.
    LogResize,
    /// The log was saved (`None`: the dialog was cancelled).
    LogSaved(Result<Option<PathBuf>, String>),
    /// The screenshot hook's capture.
    Shot(iced::window::Screenshot),
    /// Show the agenda.
    ShowAgenda,
    /// The agenda's controls.
    Agenda(agenda::AgendaMsg),
    /// A formatting button over the editor.
    Format(crate::format::Format),
    /// The level picker over the editor (S14 R4).
    HeadingLevel(crate::format::Level),
    /// Leave the search results for the file's headings (S16 R6).
    CloseSearch,
    /// Show the search screen.
    ShowSearch,
    /// The search field changed.
    SearchInput(String),
    /// The "By meaning" switch changed.
    SearchMeaning(bool),
    /// Answer the search from the notes found (S35 R2).
    Answer,
    /// Stop writing the answer.
    AnswerStop,
    /// Download the language model, then answer.
    AnswerDownload,
    /// Settings → Import, where the model that answers is chosen.
    AnswerSettings,
    /// An answer job ended.
    Answered(u64, Result<blossom_semantic::Answer, String>),
    /// An import's summary is ready, or failed (S20 R11): the job's id.
    Summarised(u64, crate::summaries::Outcome),
    /// A second passed while a summary is being written.
    SummaryTick,
    /// Download the model for search by meaning.
    DownloadModel,
    /// Stop that download.
    CancelDownload,
    /// Try search by meaning again.
    RetryMeaning,
    /// Open a file at a heading (from the agenda or search).
    OpenHeading(String, usize),
    /// Open a file at its intro, the text before the first heading (from search).
    OpenIntro(String),
    /// Run a file operation in the worker.
    Run(Op),
    /// Undo the last operation.
    UndoOp,
    /// The pointer entered (`true`) or left an outline heading.
    HoverHeading(usize, bool),
    /// The pointer entered (`true`) or left a sidebar file.
    HoverFile(String, bool),
    /// A press, release or (while a drag is armed) move anywhere.
    Pointer(Pointer),
    /// Open the capture panel.
    OpenCapture,
    /// The Settings panel.
    Setting(Setting),
    /// Show or hide the sidebar.
    ToggleSidebar,
    /// The "New file" form.
    NewFile(NewFileMsg),
    /// Capture: choose a template, by its label.
    CaptureTemplate(String),
    /// Capture: file the entry in this file instead.
    CaptureFile(String),
    /// Capture: the heading the entry goes under (S28 R2).
    CaptureUnder(capture_editor::Place),
    /// Capture: typing in that field; emptied, nothing is chosen.
    CaptureUnderText(String),
    /// The pointer is over this part of a heading's row (S28 R3).
    HoverPart(usize, drag::Part),
    /// Capture: answer prompt N.
    CaptureAnswer(usize, String),
    /// Capture: save.
    CaptureSave,
    /// Capture: close without saving.
    CaptureCancel,
    /// Open the refile picker for the selected heading.
    StartRefile,
    /// Refile: the filter text.
    RefileFilter(String),
    /// Refile: move to target N.
    RefilePick(usize),
    /// Refile: close.
    RefileCancel,
    /// Archive the selected heading.
    Archive,
    /// An image's button in the read view: its link path.
    ImageAction(String),
    /// The clipboard's image as PNG, if it had one.
    Pasted(Option<Arc<Vec<u8>>>),
    /// The clipboard's text, for the editor.
    PasteText(Option<String>),
    /// A file was dropped on the window.
    Dropped(PathBuf),
    /// Start a new diagram for the selected heading.
    NewDiagram,
    /// A change in the diagram editor.
    Diagram(draw::Edit),
    /// Save the diagram.
    DiagramSave,
    /// Close the diagram editor without saving.
    DiagramCancel,
}

/// A metadata panel text field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// Tags.
    Tags,
    /// SCHEDULED.
    Scheduled,
    /// DEADLINE.
    Deadline,
}

impl App {
    /// A new app; `open` is the vault to open on start, if known.
    pub fn new(
        open: Option<OpenVault>,
        template: OpenVault,
        today: NaiveDate,
        shot: Option<shot::Plan>,
        (config, config_path): (Config, Option<PathBuf>),
    ) -> (App, Task<Message>) {
        let (settings, problems) = Settings::from_all(&config);
        let forced = shot.as_ref().and_then(|p| p.mode);
        let (search_input, search_meaning) = shot.as_ref().map_or_else(Default::default, |p| {
            (p.search.clone().unwrap_or_default(), p.meaning)
        });
        let mut app = App {
            system: Mode::None,
            settings,
            config,
            config_path,
            settings_panel: None,
            summary_download: None,
            sidebar: true,
            new_file: None,
            kill_ring: editor::KillRing::default(),
            state: State::default(),
            state_path: None,
            appimage: None,
            choose_start: false,
            fonts: None,
            worker: None,
            vault_exists: open.is_some() || typed_folder_exists(DEFAULT_FOLDER),
            vault_input: first_folder(open.as_ref()),
            pending: open,
            template,
            root: None,
            files: Arc::new(Vec::new()),
            collapsed_folders: HashSet::new(),
            arranging: crate::headings::Arranging::default(),
            code_languages: crate::format::languages(),
            imports: Imports::default(),
            file: None,
            disk: HashMap::new(),
            log: Log::default(),
            log_content: text_editor::Content::new(),
            closing: false,
            opening: None,
            flushes: 0,
            close_warned: false,
            today,
            view: if shot.as_ref().is_some_and(|p| p.search.is_some()) {
                View::Search
            } else if shot.as_ref().is_some_and(|p| p.agenda) {
                View::Agenda
            } else {
                View::Files
            },
            agenda_place: agenda::Place::new(
                shot.as_ref()
                    .and_then(|p| p.agenda_scope)
                    .unwrap_or_default(),
                today,
                true,
            ),
            shot,
            agenda: None,
            agenda_shown: None,
            search_query: search_input.clone(),
            search_input,
            search: None,
            search_meaning,
            meaning: None,
            pending_heading: None,
            worker_runs: 0,
            worker_failed: false,
            restarted: None,
            capture: None,
            awaiting: Awaiting::Nothing,
            refile: None,
            diagram: None,
            hover_heading: None,
            placing: placing::Placing::default(),
            pictures: pictures::Pictures::default(),
            hover_file: None,
            drag: None,
            log_resize: None,
            files_expanded: false,
            tags: Arc::new(Vec::new()),
            summaries: crate::summaries::Summaries::default(),
            asked: None,
            summary_jobs: 0,
            menu: None,
            pointer_at: None,
            renaming: None,
            follow_rename: None,
            window_size: None,
            script: None,
            cjk: text_size::Scaled::default(),
            clipboard: None,
        };
        if !problems.is_empty() {
            app.say(config_problem(&problems.join("; ")));
        }
        let welcome_shot = app.welcome_shot();
        let mode = match forced {
            Some(_) => Task::none(),
            None => iced::system::theme().map(Message::Mode),
        };
        (app, Task::batch([mode, welcome_shot]))
    }

    /// The screenshot hook with no folder to open: the welcome screen.
    fn welcome_shot(&self) -> Task<Message> {
        if self.shot.is_some() && self.pending.is_none() {
            capture()
        } else {
            Task::none()
        }
    }

    /// The app playing walkthrough `script` once its folder's files are
    /// listed (S17 R3).
    #[must_use]
    pub fn with_script(mut self, script: Option<Script>) -> App {
        self.script = script;
        self
    }

    /// Running from the `AppImage` at `appimage`: its applications-menu
    /// entry is added the first time, and kept pointing at it (S24 R3).
    #[must_use]
    pub fn with_desktop_entry(mut self, appimage: Option<PathBuf>) -> App {
        self.appimage = appimage;
        if self.state.desktop_entry != Some(false) {
            self.set_desktop_entry(true, self.state.desktop_entry.is_none());
        }
        self
    }

    /// Settings kept in the app's state, not the config file (S24 R3, R7).
    fn app_setting(&mut self, setting: &Setting) {
        match setting {
            Setting::DesktopEntry(on) => self.set_desktop_entry(*on, true),
            Setting::ClearSearches => {
                self.state.searches.clear();
                self.save_app_state();
                self.say("Forgot the earlier searches");
            }
            _ => {}
        }
    }

    /// Adds or takes away the `AppImage`'s applications-menu entry; `tell`
    /// says so in the message line.
    fn set_desktop_entry(&mut self, on: bool, tell: bool) {
        let (Some(image), Some(home)) = (self.appimage.clone(), config::data_home()) else {
            return;
        };
        let result = if on {
            crate::desktop::install(&home, &image).map(|_| ())
        } else {
            crate::desktop::remove(&home)
        };
        match result {
            Ok(()) => {
                if tell {
                    self.say(if on {
                        "Added Blossom to your applications menu, so its icon shows in the dock and task switcher (Settings → Appearance takes it away)"
                    } else {
                        "Took Blossom out of your applications menu"
                    });
                }
                if self.state.desktop_entry != Some(on) {
                    self.state.desktop_entry = Some(on);
                    self.save_app_state();
                }
            }
            Err(e) => self.say(format!("Couldn't change the applications menu entry: {e}")),
        }
    }

    /// The app with `messages` from starting up in the message log: a
    /// crash report from last time, folders moved (S24 R2, R4).
    #[must_use]
    pub fn with_messages(mut self, messages: &[String]) -> App {
        for m in messages {
            self.say(m.clone());
        }
        self
    }

    /// The app with the state saved at `path` (the last open files).
    #[must_use]
    pub fn with_state(mut self, path: Option<PathBuf>) -> App {
        self.state = path.as_deref().map_or_else(State::default, State::load);
        self.state_path = path;
        self.load_edited();
        if self.shot.as_ref().is_none_or(|p| p.agenda_scope.is_none()) {
            self.agenda_place.scope = self.state.agenda_scope;
        }
        self.agenda_place.timeline = !self.state.timeline_closed;
        self.agenda_place.months = !self.state.months_closed;
        self.agenda_place.bars = self.state.agenda_bars;
        self
    }

    /// The window title.
    pub fn title(&self) -> String {
        let vault = self
            .root
            .as_ref()
            .and_then(|r| r.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        match (vault, &self.file) {
            (Some(v), Some(f)) => format!("{} — {v} — Blossom", f.path),
            (Some(v), None) => format!("{v} — Blossom"),
            _ => "Blossom".to_string(),
        }
    }

    /// The chosen theme; `None` while following a system mode not yet known.
    pub fn theme(&self) -> Option<Theme> {
        let mode = self.mode();
        (mode != Mode::None).then(|| style::theme(self.colours(), mode))
    }

    /// The light/dark mode in use: the screenshot hook's, the chosen one, or
    /// the system's.
    fn mode(&self) -> Mode {
        self.shot
            .as_ref()
            .and_then(|p| p.mode)
            .unwrap_or_else(|| self.settings.mode.resolve(self.system))
    }

    /// The colours in use: the screenshot hook's or the chosen ones.
    fn colours(&self) -> Colours {
        self.shot
            .as_ref()
            .and_then(|p| p.colours)
            .unwrap_or(self.settings.colours)
    }

    /// The Settings panel as it opens: the typed fields as the config has
    /// them.
    fn new_settings_panel(&self) -> settings_panel::Panel {
        let semantic = &self.config.semantic;
        settings_panel::Panel {
            section: settings_panel::Section::default(),
            server: semantic.server.clone().unwrap_or_default(),
            server_model: semantic.server_model.clone().unwrap_or_default(),
            custom_path: semantic.custom_path.clone().unwrap_or_default(),
            query_prefix: semantic.query_prefix.clone().unwrap_or_default(),
            passage_prefix: semantic.passage_prefix.clone().unwrap_or_default(),
            installing: false,
            installing_summary: false,
            summary_server: self.config.import.server.clone().unwrap_or_default(),
            summary_server_model: self.config.import.server_model.clone().unwrap_or_default(),
            writing: settings_panel::WritingFields::new(&self.config.writing),
            zones: iced::widget::combo_box::State::new(agenda::prefs::zone_names()),
            tesseract: blossom_vault::convert::Tesseract::find().map(|t| t.languages()),
        }
    }

    /// The Settings panel's messages.
    fn on_setting(&mut self, message: Setting) -> Task<Message> {
        let mut new = self.settings.clone();
        match message {
            Setting::Open => {
                self.settings_panel = Some(self.new_settings_panel());
                if self.fonts.is_none() {
                    return Task::perform(async { fonts::installed() }, |i| {
                        Message::Setting(Setting::FontsListed(Arc::new(i)))
                    });
                }
                return Task::none();
            }
            Setting::Close => {
                self.settings_panel = None;
                return Task::none();
            }
            Setting::Section(section) => {
                if let Some(p) = &mut self.settings_panel {
                    p.section = section;
                }
                if section == settings_panel::Section::Writing {
                    return self.ask_ready();
                }
                return Task::none();
            }
            Setting::FontsListed(installed) => {
                self.fonts = Some(installed);
                return Task::none();
            }
            Setting::Model(m) => {
                self.write_config(&[edit::Change::set(Some("semantic"), "model", m.name())]);
                return Task::none();
            }
            Setting::Download => {
                self.send(Request::DownloadModel);
                return Task::none();
            }
            Setting::Refresh => {
                self.send(Request::RefreshMeaning);
                return Task::none();
            }
            Setting::Reset(section) => {
                self.reset_section(section);
                return Task::none();
            }
            Setting::Import(m) => return self.on_import_setting(m),
            Setting::Writing(m) => return self.on_writing_setting(m),
            m @ (Setting::DesktopEntry(_) | Setting::ClearSearches) => {
                self.app_setting(&m);
                return Task::none();
            }
            m @ (Setting::Server(_)
            | Setting::ServerModel(_)
            | Setting::ApplyServer
            | Setting::CustomPath(_)
            | Setting::QueryPrefix(_)
            | Setting::PassagePrefix(_)
            | Setting::ApplyCustom
            | Setting::PickCustom
            | Setting::CustomPicked(_)
            | Setting::Install
            | Setting::InstallFrom(_)
            | Setting::Installed(_)
            | Setting::ShowModelFolder) => return self.on_model_setting(m),
            Setting::Colours(c) => new.colours = c,
            Setting::Mode(m) => new.mode = m,
            Setting::ReadFont(f) => new.read_font = f.0,
            Setting::ReadSize(n) => new.read_size = n,
            Setting::EditorFont(f) => new.editor_font = f.0,
            Setting::EditorSize(n) => new.editor_size = n,
            Setting::CjkSize(n) => new.cjk_size = n,
            Setting::Labels(l) => new.top_bar_labels = l,
            Setting::EmacsKeys(on) => new.emacs_keys = on,
            Setting::WeekStart(w) => new.agenda.week_start = w,
            Setting::WorkStart(h) => {
                new.agenda.work = (h.0, new.agenda.work.1.max(h.0 + 1));
            }
            Setting::WorkEnd(h) => {
                new.agenda.work = (new.agenda.work.0.min(h.0.saturating_sub(1)), h.0);
            }
            Setting::AddZone(name) => {
                if let Ok(tz) = name.parse::<chrono_tz::Tz>()
                    && !new.agenda.zones.contains(&tz)
                    && new.agenda.zones.len() < agenda::prefs::MAX_ZONES
                {
                    new.agenda.zones.push(tz);
                }
            }
            Setting::RemoveZone(i) => {
                if i < new.agenda.zones.len() {
                    new.agenda.zones.remove(i);
                }
            }
        }
        self.set_settings(new);
        Task::none()
    }

    /// Writes `changes` to the config and applies it at once (the watcher
    /// then finds nothing new).
    fn write_config(&mut self, changes: &[edit::Change]) {
        let Some(path) = &self.config_path else {
            return;
        };
        match edit::apply(path, changes) {
            Ok(()) => self.reload_config(),
            Err(e) => self.say(format!("Couldn't save the setting: {e}")),
        }
    }

    /// Puts a Settings section back to its defaults: its keys are
    /// commented out, so the file shows the defaults again (S10 R9).
    fn reset_section(&mut self, section: settings_panel::Section) {
        if let Some((table, keys)) = section.keys() {
            let changes: Vec<edit::Change> = keys
                .iter()
                .map(|k| edit::Change::unset(Some(table), k))
                .collect();
            self.write_config(&changes);
            self.say(format!(
                "{} settings are back to their defaults",
                section.label()
            ));
        }
    }

    /// The server's and custom model's fields, and installing a model by
    /// hand (S16 R8, R10).
    fn on_model_setting(&mut self, m: Setting) -> Task<Message> {
        let data_dir = self.template.data_dir.clone().or_else(config::data_dir);
        let chosen =
            settings_panel::ModelChoice::from_config(self.config.semantic.model.as_deref())
                .and_then(settings_panel::ModelChoice::builtin);
        let pick = |title: &'static str, done: fn(Option<PathBuf>) -> Setting| {
            Task::perform(
                async move {
                    rfd::AsyncFileDialog::new()
                        .set_title(title)
                        .pick_folder()
                        .await
                        .map(|h| h.path().to_path_buf())
                },
                move |p| Message::Setting(done(p)),
            )
        };
        let Some(p) = self.settings_panel.as_mut() else {
            return Task::none();
        };
        match m {
            Setting::Server(s) => p.server = s,
            Setting::ServerModel(s) => p.server_model = s,
            Setting::ApplyServer => {
                let field = |key, value: &str| match value.trim() {
                    "" => edit::Change::unset(Some("semantic"), key),
                    v => edit::Change::set(Some("semantic"), key, v),
                };
                let changes = [
                    field("server", &p.server),
                    field("server_model", &p.server_model),
                ];
                self.write_config(&changes);
            }
            Setting::CustomPath(s) => p.custom_path = s,
            Setting::QueryPrefix(s) => p.query_prefix = s,
            Setting::PassagePrefix(s) => p.passage_prefix = s,
            Setting::PickCustom => return pick("The model's folder", Setting::CustomPicked),
            Setting::CustomPicked(Some(dir)) => p.custom_path = config::contract(&dir),
            Setting::ApplyCustom => {
                let field = |key, value: &str| {
                    if value.is_empty() {
                        edit::Change::unset(Some("semantic"), key)
                    } else {
                        edit::Change::set(Some("semantic"), key, value)
                    }
                };
                let changes = [
                    field("custom_path", p.custom_path.trim()),
                    field("query_prefix", &p.query_prefix),
                    field("passage_prefix", &p.passage_prefix),
                ];
                self.write_config(&changes);
            }
            Setting::Install => {
                return pick("The folder holding the model's files", Setting::InstallFrom);
            }
            Setting::InstallFrom(Some(from)) => {
                let (Some(model), Some(data_dir)) = (chosen, data_dir) else {
                    return Task::none();
                };
                p.installing = true;
                return install_model(model, from, data_dir);
            }
            Setting::Installed(r) => {
                p.installing = false;
                match r {
                    Ok(name) => {
                        self.done(format!("Installed the {name} model"));
                        self.send(Request::RetryMeaning);
                    }
                    Err(e) => self.say(format!("Couldn't install the model: {e}")),
                }
            }
            Setting::ShowModelFolder => {
                if let (Some(model), Some(data_dir)) = (chosen, data_dir) {
                    let dir = model.dir(&data_dir);
                    let shown = std::fs::create_dir_all(&dir)
                        .and_then(|()| open_externally(&dir.display().to_string()));
                    if let Err(e) = shown {
                        self.say(format!("Couldn't open {}: {e}", dir.display()));
                    }
                }
            }
            _ => {}
        }
        Task::none()
    }

    /// The Import section's messages: the summary model, its download and
    /// its server (S20 R15).
    fn on_import_setting(&mut self, m: settings_panel::ImportSetting) -> Task<Message> {
        use settings_panel::ImportSetting;
        let chosen = settings_panel::SummaryChoice::from_config(
            self.config.import.summary.as_deref(),
            self.data_dir().as_deref(),
        )
        .and_then(settings_panel::SummaryChoice::builtin);
        match m {
            ImportSetting::Summary(c) => {
                self.write_config(&[edit::Change::set(Some("import"), "summary", c.name())]);
            }
            ImportSetting::Graphics(g) => {
                self.write_config(&[edit::Change::set(Some("import"), "graphics", g.name())]);
            }
            ImportSetting::Ocr(c) => {
                self.write_config(&[edit::Change::set(Some("import"), "ocr", c.name())]);
            }
            ImportSetting::Server(s) => {
                if let Some(p) = &mut self.settings_panel {
                    p.summary_server = s;
                }
            }
            ImportSetting::ServerModel(s) => {
                if let Some(p) = &mut self.settings_panel {
                    p.summary_server_model = s;
                }
            }
            ImportSetting::ApplyServer => {
                let Some(p) = &self.settings_panel else {
                    return Task::none();
                };
                let field = |key, value: &str| match value.trim() {
                    "" => edit::Change::unset(Some("import"), key),
                    v => edit::Change::set(Some("import"), key, v),
                };
                let changes = [
                    field("server", &p.summary_server),
                    field("server_model", &p.summary_server_model),
                ];
                self.write_config(&changes);
            }
            ImportSetting::Download => {
                let data_dir = self.template.data_dir.clone().or_else(config::data_dir);
                if let (Some(model), Some(data_dir), None) =
                    (chosen, data_dir, &self.summary_download)
                {
                    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
                    self.summary_download = Some(SummaryDownload {
                        done: 0,
                        total: model.download_mb(),
                        cancel: cancel.clone(),
                    });
                    return download_summary(model, data_dir, cancel);
                }
            }
            ImportSetting::Cancel => {
                if let Some(d) = &self.summary_download {
                    d.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            ImportSetting::Progress(done, total) => {
                if let Some(d) = &mut self.summary_download {
                    (d.done, d.total) = (done, total);
                }
                if let Some(s) = self.capture.as_mut().and_then(|c| c.summary.as_mut()) {
                    s.download = s.waiting.is_some().then_some((done, total));
                }
            }
            ImportSetting::Downloaded(r) => {
                let cancelled = self
                    .summary_download
                    .take()
                    .is_some_and(|d| d.cancel.load(std::sync::atomic::Ordering::Relaxed));
                let task = Task::batch([
                    self.summary_model_ready(r.as_ref().err()),
                    self.answer_model_ready(r.as_ref().err()),
                ]);
                match r {
                    Ok(name) => self.done(format!("Downloaded the {name} summary model")),
                    Err(_) if cancelled => self.say("Stopped the summary model's download"),
                    Err(e) => self.say(format!("Couldn't download the summary model: {e}")),
                }
                return task;
            }
            m @ (ImportSetting::Install
            | ImportSetting::InstallFrom(_)
            | ImportSetting::Installed(_)) => return self.on_summary_install(m, chosen),
            ImportSetting::OpenLink(url) => {
                if let Err(e) = open_externally(&url) {
                    self.say(format!("Couldn't open {url}: {e}"));
                }
            }
        }
        Task::none()
    }

    /// Installing the summary model from a folder (S26 R2).
    fn on_summary_install(
        &mut self,
        m: settings_panel::ImportSetting,
        chosen: Option<blossom_semantic::SummaryModel>,
    ) -> Task<Message> {
        use settings_panel::ImportSetting;
        match m {
            ImportSetting::Install => {
                return Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title("The folder holding the summary model's files")
                            .pick_folder()
                            .await
                            .map(|h| h.path().to_path_buf())
                    },
                    |p| Message::Setting(Setting::Import(ImportSetting::InstallFrom(p))),
                );
            }
            ImportSetting::InstallFrom(from) => {
                let data_dir = self.template.data_dir.clone().or_else(config::data_dir);
                if let (Some(from), Some(model), Some(data_dir), Some(p)) =
                    (from, chosen, data_dir, &mut self.settings_panel)
                {
                    p.installing_summary = true;
                    return install_summary(model, from, data_dir);
                }
            }
            ImportSetting::Installed(r) => {
                if let Some(p) = &mut self.settings_panel {
                    p.installing_summary = false;
                }
                match r {
                    Ok(name) => {
                        self.done(format!("Installed the {name} summary model"));
                        // An import waiting for it goes on.
                        return self.summary_model_ready(None);
                    }
                    Err(e) => self.say(format!("Couldn't install the summary model: {e}")),
                }
            }
            _ => {}
        }
        Task::none()
    }

    /// Opens the capture editor on an import's entry (S20 R8) and starts
    /// its summary (R11).
    fn capture_import(&mut self, file: &str, prepared: &blossom_vault::Prepared) -> Task<Message> {
        let now = chrono::Local::now().naive_local();
        // The Import template, when there is one and the entry is for its
        // file (S20 R10).
        let template = self.config.import_template().ok().flatten().and_then(|t| {
            let i = self
                .template
                .templates
                .iter()
                .position(|o| o.key == t.key)?;
            (t.file == file).then_some((i, t))
        });
        let entry = template.as_ref().map_or_else(
            || blossom_core::capture::Expanded {
                text: prepared.entry.clone(),
                cursor: 0,
            },
            |(_, t)| prepared.with_template(&t.template, now),
        );
        self.capture = Some(CaptureEditor::imported(
            &self.template.templates,
            now,
            file,
            (&entry.text, entry.cursor),
            prepared.written.clone(),
            template.map(|(i, _)| i),
        ));
        self.awaiting = Awaiting::Nothing;
        let summary = self.start_reading(prepared);
        Task::batch([
            iced::widget::operation::focus(capture_editor::EDITOR),
            summary,
        ])
    }

    /// Where downloaded models are kept.
    fn data_dir(&self) -> Option<PathBuf> {
        self.template.data_dir.clone().or_else(config::data_dir)
    }

    /// Starts reading an import being captured (S20 R11, R13): its scan
    /// first, then its summary; at once, or after the summary model's
    /// download. Nothing when there is no scan to read and summaries are
    /// off or the file gave no text.
    fn start_reading(&mut self, prepared: &blossom_vault::Prepared) -> Task<Message> {
        use blossom_semantic::Summarizer;
        let how = match Summarizer::from_config(&self.config.import, self.data_dir().as_deref()) {
            Ok(how) => how,
            Err(e) => {
                self.say(format!("No summary: {e}"));
                Summarizer::Off
            }
        };
        let scan = match self.scan_job(prepared) {
            Some(Ok(scan)) => Some(scan),
            Some(Err(e)) => {
                self.say(format!("The scan wasn't read: {e}"));
                None
            }
            None => None,
        };
        let summarise = how != Summarizer::Off && !prepared.text.trim().is_empty();
        if scan.is_none() && !summarise {
            return Task::none();
        }
        let Some(data_dir) = self.template.data_dir.clone().or_else(config::data_dir) else {
            return Task::none();
        };
        self.summary_jobs += 1;
        let id = self.summary_jobs;
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let needs_download = matches!(how, Summarizer::Builtin(m)
            if cfg!(feature = "builtin-model") && !m.is_downloaded(&data_dir));
        let Some(c) = self.capture.as_mut() else {
            return Task::none();
        };
        let job = capture_editor::Waiting {
            title: prepared.title.clone(),
            text: prepared.text.clone(),
            scan,
        };
        c.summary = Some(capture_editor::PendingSummary {
            id,
            since: Instant::now(),
            cancel: cancel.clone(),
            reading: job.scan.as_ref().map(|s| s.progress.clone()),
            waiting: None,
            failed: None,
            download: None,
        });
        if needs_download {
            if let Some(s) = c.summary.as_mut() {
                s.waiting = Some(job);
            }
            if self.summary_download.is_some() {
                return Task::none();
            }
            return self.on_import_setting(settings_panel::ImportSetting::Download);
        }
        self.run_summary(id, how, data_dir, job, cancel)
    }

    /// What OCR should read in `prepared` (S20 R13), and with what; an
    /// error when the chosen engine can't be used; `None` for nothing.
    fn scan_job(
        &self,
        prepared: &blossom_vault::Prepared,
    ) -> Option<Result<crate::summaries::ScanJob, String>> {
        use blossom_semantic::ocr::{OcrChoice, OcrProgress};
        let pages = prepared.scan.clone()?;
        let engine =
            OcrChoice::from_config(&self.config.import).and_then(|c| c.engine(&self.config.import));
        let engine = match engine {
            Ok(None) => return None,
            Ok(Some(e)) => e,
            Err(e) => return Some(Err(e)),
        };
        let root = self.root.as_ref()?;
        let file = root.join(prepared.written.first()?);
        let cache = self
            .template
            .index_dir
            .clone()
            .or_else(|| config::index_dir(root))
            .map(|d| blossom_index::ocr_text_path(&d, &prepared.sha256));
        Some(Ok(crate::summaries::ScanJob {
            engine,
            file,
            pages,
            cache,
            progress: Arc::new(std::sync::Mutex::new(Some(OcrProgress::Page(0, 0)))),
        }))
    }

    /// Hands a job to the summary thread.
    fn run_summary(
        &mut self,
        id: u64,
        how: blossom_semantic::Summarizer,
        data_dir: PathBuf,
        job: capture_editor::Waiting,
        cancel: Arc<std::sync::atomic::AtomicBool>,
    ) -> Task<Message> {
        let (done, answer) = iced::futures::channel::oneshot::channel();
        self.summaries.send(crate::summaries::Job {
            how,
            data_dir,
            graphics: blossom_semantic::Graphics::from_config(&self.config.import),
            title: job.title,
            text: job.text,
            tags: self.tags.iter().map(|(t, _)| t.clone()).collect(),
            scan: job.scan,
            cancel,
            done,
        });
        Task::perform(
            async move {
                answer.await.unwrap_or_else(|_| crate::summaries::Outcome {
                    read: None,
                    summary: Some(Err("stopped".into())),
                })
            },
            move |r| Message::Summarised(id, r),
        )
    }

    /// The summary model's download ended (`failed` says why not): the
    /// job waiting for it starts, or says why it can't.
    fn summary_model_ready(&mut self, failed: Option<&String>) -> Task<Message> {
        let data_dir = self.data_dir();
        let Some(s) = self.capture.as_mut().and_then(|c| c.summary.as_mut()) else {
            return Task::none();
        };
        let Some(job) = s.waiting.take() else {
            return Task::none();
        };
        let mut how =
            blossom_semantic::Summarizer::from_config(&self.config.import, data_dir.as_deref())
                .unwrap_or(blossom_semantic::Summarizer::Off);
        if let Some(e) = failed {
            if job.scan.is_none() {
                s.failed = Some(format!(
                    "No summary: the summary model didn't download ({e})"
                ));
                return Task::none();
            }
            // The scan is still read, for search.
            how = blossom_semantic::Summarizer::Off;
        }
        s.since = Instant::now();
        let (id, cancel) = (s.id, s.cancel.clone());
        match data_dir {
            Some(dir) => self.run_summary(id, how, dir, job, cancel),
            None => Task::none(),
        }
    }

    /// The answer to the search and its buttons (S35).
    fn on_answer(&mut self, m: Message) -> Task<Message> {
        use crate::answers::{Asked, State};
        match m {
            Message::Answer => {
                let Some(r) = self.search.as_ref().filter(|r| r.meaning) else {
                    return Task::none();
                };
                self.summary_jobs += 1;
                self.asked = Some(Asked {
                    id: self.summary_jobs,
                    query: r.query.clone(),
                    ground: r.ground.clone(),
                    since: Instant::now(),
                    cancel: Arc::default(),
                    written: Arc::default(),
                    state: State::NeedsModel,
                });
                return self.write_answer();
            }
            Message::AnswerStop => self.asked = None,
            Message::AnswerDownload => {
                if let Some(a) = &mut self.asked {
                    a.state = State::Downloading;
                }
                if self.summary_download.is_none() {
                    return self.on_import_setting(settings_panel::ImportSetting::Download);
                }
            }
            Message::AnswerSettings => {
                return Task::done(Message::Setting(Setting::Open)).chain(Task::done(
                    Message::Setting(Setting::Section(settings_panel::Section::Import)),
                ));
            }
            Message::Answered(id, r) => {
                if let Some(a) = self.asked.as_mut().filter(|a| a.id == id) {
                    a.state = State::Done(r);
                }
            }
            _ => {}
        }
        Task::none()
    }

    /// Has the answer asked for written, when its model is there.
    fn write_answer(&mut self) -> Task<Message> {
        use blossom_semantic::{Graphics, Summarizer};
        let how = Summarizer::from_config(&self.config.import, self.data_dir().as_deref())
            .unwrap_or(Summarizer::Off);
        let data_dir = self.template.data_dir.clone().or_else(config::data_dir);
        let (Some(a), Some(data_dir)) = (&mut self.asked, data_dir) else {
            return Task::none();
        };
        let ready = match how {
            Summarizer::Builtin(m) => m.is_downloaded(&data_dir),
            Summarizer::Server(_) => true,
            Summarizer::Off => false,
        };
        if !ready {
            return Task::none();
        }
        a.state = crate::answers::State::Writing;
        a.since = Instant::now();
        let id = a.id;
        let (done, answer) = iced::futures::channel::oneshot::channel();
        self.summaries.answer(crate::summaries::AnswerJob {
            how,
            data_dir,
            graphics: Graphics::from_config(&self.config.import),
            question: a.ground.question.clone(),
            passages: a.ground.passages.iter().map(|(p, _)| p.clone()).collect(),
            written: a.written.clone(),
            cancel: a.cancel.clone(),
            done,
        });
        Task::perform(
            async move { answer.await.unwrap_or_else(|_| Err("stopped".into())) },
            move |r| Message::Answered(id, r),
        )
    }

    /// The language model's download ended (`failed` says why not): the
    /// answer waiting for it starts, or says why it can't.
    fn answer_model_ready(&mut self, failed: Option<&String>) -> Task<Message> {
        use crate::answers::State;
        let Some(a) = self
            .asked
            .as_mut()
            .filter(|a| matches!(a.state, State::Downloading))
        else {
            return Task::none();
        };
        if let Some(e) = failed {
            a.state = State::Done(Err(format!("the language model didn't download ({e})")));
            return Task::none();
        }
        self.write_answer()
    }

    /// A reading job ended: the scan's note leaves the entry once its text
    /// is read, and the summary goes in (S20 R11, R13).
    fn summarised(&mut self, id: u64, outcome: &crate::summaries::Outcome) {
        let Some(c) = self
            .capture
            .as_mut()
            .filter(|c| c.summary.as_ref().is_some_and(|s| s.id == id))
        else {
            return;
        };
        let builtin = matches!(
            blossom_semantic::ocr::OcrChoice::from_config(&self.config.import)
                .and_then(|o| o.engine(&self.config.import)),
            Ok(Some(blossom_semantic::ocr::OcrEngine::Builtin))
        );
        let mut problem = None;
        let read = matches!(&outcome.read, Some(Ok(t)) if !t.is_empty());
        match &outcome.read {
            Some(Ok(t)) if !t.is_empty() => {}
            Some(Ok(_)) if builtin => {
                problem = Some(format!(
                    "No readable English text in the scan. For other languages, {}.",
                    blossom_semantic::ocr::TESSERACT_HINT
                ));
            }
            Some(Ok(_)) => problem = Some("No readable text in the scan.".to_string()),
            Some(Err(e)) => problem = Some(format!("The scan wasn't read: {e}")),
            None => {}
        }
        if let Some(Err(e)) = &outcome.summary {
            problem = Some(format!("No summary: {e}"));
        }
        let summary = outcome.summary.as_ref().and_then(|r| r.as_ref().ok());
        c.add_reading(summary, read);
        match problem {
            Some(line) => {
                if let Some(s) = c.summary.as_mut() {
                    s.failed = Some(line.clone());
                    s.reading = None;
                }
                self.say(line);
            }
            None => c.summary = None,
        }
    }

    /// The Settings panel, when open.
    fn settings_view(&self) -> Option<Element<'_, Message>> {
        use settings_panel::{ModelChoice, SearchState, View};
        let panel = self.settings_panel.as_ref()?;
        let semantic = &self.config.semantic;
        let model = ModelChoice::from_config(semantic.model.as_deref())
            .filter(|m| ModelChoice::offered().contains(m));
        let data_dir = self.template.data_dir.clone().or_else(config::data_dir);
        let downloaded = model
            .and_then(ModelChoice::builtin)
            .zip(data_dir)
            .is_some_and(|(m, dir)| m.is_downloaded(&dir));
        // The dialog's chrome (title, buttons, margins) is about 150 px.
        let body_height = self
            .window_size
            .map_or(400.0, |s| (s.height * 0.8 - 150.0).clamp(300.0, 900.0));
        Some(settings_panel::view(View {
            body_height,
            panel,
            settings: &self.settings,
            installed: self.fonts.as_deref(),
            desktop_entry: self
                .appimage
                .as_ref()
                .map(|_| self.state.desktop_entry != Some(false)),
            folder: self
                .root
                .as_deref()
                .map(config::contract)
                .or_else(|| self.config.vault.clone()),
            config_path: self.config_path.as_deref().map(config::contract),
            search: SearchState {
                model,
                saved_server: (
                    semantic.server.as_deref().unwrap_or(""),
                    semantic.server_model.as_deref().unwrap_or(""),
                ),
                saved_custom: (
                    semantic.custom_path.as_deref().unwrap_or(""),
                    semantic.query_prefix.as_deref().unwrap_or(""),
                    semantic.passage_prefix.as_deref().unwrap_or(""),
                ),
                model_dir: model
                    .and_then(ModelChoice::builtin)
                    .zip(self.template.data_dir.clone().or_else(config::data_dir))
                    .map(|(m, d)| m.dir(&d)),
                downloaded,
                status: self.meaning.as_ref(),
                vault_open: self.root.is_some(),
                searches: self.state.searches.len(),
            },
            writing: settings_panel::WritingFields::new(&self.config.writing),
            import: {
                let import = &self.config.import;
                let summary = settings_panel::SummaryChoice::from_config(
                    import.summary.as_deref(),
                    self.data_dir().as_deref(),
                )
                .filter(|c| settings_panel::SummaryChoice::offered().contains(c));
                settings_panel::ImportState {
                    summary,
                    saved_server: (
                        import.server.as_deref().unwrap_or(""),
                        import.server_model.as_deref().unwrap_or(""),
                    ),
                    downloaded: summary
                        .and_then(settings_panel::SummaryChoice::builtin)
                        .zip(self.template.data_dir.clone().or_else(config::data_dir))
                        .is_some_and(|(m, dir)| m.is_downloaded(&dir)),
                    downloading: self.summary_download.as_ref().map(|d| (d.done, d.total)),
                    graphics: blossom_semantic::Graphics::from_config(import),
                    ocr: blossom_semantic::ocr::OcrChoice::from_config(import).ok(),
                    languages: import.languages.as_deref(),
                }
            },
        }))
    }

    /// Uses new Appearance choices and writes them to the config.
    fn set_settings(&mut self, settings: Settings) {
        let changes = settings.changes_from(&self.settings);
        let agenda_changed = settings.agenda != self.settings.agenda;
        self.settings = settings;
        if agenda_changed && self.view == View::Agenda {
            self.send_agenda();
        }
        let Some(path) = self.config_path.clone() else {
            return;
        };
        match edit::apply(&path, &changes) {
            // Kept in step with the file, so a later reload (a hand edit, or
            // Reset to defaults) sees what really changed.
            Ok(()) => {
                if let Ok(c) = Config::load(&path) {
                    self.config = c;
                }
            }
            Err(e) => self.say(format!("Couldn't save the appearance settings: {e}")),
        }
    }

    /// Moves "today" on when the date has changed, e.g. after a night with
    /// the app open (S22 R1). An agenda showing the old today moves with it.
    fn new_day(&mut self, today: NaiveDate) {
        if today == self.today {
            return;
        }
        let old = std::mem::replace(&mut self.today, today);
        if self.agenda_place.anchor == old {
            self.agenda_place.anchor = today;
        }
        if self.view == View::Agenda {
            self.send_agenda();
        }
    }

    /// Asks the worker for the agenda's days.
    fn send_agenda(&self) {
        if let Some(w) = &self.worker {
            let (from, to) = self.agenda_place.fetch(&self.settings.agenda);
            w.send(Request::Agenda(from, to));
        }
    }

    /// Scrolls the week's hour grid to the start of the working hours.
    fn agenda_to_work_hours(&self) -> Task<Message> {
        if self.agenda_place.scope != agenda::Scope::Week {
            return Task::none();
        }
        #[allow(clippy::cast_precision_loss)]
        let y = self.settings.agenda.work.0 as f32 * agenda::week::MIN_HOUR;
        iced::widget::operation::scroll_to(
            agenda::week::grid_id(),
            iced::widget::scrollable::AbsoluteOffset { x: 0.0, y },
        )
    }

    /// The agenda's controls: move, change scope, open or close the
    /// timeline (the last two are remembered).
    fn on_agenda(&mut self, m: &agenda::AgendaMsg) -> Task<Message> {
        match m {
            agenda::AgendaMsg::AllFiles(on) => {
                self.choose_agenda_files((!on).then(Vec::new));
                return Task::none();
            }
            agenda::AgendaMsg::File(path, on) => {
                let mut chosen: Vec<String> = match self.agenda_files() {
                    Some(c) => c.to_vec(),
                    None => self.files.iter().map(|f| f.path.clone()).collect(),
                };
                chosen.retain(|p| p != path);
                if *on {
                    chosen.push(path.clone());
                }
                let all = self.files.iter().all(|f| chosen.contains(&f.path));
                self.choose_agenda_files((!all).then_some(chosen));
                return Task::none();
            }
            _ => {}
        }
        let before = self.agenda_place;
        if self.agenda_place.update(m, self.today) {
            self.send_agenda();
        }
        let p = self.agenda_place;
        let kept = matches!(m, agenda::AgendaMsg::BarsDone)
            || p.scope != before.scope
            || p.timeline != before.timeline
            || p.months != before.months;
        if kept {
            self.state.agenda_bars = p.bars;
            self.state.agenda_scope = p.scope;
            self.state.timeline_closed = !p.timeline;
            self.state.months_closed = !p.months;
            if let Some(path) = &self.state_path
                && let Err(e) = self.state.save(path)
            {
                self.say(format!("Couldn't remember the agenda's layout: {e}"));
            }
        }
        if p.scope != before.scope {
            return self.agenda_to_work_hours();
        }
        Task::none()
    }

    /// The agenda's keys: Tab / Shift+Tab and ↓ ↑ move the highlight
    /// through the items, Enter shows the card, Enter again opens the
    /// heading. `None` when the key isn't one of these here.
    fn agenda_key(&mut self, key: &Key, modifiers: keyboard::Modifiers) -> Option<Task<Message>> {
        use keyboard::key::Named;
        let free = self.view == View::Agenda
            && self.settings_panel.is_none()
            && self.capture.is_none()
            && self.refile.is_none()
            && self.new_file.is_none()
            && (modifiers.is_empty() || modifiers == keyboard::Modifiers::SHIFT);
        if !free {
            return None;
        }
        let cal = self.agenda_shown.clone()?;
        let targets = agenda::targets(&cal, self.agenda_place, &self.settings.agenda, self.today);
        let place = &mut self.agenda_place;
        match key.as_ref() {
            Key::Named(Named::Tab) => place.step_focus(&targets, !modifiers.shift()),
            Key::Named(Named::ArrowDown) => place.step_focus(&targets, true),
            Key::Named(Named::ArrowUp) => place.step_focus(&targets, false),
            Key::Named(Named::Enter) => {
                if place.card
                    && let Some(target) = place.focus
                {
                    let note = match target {
                        agenda::Target::Span(i) => cal.ongoing.get(i).map(|s| &s.note),
                        agenda::Target::Item(d, i) => cal.on(d).get(i).map(|i| &i.note),
                    }?;
                    let msg = agenda::open(note);
                    place.focus = None;
                    place.card = false;
                    return Some(self.update(msg));
                }
                if place.focus.is_none() {
                    place.step_focus(&targets, true);
                }
                place.card = place.focus.is_some();
            }
            _ => return None,
        }
        Some(Task::none())
    }

    /// The files the agenda shows in this folder; `None` for all.
    fn agenda_files(&self) -> Option<&[String]> {
        self.state.agenda_files(self.root.as_deref()?)
    }

    /// Shows only `files` in the agenda (`None`: all), and remembers it.
    /// Orders the sidebar and remembers it for this folder (S18 R1).
    fn sort_files(&mut self, sort: tree::Sort) {
        let Some(root) = self.root.clone() else {
            return;
        };
        self.state.set_file_sort(&root, sort);
        if let Some(path) = &self.state_path
            && let Err(e) = self.state.save(path)
        {
            self.say(format!("Couldn't remember the file order: {e}"));
        }
    }

    /// The open file's full path, for what's remembered per file.
    fn open_file_path(&self) -> Option<PathBuf> {
        Some(self.root.as_ref()?.join(&self.file.as_ref()?.path))
    }

    /// The open file's heading list order.
    fn heading_sort(&self) -> crate::headings::Sort {
        self.open_file_path()
            .map_or_else(Default::default, |p| self.state.heading_sort(&p))
    }

    /// Orders the open file's heading list, remembered per file (S21 R1).
    fn sort_headings(&mut self, sort: crate::headings::Sort) {
        let Some(file) = self.open_file_path() else {
            return;
        };
        self.state.set_heading_sort(&file, sort);
        self.save_app_state();
    }

    /// How the file list, the heading list and the search results are
    /// ordered, filtered and folded (S18, S21).
    fn list_message(&mut self, message: Message) {
        match message {
            Message::SortFiles(sort) => self.sort_files(sort),
            Message::ExpandFiles(on) => self.files_expanded = on,
            Message::ToggleFolder(path) => {
                if !self.collapsed_folders.remove(&path) {
                    self.collapsed_folders.insert(path);
                }
            }
            Message::ToggleFold(i) => {
                if let Some(f) = &mut self.file
                    && !f.folded.remove(&i)
                {
                    f.folded.insert(i);
                }
            }
            Message::SortHeadings(sort) => self.sort_headings(sort),
            Message::SortSearch(sort) => self.arranging.search_sort = sort,
            Message::FilterHeadings(None) => self.arranging.filter.clear(),
            Message::FilterHeadings(Some(s)) if !self.arranging.filter.remove(&s) => {
                self.arranging.filter.insert(s);
            }
            _ => {}
        }
    }

    /// Whether the heading list is flat (sorted or filtered), where
    /// dragging to nest doesn't apply (S21 R5).
    fn headings_flat(&self) -> bool {
        crate::headings::flat(self.heading_sort(), &self.arranging.filter)
    }

    fn choose_agenda_files(&mut self, files: Option<Vec<String>>) {
        let Some(root) = self.root.clone() else {
            return;
        };
        self.state.set_agenda_files(&root, files);
        if let Some(path) = &self.state_path
            && let Err(e) = self.state.save(path)
        {
            self.say(format!("Couldn't remember the agenda's files: {e}"));
        }
        self.filter_agenda();
    }

    /// The agenda with only the chosen files.
    fn filter_agenda(&mut self) {
        self.agenda_shown = self.agenda.as_ref().map(|a| match self.agenda_files() {
            None => Arc::clone(a),
            Some(chosen) => Arc::new(a.only(|p| chosen.iter().any(|c| c == p))),
        });
    }

    /// The "New file" form's messages.
    fn on_new_file(&mut self, message: NewFileMsg) -> Task<Message> {
        match message {
            NewFileMsg::Open => {
                self.sidebar = true;
                self.new_file = Some(NewFile::default());
                return iced::widget::operation::focus(newfile::NAME);
            }
            NewFileMsg::Name(name) => {
                if let Some(f) = &mut self.new_file {
                    f.name = name;
                }
            }
            NewFileMsg::Title(title) => {
                if let Some(f) = &mut self.new_file {
                    f.title = title;
                }
            }
            NewFileMsg::Create => {
                let Some(f) = &self.new_file else {
                    return Task::none();
                };
                match f.target(&self.files) {
                    Ok(file) => {
                        let text = blossom_vault::ops::new_file_text(&f.title);
                        self.awaiting = Awaiting::NewFile;
                        self.run(Op::CreateFile { file, text });
                    }
                    Err(why) => self.say(why),
                }
            }
            NewFileMsg::Cancel => self.new_file = None,
        }
        Task::none()
    }

    /// The top bar's search field changed: show the search screen for it.
    fn search_typed(&mut self, input: String) {
        self.view = View::Search;
        self.search_query = input.clone();
        self.search_input = input;
        self.send_search();
    }

    /// Enter, an earlier search, or changing the shown one (S24 R6, R7).
    fn search_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SubmitSearch => self.submit_search(),
            Message::RunSearch(q) => {
                self.search_typed(q);
                self.submit_search();
            }
            Message::EditQuery => {
                self.search_input = self.search_query.clone();
                return iced::widget::operation::focus(search::INPUT);
            }
            _ => {}
        }
        Task::none()
    }

    /// Enter in the search field: the search is remembered and the field
    /// cleared; the results and the header keep the query (S24 R6, R7).
    fn submit_search(&mut self) {
        self.view = View::Search;
        if self.search_input.trim().is_empty() {
            return;
        }
        if self.state.remember_search(&self.search_input) {
            self.save_app_state();
        }
        self.search_input.clear();
    }

    /// Writes `state.toml`, if there is one.
    fn save_app_state(&mut self) {
        if let Some(path) = &self.state_path
            && let Err(e) = self.state.save(path)
        {
            self.say(format!("Couldn't save the app's state: {e}"));
        }
    }

    /// Opens a folder chosen in the app, and remembers it for next time.
    fn open_chosen(&mut self, root: PathBuf) {
        self.remember_vault(&root);
        self.open_folder(root);
    }

    /// Writes a folder opened from the GUI to the config as `vault`, so the
    /// next launch opens it.
    fn remember_vault(&mut self, root: &Path) {
        let Some(path) = &self.config_path else {
            return;
        };
        let value = config::contract(root);
        if self.config.vault.as_deref() == Some(value.as_str()) {
            return;
        }
        match edit::apply(path, &[edit::Change::set(None, "vault", value.as_str())]) {
            // Known now, so the watcher's reload doesn't open it a second time.
            Ok(()) => self.config.vault = Some(value),
            Err(e) => self.say(format!("Couldn't remember the folder: {e}")),
        }
    }

    /// Applies `config.toml` after it changed on disk (a hand edit, or the
    /// app's own write, which changes nothing here). Appearance applies at
    /// once; a new `vault` is opened; other changes reopen the vault with
    /// them, keeping the open file. A file that doesn't parse is reported and
    /// the settings in use stay.
    fn reload_config(&mut self) {
        let Some(path) = &self.config_path else {
            return;
        };
        let config = match Config::load(path) {
            Ok(c) => c,
            Err(e) => {
                self.say(config_problem(&e));
                return;
            }
        };
        if config == self.config {
            return;
        }
        let (settings, mut problems) = Settings::from_all(&config);
        self.settings = settings;
        if let Err(e) = config.templates() {
            problems.push(format!("{e}; using the built-in capture templates"));
        }
        if !problems.is_empty() {
            self.say(config_problem(&problems.join("; ")));
        }
        let template = OpenVault {
            index_dir: self.template.index_dir.clone(),
            data_dir: self.template.data_dir.clone(),
            ..OpenVault::new(PathBuf::new(), &config)
        };
        let new_vault = config.vault != self.config.vault;
        self.config = config;
        let changed = template != self.template;
        self.template = template;
        let root = match (&self.config.vault, &self.root) {
            (Some(v), _) if new_vault => Some(config::expand(v)),
            (_, Some(root)) if changed => Some(root.clone()),
            _ => None,
        };
        if let Some(root) = root {
            if self.root.as_ref() == Some(&root) {
                let file = self.file.as_ref().map(|f| (f.path.clone(), f.selected));
                let message = self.log.last_text().map_or_else(
                    || "Applied the changes to config.toml.".to_string(),
                    String::from,
                );
                self.restarted = Some((file, message));
            }
            self.open_folder(root);
        }
    }

    /// The worker, system theme changes, keys and close requests.
    pub fn subscription(app: &Self) -> Subscription<Message> {
        Subscription::batch([
            worker::subscription(app.worker_runs).map(Message::Worker),
            iced::system::theme_changes().map(Message::Mode),
            match &app.config_path {
                Some(path) => watch_config(path.clone()),
                None => Subscription::none(),
            },
            keyboard::listen().map(Message::Key),
            window::close_requests().map(|_| Message::CloseRequested),
            iced::event::listen_with(|event, _status, _window| match event {
                iced::Event::Window(window::Event::FileDropped(path)) => {
                    Some(Message::Dropped(path))
                }
                iced::Event::Window(
                    window::Event::Resized(size) | window::Event::Opened { size, .. },
                ) => Some(Message::WindowSize(size)),
                iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                    Some(Message::Pointer(Pointer::Pressed))
                }
                iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    Some(Message::Pointer(Pointer::Released))
                }
                iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                    Some(Message::Pointer(Pointer::RightPressed))
                }
                _ => None,
            }),
            log::minute_ticker().map(|()| Message::Clock),
            if app
                .capture
                .as_ref()
                .and_then(|c| c.summary.as_ref())
                .is_some_and(|s| s.failed.is_none())
                || app
                    .asked
                    .as_ref()
                    .is_some_and(|a| matches!(a.state, crate::answers::State::Writing))
            {
                log::ticker().map(|()| Message::SummaryTick)
            } else {
                Subscription::none()
            },
            if app.log.fading(Instant::now()) {
                log::ticker().map(|()| Message::Tick)
            } else {
                Subscription::none()
            },
            // Moves only while they matter: a drag, a resize, or the pointer
            // over a list (where a right-click opens a menu at it).
            if app.drag.is_some()
                || app.log_resize.is_some()
                || app.hover_heading.is_some()
                || app.hover_file.is_some()
            {
                iced::event::listen_with(|event, _status, _window| match event {
                    iced::Event::Mouse(mouse::Event::CursorMoved { position }) => {
                        Some(Message::Pointer(Pointer::Moved(position)))
                    }
                    _ => None,
                })
            } else {
                Subscription::none()
            },
        ])
    }

    /// Applies a message, then asks the worker for any image the read view
    /// shows that isn't loaded yet.
    pub fn update(&mut self, message: Message) -> Task<Message> {
        // Kills in a row add up; anything else in the editor ends the run.
        if matches!(
            message,
            Message::EditorAction(_) | Message::EditorCommand(_)
        ) && !matches!(message, Message::EditorCommand(Command::Kill(_)))
        {
            self.kill_ring.append = false;
        }
        let task = self.update_inner(message);
        self.request_pictures();
        Task::batch([task, self.cjk_font()])
    }

    fn request_pictures(&mut self) {
        let (Some(f), Some(w)) = (&mut self.file, &self.worker) else {
            return;
        };
        for path in read::image_paths(&f.blocks) {
            if !f.pictures.contains_key(&path) {
                f.pictures.insert(path.clone(), Picture::Loading);
                w.send(Request::LoadImage {
                    file: f.path.clone(),
                    path,
                });
            }
        }
    }

    fn update_inner(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Worker(event) => return self.on_worker(event),
            Message::Mode(mode) => self.system = mode,
            Message::Setting(m) => return self.on_setting(m),
            Message::ToggleSidebar => self.sidebar = !self.sidebar,
            Message::NewFile(m) => return self.on_new_file(m),
            Message::VaultInput(s) => {
                self.vault_input = s;
                self.vault_exists = typed_folder_exists(&self.vault_input);
            }
            Message::ConfigChanged => self.reload_config(),
            Message::OpenTyped => match create_folder(&self.vault_input) {
                Ok(Some(root)) => self.open_chosen(root),
                Ok(None) => {}
                Err(e) => self.say(e),
            },
            Message::PickFolder => return pick_folder(),
            Message::Picked(Some(root)) => self.open_chosen(root),
            Message::Picked(None) | Message::Tick => {}
            Message::Clock => self.new_day(chrono::Local::now().date_naive()),
            m @ (Message::SortFiles(_)
            | Message::ExpandFiles(_)
            | Message::ToggleFolder(_)
            | Message::ToggleFold(_)
            | Message::SortHeadings(_)
            | Message::SortSearch(_)
            | Message::FilterHeadings(_)) => self.list_message(m),
            Message::SelectFile(path) => {
                self.view = View::Files;
                self.select_file(path);
            }
            Message::Select(sel) => {
                if let Some(f) = &mut self.file {
                    f.editor = None;
                    f.selected = sel;
                    f.picked = None;
                    f.refresh_blocks();
                    f.fill_inputs();
                }
            }
            Message::Link(target) => self.follow_link(&target),
            Message::ToggleCheckbox(offset) => {
                let base = self.file.as_ref().and_then(OpenFile::blocks_base);
                if let Some(base) = base {
                    self.edit_doc(|d| d.toggle_checkbox(base + offset));
                }
            }
            Message::StartEditing => return self.start_editing(),
            Message::EditorCommand(c) if self.capture.is_some() => return self.capture_command(c),
            Message::StopEditing | Message::EditorCommand(Command::Done | Command::Save) => {
                self.stop_editing();
            }
            Message::EditorAction(action) => self.editor_action(action),
            Message::EditorCommand(Command::Enter) => self.enter(),
            Message::EditorCommand(Command::Indent(deeper)) => self.indent(deeper),
            Message::EditorCommand(c @ (Command::Kill(_) | Command::Yank)) => self.kill_or_yank(c),
            Message::EditorCommand(Command::Paste) => return paste(),
            Message::EditorCommand(Command::Undo) | Message::Undo => self.undo(false),
            Message::EditorCommand(Command::Redo) | Message::Redo => self.undo(true),
            Message::SetKeyword(k) => {
                let now = chrono::Local::now().naive_local();
                let k = (k != NONE).then_some(k);
                self.edit_heading(|d, i| d.change_keyword(i, k.as_deref(), now));
            }
            Message::SetPriority(p) => {
                let p = (p != NONE).then_some(p);
                self.edit_heading(|d, i| d.set_priority(i, p.as_deref()));
            }
            m @ (Message::Input(..)
            | Message::Apply(_)
            | Message::TagRemove(_)
            | Message::TagPick(_)
            | Message::Picker(_)) => return self.on_meta(m),
            m @ (Message::WindowSize(_)
            | Message::MenuChoose(_)
            | Message::MenuHover(_)
            | Message::HeadingAction(..)
            | Message::FileAction(..)
            | Message::RenameInput(_)
            | Message::RenameSubmit) => return self.on_menu(m),
            Message::KeepMine => self.keep_mine(),
            Message::UseDisk => self.use_disk(),
            Message::Key(event) => return self.on_key(&event),
            Message::CloseRequested => return self.close(),
            m @ (Message::ToggleLog
            | Message::LogAction(_)
            | Message::CopyLog
            | Message::ClearLog
            | Message::SaveLog
            | Message::LogFilter(_)
            | Message::LogResize
            | Message::LogSaved(_)) => return self.on_log(m),
            other => return self.update_ops(other),
        }
        Task::none()
    }

    /// The agenda, capture, refile and archive messages, and the screenshot
    /// ([`App::update`] handles the rest).
    fn update_ops(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ShowAgenda => {
                self.view = View::Agenda;
                self.agenda_place.anchor = self.today;
                self.send_agenda();
                return self.agenda_to_work_hours();
            }
            Message::Agenda(m) => return self.on_agenda(&m),
            Message::Format(f) => return self.format(f),
            Message::CodeBlock(lang) => return self.code_block(lang),
            Message::HeadingLevel(l) => return self.heading_level(l),
            Message::CloseSearch => self.view = View::Files,
            Message::ShowSearch => {
                self.view = View::Search;
                self.send_search();
                return iced::widget::operation::focus(search::INPUT);
            }
            Message::SearchInput(s) => self.search_typed(s),
            m @ (Message::SubmitSearch | Message::RunSearch(_) | Message::EditQuery) => {
                return self.search_message(m);
            }
            Message::SearchMeaning(on) => {
                self.search_meaning = on;
                self.send_search();
                return iced::widget::operation::focus(search::INPUT);
            }
            Message::Summarised(id, r) => self.summarised(id, &r),
            m @ (Message::Answer
            | Message::AnswerStop
            | Message::AnswerDownload
            | Message::AnswerSettings
            | Message::Answered(..)) => return self.on_answer(m),
            Message::SummaryTick => {}
            Message::DownloadModel => self.send(Request::DownloadModel),
            Message::CancelDownload => self.send(Request::CancelDownload),
            Message::RetryMeaning => self.send(Request::RetryMeaning),
            Message::OpenHeading(path, index) => self.open_at(path, Selected::Heading(index)),
            Message::OpenIntro(path) => self.open_at(path, Selected::Intro),
            Message::Run(op) => self.run(op),
            Message::UndoOp => {
                if let Some(changes) = self.log.take_undo()
                    && let Some(w) = &self.worker
                {
                    w.send(Request::Restore(changes));
                }
            }
            Message::OpenCapture => return self.open_capture(),
            m @ (Message::CaptureTemplate(_)
            | Message::CaptureFile(_)
            | Message::CaptureUnder(_)
            | Message::CaptureUnderText(_)
            | Message::CaptureAnswer(..)) => self.capture_header(m),
            Message::CaptureSave => self.save_capture(),
            Message::CaptureCancel => return self.cancel_capture(true),
            Message::StartRefile => return self.start_refile(),
            Message::RefileFilter(f) => {
                if let Some(r) = &mut self.refile {
                    r.filter = f;
                }
            }
            Message::RefilePick(i) => {
                if let Some(r) = self.refile.take()
                    && let Some(t) = r.targets.as_ref().and_then(|all| all.get(i))
                {
                    self.run(Op::Refile {
                        heading: r.heading,
                        file: t.path.clone(),
                        under: t.heading.clone(),
                    });
                }
            }
            Message::RefileCancel => self.refile = None,
            m @ (Message::HoverHeading(..) | Message::HoverPart(..)) => self.hover_row(&m),
            Message::HoverFile(path, inside) => drag::hover(&mut self.hover_file, path, inside),
            Message::Pointer(p) => self.on_pointer(p),
            Message::Archive => {
                if let Some(h) = self.selected_ref() {
                    self.run(Op::Archive(h));
                }
            }
            m @ (Message::ScriptStep | Message::ScriptShot(..) | Message::Shot(_)) => {
                return self.on_script(m);
            }
            other => return self.update_files(other),
        }
        Task::none()
    }

    /// Images, paste, drop and diagram messages.
    fn update_files(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ImageAction(path) => self.image_action(path),
            Message::Pasted(Some(bytes)) => {
                if let Some(f) = self.file.as_ref().filter(|f| f.doc.is_some() && !f.missing)
                    && let Some(w) = &self.worker
                {
                    let name = chrono::Local::now()
                        .format("pasted-%Y%m%d-%H%M%S.png")
                        .to_string();
                    w.send(Request::Attach {
                        file: f.path.clone(),
                        name,
                        bytes,
                    });
                }
            }
            Message::Pasted(None) => {
                if self.capture.is_some() || self.file.as_ref().is_some_and(|f| f.editor.is_some())
                {
                    return iced::clipboard::read().map(Message::PasteText);
                }
            }
            Message::PasteText(Some(t)) => {
                self.editor_action(Action::Edit(Edit::Paste(Arc::new(t))));
            }
            m @ (Message::Dropped(_)
            | Message::DropChoose(_)
            | Message::DropCancel
            | Message::ImportPick
            | Message::Import(_)) => return self.import_message(m),
            Message::NewDiagram => {
                if let Some(f) = self.file.as_ref().filter(|f| f.doc.is_some() && !f.missing) {
                    self.diagram = Some(DiagramEditor::new(
                        f.path.clone(),
                        None,
                        None,
                        crate::excalidraw::Scene::new(),
                    ));
                    self.awaiting = Awaiting::Nothing;
                }
            }
            Message::Diagram(edit) => {
                if let Some(d) = &mut self.diagram {
                    let closed = d.text.is_none();
                    d.update(edit);
                    // The text box takes the keys as soon as it opens.
                    if closed && d.text.is_some() {
                        return iced::widget::operation::focus(draw::TEXT_BOX);
                    }
                }
            }
            Message::DiagramSave => {
                if let Some(d) = &self.diagram
                    && let Some(w) = &self.worker
                {
                    w.send(Request::SaveDiagram {
                        file: d.file.clone(),
                        path: d.link.clone(),
                        base: d.base,
                        source: Arc::new(d.scene.to_json()),
                        svg: Arc::new(crate::excalidraw::to_svg(&d.scene)),
                    });
                    self.awaiting = Awaiting::Diagram;
                }
            }
            Message::DiagramCancel => {
                if let Some(d) = &mut self.diagram
                    && d.changed()
                    && !d.discard_warned
                {
                    d.discard_warned = true;
                    self.say("The diagram has unsaved changes: Cancel again to discard them");
                } else {
                    self.diagram = None;
                    self.awaiting = Awaiting::Nothing;
                }
            }
            other => return self.note_message(other),
        }
        Task::none()
    }

    fn open_folder(&mut self, root: PathBuf) {
        self.vault_input = root.display().to_string();
        let open = OpenVault {
            root,
            ..self.template.clone()
        };
        if self.worker.is_none() {
            self.pending = Some(open);
        } else if self.disk.values().any(DiskState::dirty) {
            // Unsaved edits are written (and merged, if another program
            // changed the file) before the old vault goes.
            self.opening = Some(open);
            self.flush();
        } else {
            self.send(Request::Open(open));
        }
    }

    /// Asks the worker to write every waiting save.
    fn flush(&mut self) {
        if let Some(w) = &self.worker {
            self.flushes += 1;
            w.send(Request::Flush);
        }
    }

    /// Sends a save; while closing or switching vaults, flushes it at once,
    /// so it is written before the app exits or the vault closes.
    fn send_save(&mut self, request: Request) {
        if self.worker_failed {
            if let Request::Save { path, .. } = &request
                && let Some(problem) = self.write_direct(path)
            {
                self.say(problem);
            }
            return;
        }
        self.send(request);
        if self.closing || self.opening.is_some() {
            self.flush();
        }
    }

    /// Writes `path`'s unsaved text without the worker, with the stale-write
    /// guard. When the file changed on disk (or conflicts), the text goes to
    /// `path.unsaved-YYYYMMDD-HHMMSS` beside it instead. Says what went wrong.
    fn write_direct(&mut self, path: &str) -> Option<String> {
        let root = self.root.clone()?;
        let ds = self.disk.get_mut(path).filter(|d| d.dirty())?;
        let vault = match blossom_vault::Vault::open(
            &root,
            self.template.keywords.clone(),
            &self.template.ignore,
        ) {
            Ok(v) => v,
            Err(e) => return Some(format!("Couldn't save {path}: {e}")),
        };
        if ds.conflict.is_none()
            && let Ok(rev) = vault.write(path, &ds.latest, ds.base)
        {
            ds.base = Some(rev);
            ds.base_text = Arc::clone(&ds.latest);
            return None;
        }
        let copy = format!(
            "{path}.unsaved-{}",
            chrono::Local::now().format("%Y%m%d-%H%M%S")
        );
        Some(match vault.write(&copy, &ds.latest, None) {
            Ok(_) => format!("{path} changed on disk; your unsaved text is in {copy}"),
            Err(e) => format!("Couldn't save {path}: {e}"),
        })
    }

    /// The worker stopped on an internal error: writes the unsaved edits
    /// directly, then starts a new worker (at most [`WORKER_RESTARTS`]
    /// times; after that edits keep being written directly).
    fn on_worker_stopped(&mut self, why: &str) -> Task<Message> {
        self.worker = None;
        // The file being prepared isn't tried again: it may be what
        // stopped the worker.
        if let Some(source) = self.imports.preparing.take() {
            self.say(format!("Couldn't import {}", source.display()));
        }
        self.flushes = 0;
        let paths: Vec<String> = self.disk.keys().cloned().collect();
        let problems: Vec<String> = paths.iter().filter_map(|p| self.write_direct(p)).collect();
        let saved = if problems.is_empty() {
            "unsaved edits were written".to_string()
        } else {
            problems.join("; ")
        };
        if self.closing {
            return iced::exit();
        }
        if self.worker_runs < WORKER_RESTARTS {
            self.worker_runs += 1;
            let root = self
                .opening
                .take()
                .map(|o| o.root)
                .or_else(|| self.root.clone());
            if let Some(root) = root {
                self.pending = Some(OpenVault {
                    root,
                    ..self.template.clone()
                });
            }
            let file = self.file.as_ref().map(|f| (f.path.clone(), f.selected));
            let message =
                format!("Blossom's background worker stopped ({why}) and was restarted; {saved}");
            self.say(message.clone());
            self.restarted = Some((file, message));
        } else {
            self.worker_failed = true;
            self.opening = None;
            self.say(format!(
                "Blossom's background worker keeps stopping ({why}); {saved}. Edits are now saved directly; please restart Blossom"
            ));
        }
        Task::none()
    }

    fn select_file(&mut self, path: String) {
        if self.file.as_ref().is_some_and(|f| f.path == path) {
            return;
        }
        self.choose_start = false;
        if let Some(root) = &self.root
            && self.state.set_last_file(root, &path)
            && let Some(state_path) = &self.state_path
            && let Err(e) = self.state.save(state_path)
        {
            eprintln!("blossom: {e}");
        }
        if let Some(w) = &self.worker {
            w.send(Request::Load(path.clone()));
        }
        self.file = Some(OpenFile::loading(path));
    }

    /// A vault is open: everything shown for the old one goes; after a
    /// worker restart, the file that was open comes back.
    fn on_opened(&mut self, root: PathBuf) {
        self.agenda = None;
        self.agenda_shown = None;
        if self.view == View::Agenda {
            self.send_agenda();
        }
        self.search = None;
        self.meaning = None;
        if self.view == View::Search {
            self.send_search();
        }
        self.vault_input = root.display().to_string();
        self.root = Some(root);
        self.file = None;
        self.disk.clear();
        self.collapsed_folders.clear();
        self.log.clear_line();
        if let Some((file, message)) = self.restarted.take() {
            self.say(message);
            if let Some((path, sel)) = file {
                self.pending_heading = Some((path.clone(), sel));
                self.select_file(path);
            }
        }
        // Not after a restart, which brought its own file back.
        self.choose_start = self.file.is_none();
    }

    fn on_worker(&mut self, event: Event) -> Task<Message> {
        match event {
            Event::Ready(handle) => {
                if let Some(open) = self.pending.take() {
                    handle.send(Request::Open(open));
                }
                crate::quit::set_worker(&handle);
                self.worker = Some(handle);
            }
            Event::Opened(root) => self.on_opened(root),
            Event::Tags(tags) => self.tags = tags,
            Event::Files(files) => {
                self.files = files;
                // A walkthrough starts once the folder's files are listed.
                if let Some(s) = &mut self.script
                    && !s.started
                {
                    s.started = true;
                    return script_after(Duration::from_millis(400));
                }
                if std::mem::take(&mut self.choose_start)
                    && self.shot.is_none()
                    && self.file.is_none()
                    && let Some(root) = &self.root
                    && let Some(path) = state::start_file(
                        self.state.last_file(root),
                        &self.config.inbox(),
                        &self.files,
                    )
                {
                    self.select_file(path);
                }
                if let Some(plan) = &self.shot
                    && self.file.is_none()
                    && let Some(path) = plan
                        .file
                        .clone()
                        .or_else(|| self.files.first().map(|f| f.path.clone()))
                {
                    self.select_file(path);
                }
            }
            Event::Document(path, doc, rev) => {
                let was_loading = self
                    .file
                    .as_ref()
                    .is_some_and(|f| f.path == path && f.doc.is_none());
                self.saw(&path, &doc, Some(rev));
                self.on_disk(path.clone(), Some((doc, rev)));
                self.select_pending(&path);
                if was_loading
                    && self.view == View::Files
                    && let Some(plan) = self.shot.clone()
                {
                    return self.shoot(&plan);
                }
            }
            Event::Missing(path) => self.on_disk(path, None),
            Event::Saved {
                path,
                text,
                revision,
            } => self.on_saved(&path, text, revision),
            Event::Stale { path, disk } => self.on_disk(path, disk),
            Event::Flushed => {
                self.flushes = self.flushes.saturating_sub(1);
                if self.flushes == 0 {
                    if let Some(open) = self.opening.take() {
                        self.send(Request::Open(open));
                    }
                    if self.closing {
                        return iced::exit();
                    }
                }
            }
            Event::Agenda(_)
            | Event::Search(_)
            | Event::Meaning(_)
            | Event::Log(..)
            | Event::Targets(_)
            | Event::Done(_)
            | Event::Restored(_)
            | Event::Prepared { .. }
            | Event::ImportFailed(_)
            | Event::AlreadyImported { .. } => {
                return self.on_op_event(event);
            }
            Event::Image { .. }
            | Event::Attached { .. }
            | Event::Diagram { .. }
            | Event::DiagramSaved { .. } => return self.on_file_event(event),
            Event::Error(e) => self.on_error(e),
            Event::Stopped(why) => return self.on_worker_stopped(&why),
        }
        Task::none()
    }

    /// Worker events about the agenda and operations.
    fn on_op_event(&mut self, event: Event) -> Task<Message> {
        match event {
            Event::Agenda(a) => {
                let first = self.agenda.is_none();
                self.agenda = Some(a);
                self.filter_agenda();
                if first && self.view == View::Agenda {
                    // The hour grid exists from now on: open it on the
                    // working hours.
                    let scroll = self.agenda_to_work_hours();
                    if let Some(plan) = self.shot.clone() {
                        return scroll.chain(self.shoot(&plan));
                    }
                    return scroll;
                }
            }
            Event::Log(kind, text) => {
                self.log.push(kind, text, Instant::now());
                self.refresh_log();
            }
            Event::Meaning(status) => {
                self.log_meaning(&status);
                let first = self.meaning.is_none();
                let waiting = matches!(
                    status,
                    meaning::Status::NeedsDownload { .. } | meaning::Status::Failed(_)
                );
                self.meaning = Some(status);
                if first
                    && waiting
                    && self.view == View::Search
                    && let Some(plan) = self.shot.clone()
                {
                    return self.shoot(&plan);
                }
            }
            Event::Search(r) => {
                if r.query == self.search_query.trim() && r.meaning == self.search_meaning {
                    // By meaning, early answers may be empty while it reads.
                    let first = self.search.is_none()
                        || (r.meaning
                            && self.search.as_ref().is_some_and(|s| s.notes.is_empty())
                            && !r.notes.is_empty());
                    self.search = Some(r);
                    if first
                        && self.view == View::Search
                        && let Some(plan) = self.shot.clone()
                    {
                        return self.shoot(&plan);
                    }
                }
            }
            Event::Targets(t) => {
                self.listed(t);
            }
            Event::Done(out) => {
                let mut task = Task::none();
                if self.awaiting == Awaiting::Capture {
                    self.awaiting = Awaiting::Nothing;
                    // The next file waiting to be imported (S20 R8), after
                    // any capture (S25 R3).
                    if self.capture.take().is_some() {
                        task = self.next_import();
                    }
                }
                if self.awaiting == Awaiting::NewFile {
                    self.awaiting = Awaiting::Nothing;
                    self.new_file = None;
                    self.view = View::Files;
                    self.select_file(out.path.clone());
                }
                if self.follow_rename.take().is_some_and(|to| to == out.path) {
                    self.select_file(out.path.clone());
                }
                self.log
                    .say_undo(out.message.clone(), out.changes.clone(), Instant::now());
                self.refresh_log();
                return task;
            }
            Event::Restored(msg) => self.done(msg),
            Event::Prepared { file, prepared } => {
                // An open capture keeps what's typed; this one waits (S25 R2).
                self.imports.preparing = None;
                self.imports.ready.push_back((file, prepared));
                return self.next_import();
            }
            Event::AlreadyImported {
                name,
                path,
                heading,
            } => {
                self.imports.preparing = None;
                self.say(format!("{name} was imported before; here is its note"));
                self.open_at(path, Selected::Heading(heading));
                return self.next_import();
            }
            Event::ImportFailed(e) => {
                // A file that couldn't be imported doesn't hold up the rest.
                self.imports.preparing = None;
                self.say(e);
                return self.next_import();
            }
            _ => {}
        }
        Task::none()
    }

    /// Worker events about images, attachments and diagrams.
    fn on_file_event(&mut self, event: Event) -> Task<Message> {
        let mut shot_task = None;
        match event {
            Event::Image { file, path, data } => {
                if let Some(f) = self.file.as_mut().filter(|f| f.path == file) {
                    let picture = match data {
                        None => Picture::Missing,
                        Some(bytes) if is_svg(&path) => {
                            Picture::Svg(iced::widget::svg::Handle::from_memory((*bytes).clone()))
                        }
                        Some(bytes) => Picture::Raster(iced::widget::image::Handle::from_bytes(
                            (*bytes).clone(),
                        )),
                    };
                    f.pictures.insert(path, picture);
                }
            }
            Event::Attached { file, link } => {
                if self.awaiting == Awaiting::Diagram {
                    self.awaiting = Awaiting::Nothing;
                    self.diagram = None;
                }
                self.insert_link(&file, &link);
            }
            Event::Diagram {
                file,
                path,
                scene,
                base,
            } => {
                if self.shot.as_ref().is_some_and(|p| p.diagram.is_some()) {
                    shot_task = Some(capture());
                }
                self.diagram = Some(DiagramEditor::new(file, Some(path), base, *scene));
                self.awaiting = Awaiting::Nothing;
            }
            Event::DiagramSaved { file, path } => {
                self.diagram = None;
                self.awaiting = Awaiting::Nothing;
                if let Some(f) = self.file.as_mut().filter(|f| f.path == file) {
                    f.pictures.remove(&path);
                }
                self.done(format!("Saved {path}"));
            }
            _ => {}
        }
        shot_task.unwrap_or_else(Task::none)
    }

    /// Links an attachment of `file`: at the editor's cursor, else at the
    /// end of the selected heading (or the top of the file).
    fn insert_link(&mut self, file: &str, link: &str) {
        let text = format!("[[file:{link}]]");
        let Some(f) = self.file.as_ref().filter(|f| f.path == file) else {
            self.say(format!("Attached {link} to {file}; it isn't linked yet"));
            return;
        };
        if f.editor.is_some() {
            self.editor_action(Action::Edit(Edit::Paste(Arc::new(text))));
            return;
        }
        let at = match f.selected {
            Selected::Heading(i) => Some(i),
            _ => None,
        };
        self.edit_doc(|d| d.append_line(at, &text).map(drop));
        self.done(format!("Attached {link}"));
    }

    /// An image's button: edit a diagram, open anything else.
    fn image_action(&mut self, path: String) {
        let Some(f) = &self.file else { return };
        if is_svg(&path) {
            if let Some(w) = &self.worker {
                w.send(Request::OpenDiagram {
                    file: f.path.clone(),
                    path,
                });
            }
            return;
        }
        let Some(root) = &self.root else { return };
        let full = blossom_vault::attach::resolve(root, &f.path, &path);
        if let Err(e) = open_externally(&full.to_string_lossy()) {
            self.say(format!("Couldn't open {path}: {e}"));
        }
    }

    /// Sends `request` to the worker, if it is running.
    fn send(&self, request: Request) {
        if let Some(w) = &self.worker {
            w.send(request);
        }
    }

    /// Ask the worker for results for the search field (and to keep them
    /// fresh); results for older input are ignored when they arrive.
    fn send_search(&mut self) {
        let query = self.search_query.trim();
        let meaning = self.search_meaning;
        if self
            .search
            .as_ref()
            .is_some_and(|r| r.query != query || r.meaning != meaning)
        {
            self.search = None;
        }
        if let Some(w) = &self.worker {
            w.send(Request::Search {
                query: query.to_string(),
                meaning,
            });
        }
    }

    /// Selects what [`App::open_at`] asked for, once `path` has loaded.
    fn select_pending(&mut self, path: &str) {
        let Some((p, sel)) = self.pending_heading.take() else {
            return;
        };
        if p != path {
            self.pending_heading = Some((p, sel));
        } else if let Some(f) = self.file.as_mut().filter(|f| f.path == path)
            && f.doc.as_ref().is_some_and(|d| match sel {
                Selected::Heading(i) => i < d.headings().len(),
                _ => true,
            })
        {
            f.selected = sel;
            f.picked = None;
            f.refresh_blocks();
            f.fill_inputs();
        }
    }

    /// Opens heading `sel` of `path`. From the search results the results
    /// stay where they are (S16 R5); from anywhere else the file's
    /// headings come back.
    fn open_at(&mut self, path: String, sel: Selected) {
        if self.view != View::Search {
            self.view = View::Files;
        }
        if let Some(f) = &mut self.file
            && f.path == path
            && f.doc.is_some()
        {
            f.editor = None;
            f.selected = sel;
            f.picked = None;
            f.refresh_blocks();
            f.fill_inputs();
            return;
        }
        self.pending_heading = Some((path.clone(), sel));
        self.select_file(path);
    }

    /// Sends `op` to the worker, unless a file it touches has a save conflict.
    fn run(&mut self, op: Op) {
        let paths: Vec<&str> = match &op {
            Op::Complete(h, _) | Op::Archive(h) => vec![h.path.as_str()],
            Op::Reorder { heading, .. } => vec![heading.path.as_str()],
            Op::Refile { heading, file, .. } => vec![heading.path.as_str(), file.as_str()],
            Op::Capture { file, .. } | Op::CreateFile { file, .. } | Op::TrashFile(file) => {
                vec![file.as_str()]
            }
            Op::RenameFile { from, to } => vec![from.as_str(), to.as_str()],
        };
        if let Some(p) = paths
            .iter()
            .find(|p| self.disk.get(**p).is_some_and(|d| d.conflict.is_some()))
        {
            self.say(format!(
                "{p} has edits that conflict with the disk version; choose a version first"
            ));
            return;
        }
        if let Some(w) = &self.worker {
            w.send(Request::Run(op));
        }
    }

    /// The selected heading of the open file, for refile and archive.
    fn selected_ref(&self) -> Option<HeadingRef> {
        let Selected::Heading(i) = self.file.as_ref()?.selected else {
            return None;
        };
        self.heading_ref(i)
    }

    /// Heading `i` of the open file.
    fn heading_ref(&self, i: usize) -> Option<HeadingRef> {
        let f = self.file.as_ref()?;
        let h = f.doc.as_ref()?.heading(i)?;
        Some(HeadingRef {
            path: f.path.clone(),
            index: i,
            title: h.title.clone(),
        })
    }

    /// Puts `text` on the message line and in the log (S12); its kind is
    /// read from the text.
    fn say(&mut self, text: impl Into<String>) {
        self.log.say(text, Instant::now());
        self.refresh_log();
    }

    /// Logs the turns of search by meaning: a failure, the start and end
    /// of reading headings (S12 R7, R9).
    fn log_meaning(&mut self, status: &meaning::Status) {
        use meaning::Status;
        let before = self.meaning.as_ref();
        match status {
            Status::Failed(why) if before != Some(status) => self.say(why.clone()),
            Status::Embedding { total, .. }
                if !matches!(before, Some(Status::Embedding { .. })) =>
            {
                self.log.push(
                    log::Kind::Info,
                    format!("Reading {total} headings for search by meaning…"),
                    Instant::now(),
                );
                self.refresh_log();
            }
            Status::Ready if matches!(before, Some(Status::Embedding { .. })) => {
                self.done("Search by meaning has read every heading");
            }
            _ => {}
        }
    }

    /// Puts a finished action on the line and in the log.
    fn done(&mut self, text: impl Into<String>) {
        self.log.push(log::Kind::Done, text, Instant::now());
        self.refresh_log();
    }

    /// Rebuilds the log panel's text while it is open, keeping the reader
    /// at the end.
    fn refresh_log(&mut self) {
        if self.log.open {
            self.log_content = text_editor::Content::with_text(&self.log.shown());
            self.log_content
                .perform(Action::Move(text_editor::Motion::DocumentEnd));
        }
    }

    /// The log panel's messages.
    fn on_log(&mut self, m: Message) -> Task<Message> {
        match m {
            Message::ToggleLog => self.toggle_log(),
            Message::LogAction(a) => {
                if !a.is_edit() {
                    self.log_content.perform(a);
                }
            }
            Message::CopyLog => return iced::clipboard::write(self.log.text()),
            Message::CopyText(t) => {
                self.say("Copied the block");
                return iced::clipboard::write(t);
            }
            Message::ClearLog => {
                self.log.clear();
                self.refresh_log();
            }
            Message::SaveLog => return self.save_log(),
            Message::LogFilter(f) => {
                self.log.filter = f;
                self.refresh_log();
            }
            Message::LogResize => self.log_resize = Some((None, self.log.height)),
            Message::LogSaved(r) => match r {
                Ok(Some(path)) => self.say(format!("Saved the log to {}", path.display())),
                Ok(None) => {}
                Err(e) => self.say(format!("Couldn't save the log: {e}")),
            },
            _ => {}
        }
        Task::none()
    }

    fn toggle_log(&mut self) {
        self.log.open = !self.log.open;
        self.refresh_log();
    }

    /// Asks where to save the log, then writes it there (S12 R6).
    fn save_log(&self) -> Task<Message> {
        let text = self.log.text();
        let name = log::file_name(chrono::Local::now().naive_local());
        Task::perform(
            async move {
                let Some(handle) = rfd::AsyncFileDialog::new()
                    .set_file_name(name)
                    .save_file()
                    .await
                else {
                    return Ok(None);
                };
                let path = handle.path().to_path_buf();
                std::fs::write(&path, text)
                    .map(|()| Some(path))
                    .map_err(|e| e.to_string())
            },
            Message::LogSaved,
        )
    }

    /// The button a walkthrough's `click "Label"` presses (S17 R3).
    fn click_message(&self, label: &str) -> Option<Message> {
        use settings_panel::Section;
        let colours = |c| Message::Setting(Setting::Colours(c));
        let mode = |m| Message::Setting(Setting::Mode(m));
        Some(match label.trim_end_matches(['…', '.']) {
            "Capture" => Message::OpenCapture,
            "Save" if self.capture.is_some() => Message::CaptureSave,
            "Save" if self.diagram.is_some() => Message::DiagramSave,
            "Discard" => Message::CaptureCancel,
            "Cancel" if self.diagram.is_some() => Message::DiagramCancel,
            "Cancel" => Message::NewFile(NewFileMsg::Cancel),
            "Edit" => Message::StartEditing,
            "Done" => Message::StopEditing,
            "Archive" => Message::Archive,
            "Move to" => Message::StartRefile,
            "Diagram" => Message::NewDiagram,
            "Undo" if self.diagram.is_some() => Message::Diagram(draw::Edit::Undo),
            "Redo" if self.diagram.is_some() => Message::Diagram(draw::Edit::Redo),
            "Undo" => Message::Undo,
            "Redo" => Message::Redo,
            "Undo (message line)" => Message::UndoOp,
            "Agenda" => Message::ShowAgenda,
            "Search" => Message::ShowSearch,
            "Words" => Message::SearchMeaning(false),
            "Meaning" => Message::SearchMeaning(true),
            "Answer" => Message::Answer,
            "Settings" => Message::Setting(Setting::Open),
            "Close" => Message::Setting(Setting::Close),
            "Appearance" => Message::Setting(Setting::Section(Section::Appearance)),
            "Blossom" => colours(style::Colours::Blossom),
            "Solarized" => colours(style::Colours::Solarized),
            "Gray" => colours(style::Colours::Gray),
            "Light" => mode(style::ModeChoice::Light),
            "Dark" => mode(style::ModeChoice::Dark),
            "Follow system" => mode(style::ModeChoice::System),
            "New file" => Message::NewFile(NewFileMsg::Open),
            "Create" => Message::NewFile(NewFileMsg::Create),
            "Log" => Message::ToggleLog,
            "Delete" if self.diagram.is_some() => Message::Diagram(draw::Edit::Delete),
            other if self.diagram.is_some() => {
                Message::Diagram(draw::Edit::Tool(draw::tool_named(other)?))
            }
            _ => return None,
        })
    }

    /// Plays the walkthrough's next step (S17 R3–R6).
    fn script_step(&mut self) -> Task<Message> {
        let Some(s) = self.script.as_mut() else {
            return Task::none();
        };
        let Some(step) = s.steps.get(s.pos).cloned() else {
            return self.script_done();
        };
        s.pos += 1;
        let settle = || script_after(Duration::from_millis(200));
        let fail = |app: &mut App, why: String| app.script_fail(&why);
        match step {
            Step::Open(file) => {
                s.clicks += 1;
                if !self.files.iter().any(|f| f.path == file) {
                    return fail(self, format!("no file {file} in the sidebar"));
                }
                self.update(Message::SelectFile(file))
                    .chain(script_after(Duration::from_millis(500)))
            }
            Step::Select(title) => {
                s.clicks += 1;
                let index = self
                    .file
                    .as_ref()
                    .and_then(|f| f.doc.as_ref())
                    .and_then(|d| d.headings().iter().position(|h| h.title == title));
                match index {
                    Some(i) => self
                        .update(Message::Select(Selected::Heading(i)))
                        .chain(settle()),
                    None => fail(self, format!("no heading \"{title}\" in the open file")),
                }
            }
            Step::Click(label) => {
                s.clicks += 1;
                match self.click_message(&label) {
                    Some(m) => self.update(m).chain(settle()),
                    None => fail(self, format!("no button \"{label}\" here")),
                }
            }
            Step::Template(name) => {
                s.clicks += 1;
                match self.template.templates.iter().find(|t| t.name == name) {
                    Some(t) => {
                        let label = capture_editor::template_label(t);
                        self.update(Message::CaptureTemplate(label)).chain(settle())
                    }
                    None => fail(self, format!("no capture template \"{name}\"")),
                }
            }
            step @ (Step::Type(_) | Step::Field(..)) => self.script_typing(step),
            Step::Keyword(k) => {
                s.clicks += 1;
                self.update(Message::SetKeyword(k)).chain(settle())
            }
            step @ (Step::MoveTo(_) | Step::Expect(..) | Step::ExpectResult(_)) => {
                self.script_waiting(step)
            }
            Step::Key(spec) => {
                s.keys += 1;
                match script::key(&spec) {
                    Some(k) => self.update(Message::Key(k)).chain(settle()),
                    None => fail(self, format!("unknown key {spec}")),
                }
            }
            step @ (Step::DragHeading(_) | Step::Over(_) | Step::Drop | Step::CanvasDrag(..)) => {
                self.script_drag(step)
            }
            Step::Wait(d) => script_after(d),
            Step::Shot(name) => script_screenshot(name),
            Step::Quit => self.script_done(),
        }
    }

    /// A walkthrough's drags: a heading (pressed, moved over a target,
    /// dropped, S13) or a stroke on the diagram canvas (S15).
    fn script_drag(&mut self, step: Step) -> Task<Message> {
        let settle = || script_after(Duration::from_millis(200));
        let moved = |x, y| Message::Pointer(Pointer::Moved(iced::Point::new(x, y)));
        let heading = |app: &App, title: &str| {
            app.file
                .as_ref()
                .and_then(|f| f.doc.as_ref())
                .and_then(|d| d.headings().iter().position(|h| h.title == title))
        };
        match step {
            Step::DragHeading(title) => {
                let Some(i) = heading(self, &title) else {
                    return self.script_fail(&format!("no heading \"{title}\" in the open file"));
                };
                if let Some(s) = &mut self.script {
                    s.clicks += 1;
                }
                let _ = self.update(Message::HoverHeading(i, true));
                let _ = self.update(Message::Pointer(Pointer::Pressed));
                let _ = self.update(moved(420.0, 200.0));
                let _ = self.update(moved(420.0, 230.0));
                if !self.drag.as_ref().is_some_and(|d| d.active) {
                    return self.script_fail(&format!("\"{title}\" can't be dragged here"));
                }
                settle()
            }
            Step::Over(target) => {
                if self.drag.is_none() {
                    return self.script_fail("nothing is being dragged");
                }
                self.hover_heading = None;
                self.hover_file = None;
                let enter = match target {
                    script::Over::File(file) if self.files.iter().any(|f| f.path == file) => {
                        Message::HoverFile(file, true)
                    }
                    script::Over::Heading(title) => match heading(self, &title) {
                        Some(i) => Message::HoverHeading(i, true),
                        None => {
                            return self
                                .script_fail(&format!("no heading \"{title}\" in the open file"));
                        }
                    },
                    script::Over::File(file) => {
                        return self.script_fail(&format!("no file {file} in the sidebar"));
                    }
                };
                let at = if matches!(enter, Message::HoverFile(..)) {
                    120.0
                } else {
                    420.0
                };
                let _ = self.update(enter);
                let _ = self.update(moved(at, 260.0));
                settle()
            }
            Step::Drop => {
                if self.drag.is_none() {
                    return self.script_fail("nothing is being dragged");
                }
                self.update(Message::Pointer(Pointer::Released))
                    .chain(settle())
            }
            Step::CanvasDrag(from, to) => {
                let Some(d) = &self.diagram else {
                    return self.script_fail("no diagram is open");
                };
                if let Some(s) = &mut self.script {
                    s.clicks += 1;
                }
                let mut task = Task::none();
                for e in draw::gesture(d, from, to) {
                    task = task.chain(self.update(Message::Diagram(e)));
                }
                task.chain(settle())
            }
            _ => Task::none(),
        }
    }

    /// Walkthrough steps and screenshots, and the screenshot hook's shot.
    fn on_script(&mut self, m: Message) -> Task<Message> {
        match m {
            Message::ScriptStep => self.script_step(),
            Message::ScriptShot(name, shot) => self.script_shot(&name, &shot),
            Message::Shot(shot) => {
                if let Some(plan) = &self.shot
                    && let Err(e) =
                        shot::write_png(&plan.out, shot.size.width, shot.size.height, &shot.rgba)
                {
                    eprintln!("blossom: screenshot: {e}");
                }
                // Through the normal close, so the worker saves first.
                self.close()
            }
            _ => Task::none(),
        }
    }

    /// Typing steps: into the open editor, or into a field.
    fn script_typing(&mut self, step: Step) -> Task<Message> {
        let settle = || script_after(Duration::from_millis(200));
        let fail = |app: &mut App, why: String| app.script_fail(&why);
        let Some(s) = self.script.as_mut() else {
            return Task::none();
        };
        match step {
            Step::Type(text) => {
                let in_diagram = self.diagram.as_ref().is_some_and(|d| d.text.is_some());
                let open = in_diagram
                    || self.capture.is_some()
                    || self.file.as_ref().is_some_and(|f| f.editor.is_some());
                if !open {
                    return fail(self, "no editor is open to type in".into());
                }
                #[allow(clippy::cast_possible_truncation)]
                let n = text.chars().count() as u32;
                s.keys += n;
                for c in text.chars() {
                    let edit = if c == '\n' {
                        Edit::Enter
                    } else {
                        Edit::Insert(c)
                    };
                    let _ = self.update(if in_diagram {
                        Message::Diagram(draw::Edit::TextAction(Action::Edit(edit)))
                    } else {
                        Message::EditorAction(Action::Edit(edit))
                    });
                }
                settle()
            }
            Step::Field(name, value) => {
                s.clicks += 1;
                #[allow(clippy::cast_possible_truncation)]
                let n = value.chars().count() as u32 + 1;
                s.keys += n;
                let field = match name.as_str() {
                    "tags" => Some(Field::Tags),
                    "scheduled" => Some(Field::Scheduled),
                    "deadline" => Some(Field::Deadline),
                    _ => None,
                };
                if let Some(f) = field {
                    let _ = self.update(Message::Input(f, value));
                    return self.update(Message::Apply(f)).chain(settle());
                }
                match name.as_str() {
                    "search" => self.update(Message::SearchInput(value)).chain(settle()),
                    "new-file" => self
                        .update(Message::NewFile(NewFileMsg::Name(value)))
                        .chain(settle()),
                    _ => fail(self, format!("no field {name}")),
                }
            }
            _ => Task::none(),
        }
    }

    /// Steps that wait for the app: the Move to… list arriving, a file
    /// holding a text. Each retries for up to 3 s.
    fn script_waiting(&mut self, step: Step) -> Task<Message> {
        let fail = |app: &mut App, why: String| app.script_fail(&why);
        let Some(s) = self.script.as_mut() else {
            return Task::none();
        };
        match step {
            Step::MoveTo(file) => {
                let targets = self.refile.as_ref().and_then(|r| r.targets.clone());
                let Some(targets) = targets else {
                    // The picker's list is still on its way.
                    if s.tries < 30 {
                        s.tries += 1;
                        s.pos -= 1;
                        return script_after(Duration::from_millis(100));
                    }
                    return fail(self, "the Move to… picker isn't open".into());
                };
                s.tries = 0;
                s.clicks += 1;
                match targets
                    .iter()
                    .position(|t| t.path == file && t.heading.is_none())
                {
                    Some(i) => self
                        .update(Message::RefilePick(i))
                        .chain(script_after(Duration::from_millis(400))),
                    None => fail(self, format!("{file} isn't offered in Move to…")),
                }
            }
            Step::Expect(file, text) => {
                let found = self
                    .root
                    .as_ref()
                    .and_then(|r| std::fs::read_to_string(r.join(&file)).ok())
                    .is_some_and(|t| t.contains(&text));
                if found {
                    s.tries = 0;
                    return script_after(Duration::from_millis(50));
                }
                if s.tries < 30 {
                    s.tries += 1;
                    s.pos -= 1;
                    return script_after(Duration::from_millis(100));
                }
                fail(self, format!("{file} doesn't contain \"{text}\""))
            }
            Step::ExpectResult(title) => {
                let found = self
                    .search
                    .as_ref()
                    .is_some_and(|r| r.notes.iter().any(|n| n.record.title == title));
                if found {
                    s.tries = 0;
                    return script_after(Duration::from_millis(50));
                }
                if s.tries < 600 {
                    s.tries += 1;
                    s.pos -= 1;
                    return script_after(Duration::from_millis(100));
                }
                fail(self, format!("\"{title}\" isn't among the results"))
            }
            _ => Task::none(),
        }
    }

    /// The walkthrough went through: say how long it took, then close.
    fn script_done(&mut self) -> Task<Message> {
        if let Some(s) = self.script.take() {
            println!(
                "walkthrough {}: passed in {} clicks and {} key presses",
                s.name, s.clicks, s.keys
            );
        }
        self.close()
    }

    /// A step couldn't be done: say which and why, take a screenshot
    /// named `failed`, then exit with code 1.
    fn script_fail(&mut self, why: &str) -> Task<Message> {
        if let Some(s) = &mut self.script {
            eprintln!("walkthrough {}: step {}: {why}", s.name, s.pos);
            s.steps.truncate(s.pos);
            s.failed = true;
        }
        script_screenshot("failed".into())
    }

    /// Saves a walkthrough screenshot, then goes on (or exits after a
    /// failure).
    fn script_shot(&mut self, name: &str, shot: &window::Screenshot) -> Task<Message> {
        let Some(s) = &self.script else {
            return Task::none();
        };
        let path = s.out.join(format!("{name}.png"));
        let written = std::fs::create_dir_all(&s.out)
            .and_then(|()| shot::write_png(&path, shot.size.width, shot.size.height, &shot.rgba));
        if let Err(e) = written {
            eprintln!("walkthrough {}: screenshot {name}: {e}", s.name);
        }
        if s.failed {
            std::process::exit(1);
        }
        script_after(Duration::from_millis(50))
    }

    /// Opens the menu for what is under the pointer (S19).
    fn open_menu_here(&mut self) {
        let target = match (self.hover_heading, &self.hover_file) {
            (Some(i), _) => menu::Target::Heading(i),
            (None, Some(path)) => menu::Target::File(path.clone()),
            (None, None) => {
                match &mut self.menu {
                    Some(m) if m.fresh => m.fresh = false,
                    menu => *menu = None,
                }
                return;
            }
        };
        let at = self.pointer_at.unwrap_or(iced::Point::new(260.0, 120.0));
        self.open_menu(target, at);
    }

    fn open_menu(&mut self, target: menu::Target, at: iced::Point) {
        if self.capture.is_some() || self.diagram.is_some() {
            return;
        }
        self.drag = None;
        if let menu::Target::Heading(i) = target {
            let _ = self.update_inner(Message::Select(Selected::Heading(i)));
        }
        // Kept inside the window: rows are about 30 px, the menu 200 wide.
        let mut at = at;
        if let Some(size) = self.window_size {
            #[allow(clippy::cast_precision_loss)]
            let height = self.menu_items(&target).len() as f32 * 30.0 + 12.0;
            at.x = at.x.min(size.width - 206.0).max(0.0);
            at.y = at.y.min(size.height - height - 4.0).max(0.0);
        }
        self.menu = Some(ContextMenu {
            target,
            at,
            pick: None,
            hovered: false,
            fresh: false,
        });
    }

    /// A heading's menu.
    fn heading_items(&self, i: usize) -> Vec<menu::Item> {
        use menu::{HeadingAction, Item};
        let doc = self.file.as_ref().and_then(|f| f.doc.as_ref());
        let h = doc.and_then(|d| d.heading(i));
        let done = h
            .and_then(|h| h.keyword.as_deref())
            .is_some_and(|k| doc.is_some_and(|d| d.keywords().is_done(k)));
        let has_keyword = h.is_some_and(|h| h.keyword.is_some());
        let act = |a| Some(Message::HeadingAction(i, a));
        let mut items = vec![
            Item {
                label: "Edit",
                message: act(HeadingAction::Edit),
                danger: false,
                hint: format!("Edit this heading's text ({})", keys::AppKey::Edit.hint()),
            },
            Item {
                label: "Add subheading",
                message: act(HeadingAction::AddInside),
                danger: false,
                hint: "Write a new heading inside this one, after the others there".into(),
            },
            Item {
                label: "Move to…",
                message: act(HeadingAction::Move),
                danger: false,
                hint: "Move it, with everything under it, to another file or heading".into(),
            },
        ];
        if has_keyword {
            items.push(Item {
                label: if done { "Mark not done" } else { "Mark done" },
                message: act(HeadingAction::ToggleDone),
                danger: false,
                hint: if done {
                    "Set it back to the first open keyword".into()
                } else {
                    "Set it to done (repeating items move to their next date)".into()
                },
            });
        }
        items.push(Item {
            label: "Export…",
            message: act(HeadingAction::Export),
            danger: false,
            hint: "Save it, with everything under it, as a PDF or Markdown file".into(),
        });
        items.push(Item {
            label: "Archive",
            message: act(HeadingAction::Archive),
            danger: false,
            hint: "Move it to the archive file (Undo brings it back)".into(),
        });
        items.push(Item {
            label: "Delete",
            message: act(HeadingAction::Delete),
            danger: true,
            hint: "Delete it with everything under it (Undo brings it back)".into(),
        });
        items
    }

    /// The items of a menu for `target`, greyed out with a reason when
    /// they can't be used now (S19 R1, R2, R6).
    fn menu_items(&self, target: &menu::Target) -> Vec<menu::Item> {
        use menu::{FileAction, Item};
        match target {
            menu::Target::Heading(i) => self.heading_items(*i),
            menu::Target::Text => self.text_items(),
            menu::Target::Attachment(path) => self.attachment_items(path),
            menu::Target::Export(i) => Self::export_items(*i),
            menu::Target::File(path) => {
                let busy = self.disk.get(path).and_then(|d| {
                    if d.conflict.is_some() {
                        Some("It has edits that conflict with the disk: choose a version first")
                    } else if d.dirty() {
                        Some("It has edits being saved: try again in a moment")
                    } else {
                        None
                    }
                });
                let act = |a| busy.is_none().then(|| Message::FileAction(path.clone(), a));
                let why = |hint: &str| busy.map_or_else(|| hint.to_string(), String::from);
                vec![
                    Item {
                        label: "Rename…",
                        message: act(FileAction::Rename),
                        danger: false,
                        hint: why("Give the file a new name"),
                    },
                    Item {
                        label: "Move to folder…",
                        message: act(FileAction::MoveToFolder),
                        danger: false,
                        hint: why("Type a folder and name, like projects/garden"),
                    },
                    Item {
                        label: "Show in file manager",
                        message: Some(Message::FileAction(path.clone(), FileAction::Show)),
                        danger: false,
                        hint: "Open the folder that holds it".into(),
                    },
                    Item {
                        label: "Delete",
                        message: act(FileAction::Trash),
                        danger: true,
                        hint: why("Move it to the trash (Undo brings it back)"),
                    },
                ]
            }
        }
    }

    /// Keys for the open menu, and Shift+F10 / the Menu key to open one on
    /// the selected heading (S19 R5).
    fn menu_key(&mut self, key: &Key, modifiers: keyboard::Modifiers) -> Option<Task<Message>> {
        use keyboard::key::Named;
        let Key::Named(named) = key else { return None };
        if *named == Named::Escape && self.renaming.take().is_some() {
            return Some(Task::none());
        }
        if self.menu.is_none() {
            let opens = *named == Named::ContextMenu || (*named == Named::F10 && modifiers.shift());
            let selected = self.file.as_ref().and_then(|f| match f.selected {
                Selected::Heading(i) if f.editor.is_none() => Some(i),
                _ => None,
            });
            if opens && let Some(i) = selected {
                let at = self.pointer_at.unwrap_or(iced::Point::new(260.0, 120.0));
                self.open_menu(menu::Target::Heading(i), at);
                return Some(Task::none());
            }
            return None;
        }
        let items = self.menu_items(&self.menu.as_ref()?.target);
        let m = self.menu.as_mut()?;
        match named {
            Named::ArrowDown | Named::Tab if !modifiers.shift() => {
                m.pick = menu::step(&items, m.pick, true);
            }
            Named::ArrowUp | Named::Tab => m.pick = menu::step(&items, m.pick, false),
            Named::Escape => self.menu = None,
            Named::Enter => {
                let chosen = m
                    .pick
                    .and_then(|i| items.get(i))
                    .and_then(|it| it.message.clone());
                self.menu = None;
                if let Some(msg) = chosen {
                    return Some(self.update_inner(msg));
                }
            }
            _ => return None,
        }
        Some(Task::none())
    }

    /// The menu's and the rename field's messages.
    fn on_menu(&mut self, m: Message) -> Task<Message> {
        match m {
            Message::MenuChoose(msg) => {
                self.menu = None;
                return self.update_inner(*msg);
            }
            Message::WindowSize(size) => self.window_size = Some(size),
            Message::MenuHover(on) => {
                if let Some(menu) = &mut self.menu {
                    menu.hovered = on;
                }
            }
            Message::HeadingAction(i, a) => return self.heading_action(i, a),
            Message::FileAction(path, a) => return self.file_action(path, a),
            Message::RenameInput(s) => {
                if let Some(r) = &mut self.renaming {
                    r.input = s;
                }
            }
            Message::RenameSubmit => {
                let Some(r) = self.renaming.clone() else {
                    return Task::none();
                };
                match r.target(&self.files) {
                    Err(why) => self.say(why),
                    Ok(to) => {
                        self.renaming = None;
                        if self.file.as_ref().is_some_and(|f| f.path == r.from) {
                            self.follow_rename = Some(to.clone());
                        }
                        // The new name keeps the text size and order (S30 R2).
                        self.keep_for(&r.from, &to);
                        self.run(Op::RenameFile { from: r.from, to });
                    }
                }
            }
            _ => {}
        }
        Task::none()
    }

    /// A heading's menu item: the heading is already selected.
    fn heading_action(&mut self, i: usize, a: menu::HeadingAction) -> Task<Message> {
        use menu::HeadingAction;
        let _ = self.update_inner(Message::Select(Selected::Heading(i)));
        match a {
            HeadingAction::Edit => return self.start_editing(),
            HeadingAction::AddInside => return self.add_subheading(i),
            HeadingAction::Move => return self.start_refile(),
            HeadingAction::Export => self.offer_export(i),
            HeadingAction::Archive => {
                if let Some(h) = self.selected_ref() {
                    self.run(Op::Archive(h));
                }
            }
            HeadingAction::ToggleDone => {
                let Some(doc) = self.file.as_ref().and_then(|f| f.doc.clone()) else {
                    return Task::none();
                };
                let kw = doc.keywords();
                let done = doc
                    .heading(i)
                    .and_then(|h| h.keyword.as_deref())
                    .is_some_and(|k| kw.is_done(k));
                let next = kw.all().find(|k| kw.is_done(k) != done).map(String::from);
                if let Some(next) = next {
                    return self.update_inner(Message::SetKeyword(next));
                }
            }
            HeadingAction::Delete => {
                let title = self
                    .file
                    .as_ref()
                    .and_then(|f| f.doc.as_ref())
                    .and_then(|d| d.heading(i))
                    .map_or_else(String::new, |h| h.title.clone());
                self.edit_file_heading(Document::delete_subtree);
                self.say(format!(
                    "Deleted “{title}”; Undo above the note brings it back"
                ));
            }
        }
        Task::none()
    }

    /// A file's menu item.
    fn file_action(&mut self, path: String, a: menu::FileAction) -> Task<Message> {
        use menu::FileAction;
        match a {
            FileAction::Rename | FileAction::MoveToFolder => {
                let stem = path.strip_suffix(".org").unwrap_or(&path).to_string();
                self.renaming = Some(if a == FileAction::Rename {
                    let (folder, name) = stem
                        .rsplit_once('/')
                        .map_or((String::new(), stem.clone()), |(d, n)| {
                            (format!("{d}/"), n.to_string())
                        });
                    Rename {
                        from: path,
                        input: name,
                        folder: Some(folder),
                    }
                } else {
                    Rename {
                        from: path,
                        input: stem,
                        folder: None,
                    }
                });
                return iced::widget::operation::focus(RENAME_INPUT);
            }
            FileAction::Show => {
                if let Some(full) = self.root.as_ref().map(|r| r.join(&path)) {
                    self.show_in_folder(&full);
                }
            }
            FileAction::Trash => self.run(Op::TrashFile(path)),
        }
        Task::none()
    }

    /// Dragging a heading onto a sidebar file (S13 R6–R9).
    fn on_pointer(&mut self, p: Pointer) {
        if matches!(p, Pointer::Released) {
            self.pick_done();
        }
        match p {
            Pointer::RightPressed => self.open_menu_here(),
            Pointer::Pressed if self.menu.as_ref().is_some_and(|m| !m.hovered) => {
                // A press outside the menu closes it, and does nothing else.
                self.menu = None;
            }
            Pointer::Pressed => {
                let busy = self.capture.is_some()
                    || self.diagram.is_some()
                    || self.file.as_ref().is_none_or(|f| f.editor.is_some());
                self.drag = None;
                if self.log_resize.is_some() {
                    return;
                }
                if !busy
                    && !self.headings_flat()
                    && let Some(i) = self.hover_heading
                {
                    self.drag = self.heading_ref(i).map(Drag::armed);
                }
            }
            Pointer::Moved(at) => {
                self.pointer_at = Some(at);
                if let Some(d) = &mut self.drag {
                    d.moved(at);
                }
                if let Some((start, height)) = &mut self.log_resize {
                    let from = *start.get_or_insert(at.y);
                    self.log.height =
                        (*height + from - at.y).clamp(log::MIN_HEIGHT, log::MAX_HEIGHT);
                }
            }
            Pointer::Released if self.log_resize.take().is_some() => {}
            Pointer::Released => {
                let Some(d) = self.drag.take() else { return };
                if let Some(file) = d.target(self.hover_file.as_deref()) {
                    let file = file.to_string();
                    self.run(Op::Refile {
                        heading: d.heading,
                        file,
                        under: None,
                    });
                } else if let Some((to, part)) = self.drop_at(&d) {
                    self.drop_heading(d, to, part);
                }
            }
        }
    }

    fn open_capture(&mut self) -> Task<Message> {
        // Already open: keep what's typed.
        if self.capture.is_some() {
            return iced::widget::operation::focus(capture_editor::EDITOR);
        }
        if self.template.templates.is_empty() {
            self.say("No capture templates are configured");
            return Task::none();
        }
        let now = chrono::Local::now().naive_local();
        let open = self.file.as_ref().map(|f| f.path.as_str());
        let mut capture = CaptureEditor::new(&self.template.templates, 0, now, open);
        capture.offer(&self.placing.targets);
        self.capture = Some(capture);
        // The list from last time is shown until this one comes.
        if let Some(w) = &self.worker {
            w.send(Request::Targets);
        }
        self.awaiting = Awaiting::Nothing;
        iced::widget::operation::focus(capture_editor::EDITOR)
    }

    /// An editor key while capturing.
    fn capture_command(&mut self, command: Command) -> Task<Message> {
        match command {
            Command::Done => return self.cancel_capture(false),
            Command::Save => self.save_capture(),
            Command::Enter => self.enter(),
            Command::Indent(deeper) => self.indent(deeper),
            Command::Kill(_) | Command::Yank => self.kill_or_yank(command),
            // The entry isn't in a file yet, so there is nothing to attach
            // an image to: text only.
            Command::Paste => return iced::clipboard::read().map(Message::PasteText),
            Command::Undo | Command::Redo => {
                if let Some(c) = &mut self.capture {
                    c.undo(command == Command::Redo);
                }
            }
        }
        Task::none()
    }

    /// Closes capture without saving. Unless `now`, an entry with typing in
    /// it asks first: the first Escape only warns.
    fn cancel_capture(&mut self, now: bool) -> Task<Message> {
        let Some(c) = &mut self.capture else {
            return Task::none();
        };
        if self.awaiting == Awaiting::Capture {
            return Task::none();
        }
        if !now && c.edited && !c.discard_warned {
            c.discard_warned = true;
            return Task::none();
        }
        // A discarded import takes its copied files with it (S20 R8).
        if let Some(written) = self.capture.take().and_then(|c| c.import) {
            self.send(Request::DiscardImport(written));
        }
        self.awaiting = Awaiting::Nothing;
        // Any capture closing lets the next import in (S25 R3).
        self.next_import()
    }

    /// Dropped files, the Import picker and the import queue (S20 R8).
    fn import_message(&mut self, message: Message) -> Task<Message> {
        match message {
            // A file is open: ask whether to attach or import; else import.
            Message::Dropped(source) => {
                if self
                    .file
                    .as_ref()
                    .is_some_and(|f| f.doc.is_some() && !f.missing)
                {
                    self.imports.dropped.push(source);
                } else {
                    return self.import_message(Message::Import(vec![source]));
                }
            }
            Message::DropChoose(true) => {
                let files = std::mem::take(&mut self.imports.dropped);
                self.attach_files(files);
            }
            Message::DropChoose(false) => {
                let files = std::mem::take(&mut self.imports.dropped);
                return self.import_message(Message::Import(files));
            }
            Message::DropCancel => self.imports.dropped.clear(),
            Message::ImportPick => return pick_imports(),
            Message::Import(files) => {
                if self.root.is_none() {
                    self.say("Open a notes folder to import into first");
                    return Task::none();
                }
                self.imports.queue.extend(files);
                return self.next_import();
            }
            _ => {}
        }
        Task::none()
    }

    /// A worker error: said, and the operation waited for is over.
    fn on_error(&mut self, e: String) {
        self.awaiting = Awaiting::Nothing;
        self.say(e);
    }

    /// Moves the imports on, when capture is free: opens one that is
    /// prepared, else asks the worker to prepare the next file. One file
    /// is prepared at a time (S20 R8, S25 R2–R3).
    fn next_import(&mut self) -> Task<Message> {
        if self.capture.is_some() {
            return Task::none();
        }
        if let Some((file, prepared)) = self.imports.ready.pop_front() {
            return self.capture_import(&file, &prepared);
        }
        if self.imports.preparing.is_some() {
            return Task::none();
        }
        let Some(source) = self.imports.queue.pop_front() else {
            return Task::none();
        };
        let file = match self.config.import_template() {
            Ok(Some(t)) => t.file,
            Ok(None) => self.config.inbox(),
            Err(e) => {
                self.say(config_problem(&e));
                self.config.inbox()
            }
        };
        self.imports.preparing = Some(source.clone());
        self.send(Request::PrepareImport { file, source });
        Task::none()
    }

    fn save_capture(&mut self) {
        let Some(p) = &self.capture else { return };
        let Some(t) = self.template.templates.get(p.template) else {
            return;
        };
        // An Import template's summary mark, when no summary came (S20 R10).
        let entry = blossom_vault::without_summary_mark(&p.entry());
        if entry.trim().is_empty() {
            self.say("Nothing to capture");
            return;
        }
        // An import goes to the bottom of its file (S20 R8), or where its
        // template says (R10).
        let target = if p.import.is_some() && !p.import_template {
            blossom_core::capture::Target::Bottom
        } else if let Some(place) = &p.under {
            blossom_core::capture::Target::Heading {
                id: None,
                path: vec![place.0.clone()],
                first: false,
            }
        } else {
            t.target.clone()
        };
        let op = Op::Capture {
            file: p.file.clone(),
            target,
            entry,
        };
        self.awaiting = Awaiting::Capture;
        self.run(op);
    }

    fn start_refile(&mut self) -> Task<Message> {
        let Some(heading) = self.selected_ref() else {
            return Task::none();
        };
        if let Some(w) = &self.worker {
            w.send(Request::Targets);
        }
        self.refile = Some(RefilePicker {
            heading,
            filter: String::new(),
            targets: None,
        });
        iced::widget::operation::focus(panels::REFILE_INPUT)
    }

    /// A save of `text` to `path` was written.
    fn on_saved(&mut self, path: &str, text: Arc<String>, revision: Revision) {
        self.saw_saved(path, &text);
        if let Some(ds) = self.disk.get_mut(path) {
            ds.base = Some(revision);
            ds.base_text = text;
            if !ds.dirty() && self.file.as_ref().is_none_or(|f| f.path != path) {
                self.disk.remove(path);
            }
        }
    }

    /// A disk version of `path` (or its absence) arrived: from loading,
    /// an outside change, or a refused save.
    fn on_disk(&mut self, path: String, disk: Option<(Arc<Document>, Revision)>) {
        let open = self.file.as_mut().filter(|f| f.path == path);
        let state = self.disk.get(&path).cloned();
        let dirty = state.as_ref().is_some_and(DiskState::dirty);
        let Some((doc, rev)) = disk else {
            if let Some(mut ds) = state.filter(|_| dirty) {
                ds.conflict = Some(DiskCopy::Deleted);
                self.disk.insert(path.clone(), ds);
                if open.is_none() {
                    self.say(format!(
                        "{path} was deleted while it had unsaved edits; open it to choose"
                    ));
                }
            } else {
                self.disk.remove(&path);
                if let Some(f) = open {
                    f.missing = true;
                    f.editor = None;
                }
            }
            return;
        };
        let Some(mut ds) = state.filter(|_| dirty) else {
            if open.is_some() {
                self.disk
                    .insert(path.clone(), DiskState::clean(Some(rev), doc.text()));
            }
            if let Some(f) = open {
                f.adopt(doc);
            }
            return;
        };
        if ds.base == Some(rev) {
            // Nothing new on disk: show the unsaved text if it isn't yet.
            if let Some(f) = open.filter(|f| f.doc.is_none()) {
                f.show(Arc::new(Document::parse(
                    ds.latest.as_str(),
                    doc.keywords().clone(),
                )));
            }
            return;
        }
        if let Some(m) = editing::merge3(&ds.base_text, &ds.latest, doc.text()) {
            ds.base = Some(rev);
            ds.base_text = Arc::new(doc.text().to_string());
            ds.latest = Arc::new(m.text.clone());
            ds.conflict = None;
            let save = Request::Save {
                path: path.clone(),
                text: Arc::clone(&ds.latest),
                base: ds.base,
            };
            if let Some(f) = open {
                let merged = Document::parse(m.text.clone(), doc.keywords().clone());
                if f.doc.is_none() {
                    f.show(Arc::new(merged));
                } else {
                    f.merged(merged, &m);
                }
            }
            self.disk.insert(path, ds);
            self.send_save(save);
        } else {
            if let Some(f) = open.filter(|f| f.doc.is_none()) {
                f.show(Arc::new(Document::parse(
                    ds.latest.as_str(),
                    doc.keywords().clone(),
                )));
            } else if self.file.as_ref().is_none_or(|f| f.path != path) {
                self.say(format!(
                    "{path} changed on disk and conflicts with unsaved edits; open it to choose"
                ));
            }
            ds.conflict = Some(DiskCopy::Changed(doc, rev));
            // A conflict cancels closing (and opening another vault): the
            // user must choose first.
            self.closing = false;
            if self.opening.take().is_some() {
                self.say(format!(
                    "{path} changed on disk and conflicts with unsaved edits; choose a version, then open the folder again"
                ));
            }
            self.disk.insert(path, ds);
        }
    }

    /// Sends the open file's working text to be saved.
    fn save_open(&mut self) {
        let Some(f) = &self.file else { return };
        let Some(doc) = &f.doc else { return };
        let ds = self
            .disk
            .entry(f.path.clone())
            .or_insert_with(|| DiskState::clean(None, ""));
        if ds.latest.as_str() == doc.text() {
            return;
        }
        ds.latest = Arc::new(doc.text().to_string());
        if ds.conflict.is_none() {
            let save = Request::Save {
                path: f.path.clone(),
                text: Arc::clone(&ds.latest),
                base: ds.base,
            };
            self.send_save(save);
        }
    }

    /// Applies `edit` to the open document as one undo step.
    fn edit_doc(&mut self, edit: impl FnOnce(&mut Document) -> Result<(), EditError>) {
        let Some(f) = &mut self.file else { return };
        let Some(doc) = &f.doc else { return };
        let mut d = (**doc).clone();
        if let Err(e) = edit(&mut d) {
            self.say(e.to_string());
            return;
        }
        if d.text() == doc.text() {
            return;
        }
        let before = f.snapshot();
        f.change(before, d, Group::Single);
        self.save_open();
    }

    /// Applies `edit` to the selected heading, keeping its editor in step.
    /// Runs a metadata edit on the heading the panel shows: capture's
    /// entry while capturing (S14 R5), else the open file's selected one.
    fn edit_heading(&mut self, edit: impl FnOnce(&mut Document, usize) -> Result<(), EditError>) {
        if self.capture.is_some() {
            self.edit_capture_heading(edit);
        } else {
            self.edit_file_heading(edit);
        }
    }

    /// The first heading of capture's entry, edited and written back
    /// into the entry as one undo step.
    fn edit_capture_heading(
        &mut self,
        edit: impl FnOnce(&mut Document, usize) -> Result<(), EditError>,
    ) {
        let keywords = self.template.keywords.clone();
        let Some(c) = &mut self.capture else { return };
        let entry = c.entry();
        let mut d = Document::parse(entry.clone(), keywords);
        if d.heading(0).is_none() {
            self.say("Start the entry with a heading (a line beginning with *) to set these");
            return;
        }
        if let Err(e) = edit(&mut d, 0) {
            self.say(e.to_string());
            return;
        }
        let text = d.text().to_string();
        if text != entry {
            c.edit(Group::Single, |content| {
                let cursor = content.cursor();
                *content = text_editor::Content::with_text(&text);
                content.move_to(clamp_cursor(content, cursor));
                true
            });
        }
        c.inputs = meta::Inputs::of(d.heading(0));
    }

    fn edit_file_heading(
        &mut self,
        edit: impl FnOnce(&mut Document, usize) -> Result<(), EditError>,
    ) {
        let Some(f) = &mut self.file else { return };
        let (Selected::Heading(i), Some(doc)) = (f.selected, &f.doc) else {
            return;
        };
        let mut d = (**doc).clone();
        if let Err(e) = edit(&mut d, i) {
            self.say(e.to_string());
            return;
        }
        if d.text() == doc.text() {
            return;
        }
        let before = f.snapshot();
        if let (Some(ed), Some(range)) = (f.editor.as_mut(), d.section_range(i)) {
            // Clamped: the edit may have shortened the cursor's line, and a
            // cursor past the end panics in cosmic-text (S24 R1).
            ed.reload(&d, range, ed.content.cursor());
        }
        f.change(before, d, Group::Single);
        f.fill_inputs();
        self.save_open();
    }

    fn apply_field(&mut self, field: Field) {
        let Some(inputs) = self.meta_inputs_ref().cloned() else {
            return;
        };
        match field {
            Field::Tags => {
                // The highlighted suggestion, else what was typed.
                let draft = inputs.tag_draft.trim().to_string();
                let pick = inputs.tag_pick.and_then(|n| {
                    let have = self.meta_heading().map_or_else(Vec::new, |h| h.tags);
                    meta::suggestions(&self.tags, &draft, &have).get(n).cloned()
                });
                let tags: Vec<String> = match pick {
                    Some(t) => vec![t],
                    None => meta::type_tags(&format!("{draft},"))
                        .map_or_else(|()| Vec::new(), |(done, _)| done),
                };
                self.add_tags(tags, String::new());
            }
            Field::Scheduled | Field::Deadline => {
                let (kind, input) = if field == Field::Scheduled {
                    (PlanningKind::Scheduled, &inputs.scheduled)
                } else {
                    (PlanningKind::Deadline, &inputs.deadline)
                };
                match parse_when(input, self.today) {
                    Ok(ts) => self.set_date(kind, ts.as_ref()),
                    Err(()) => {
                        self.say(format!(
                            "Couldn't read “{}” as a date: try 28 Nov 2026, 2026-11-24 09:30, today, tomorrow or +3d",
                            input.trim()
                        ));
                    }
                }
            }
        }
    }

    /// The metadata panel's messages (S14).
    fn on_meta(&mut self, m: Message) -> Task<Message> {
        match m {
            Message::Input(field, value) => self.meta_input(field, value),
            Message::Apply(field) => self.apply_field(field),
            Message::TagRemove(tag) => self.remove_tag(&tag),
            Message::TagPick(tag) => {
                self.add_tags(vec![tag], String::new());
                return iced::widget::operation::focus(meta::TAG_INPUT);
            }
            Message::Picker(m) => self.on_picker(m),
            _ => {}
        }
        Task::none()
    }

    /// The panel's fields: capture's while capturing, else the open file's.
    fn meta_inputs(&mut self) -> Option<&mut meta::Inputs> {
        match &mut self.capture {
            Some(c) => Some(&mut c.inputs),
            None => self.file.as_mut().map(|f| &mut f.inputs),
        }
    }

    fn meta_inputs_ref(&self) -> Option<&meta::Inputs> {
        match &self.capture {
            Some(c) => Some(&c.inputs),
            None => self.file.as_ref().map(|f| &f.inputs),
        }
    }

    /// The heading the panel shows: capture's first, else the selected one.
    fn meta_heading(&self) -> Option<Heading> {
        if let Some(c) = &self.capture {
            let d = Document::parse(c.entry(), self.template.keywords.clone());
            return d.heading(0).cloned();
        }
        let f = self.file.as_ref()?;
        let Selected::Heading(i) = f.selected else {
            return None;
        };
        f.doc.as_ref()?.heading(i).cloned()
    }

    /// Typing in a panel field. In the tag field a separator turns what
    /// was typed into chips, and characters org can't hold are refused
    /// with a hint (S14 R10, R12).
    fn meta_input(&mut self, field: Field, value: String) {
        let Some(inputs) = self.meta_inputs() else {
            return;
        };
        match field {
            Field::Scheduled => inputs.scheduled = value,
            Field::Deadline => inputs.deadline = value,
            Field::Tags => match meta::type_tags(&value) {
                Err(()) => {
                    inputs.tag_hint = Some(
                        "Tags can have letters, digits and _ @ # %; a space or comma ends one",
                    );
                }
                Ok((done, rest)) => {
                    inputs.tag_hint = None;
                    inputs.tag_pick = None;
                    let rest_kept = rest.clone();
                    inputs.tag_draft = rest;
                    if !done.is_empty() {
                        self.add_tags(done, rest_kept);
                    }
                }
            },
        }
    }

    /// Takes `tag` off the heading (a chip's ×).
    fn remove_tag(&mut self, tag: &str) {
        self.edit_heading(|d, i| {
            let tags: Vec<String> = d.heading(i).map_or_else(Vec::new, |h| {
                h.tags.iter().filter(|t| *t != tag).cloned().collect()
            });
            d.set_tags(i, &tags)
        });
    }

    /// Adds `tags` the heading doesn't have yet; `draft` stays in the
    /// field (what was typed after a separator).
    fn add_tags(&mut self, tags: Vec<String>, draft: String) {
        if !tags.is_empty() {
            self.edit_heading(|d, i| {
                let mut all = d.heading(i).map_or_else(Vec::new, |h| h.tags.clone());
                for t in tags {
                    if !all.iter().any(|a| a.eq_ignore_ascii_case(&t)) {
                        all.push(t);
                    }
                }
                d.set_tags(i, &all)
            });
        }
        if let Some(inputs) = self.meta_inputs() {
            inputs.tag_pick = None;
            inputs.tag_draft = draft;
        }
    }

    /// The date picker (S14 R7–R9).
    fn on_picker(&mut self, m: meta::PickerMsg) {
        use meta::PickerMsg;
        let today = self.today;
        let heading = self.meta_heading();
        let current = |field: Field| {
            heading.as_ref().and_then(|h| match field {
                Field::Deadline => h.planning.deadline.clone(),
                _ => h.planning.scheduled.clone(),
            })
        };
        let Some(inputs) = self.meta_inputs() else {
            return;
        };
        match m {
            PickerMsg::Toggle(field) => {
                inputs.picker = match &inputs.picker {
                    Some(p) if p.field == field => None,
                    _ => Some(meta::DatePicker::open(
                        field,
                        current(field).as_ref(),
                        today,
                    )),
                };
            }
            PickerMsg::Month(n) => {
                if let Some(p) = &mut inputs.picker {
                    p.step_months(n);
                }
            }
            PickerMsg::Time(s) => {
                if let Some(p) = &mut inputs.picker {
                    p.time = s;
                }
            }
            PickerMsg::Close => inputs.picker = None,
            PickerMsg::Day(day) => {
                let Some(p) = inputs.picker.take() else {
                    return;
                };
                let ts = p.stamp(day, current(p.field).as_ref());
                self.set_date(planning_kind(p.field), Some(&ts));
            }
            PickerMsg::NoDate => {
                let Some(p) = inputs.picker.take() else {
                    return;
                };
                self.set_date(planning_kind(p.field), None);
            }
        }
    }

    /// Keys for the open date picker or the tag suggestions; whether the
    /// key was theirs (S14 R9, R11).
    fn meta_key(&mut self, key: &Key) -> bool {
        use keyboard::key::Named;
        let Key::Named(named) = key else { return false };
        let tags = self.tags.clone();
        let have = self.meta_heading().map_or_else(Vec::new, |h| h.tags);
        let Some(inputs) = self.meta_inputs() else {
            return false;
        };
        if let Some(p) = &mut inputs.picker {
            match named {
                Named::ArrowLeft => p.step_days(-1),
                Named::ArrowRight => p.step_days(1),
                Named::ArrowUp => p.step_days(-7),
                Named::ArrowDown => p.step_days(7),
                Named::PageUp => p.step_months(-1),
                Named::PageDown => p.step_months(1),
                Named::Escape => inputs.picker = None,
                Named::Enter => {
                    let day = p.day;
                    self.on_picker(meta::PickerMsg::Day(day));
                }
                _ => return false,
            }
            return true;
        }
        let found = meta::suggestions(&tags, &inputs.tag_draft, &have).len();
        if found == 0 {
            return false;
        }
        match named {
            Named::ArrowDown => {
                inputs.tag_pick = Some(inputs.tag_pick.map_or(0, |n| (n + 1) % found));
            }
            Named::ArrowUp => {
                inputs.tag_pick = Some(
                    inputs
                        .tag_pick
                        .map_or(found - 1, |n| (n + found - 1) % found),
                );
            }
            Named::Escape => {
                inputs.tag_draft.clear();
                inputs.tag_pick = None;
            }
            _ => return false,
        }
        true
    }

    fn set_date(&mut self, kind: PlanningKind, ts: Option<&Timestamp>) {
        self.edit_heading(|d, i| match kind {
            PlanningKind::Deadline => d.set_deadline(i, ts),
            _ => d.set_scheduled(i, ts),
        });
    }

    fn start_editing(&mut self) -> Task<Message> {
        let Some(f) = &mut self.file else {
            return Task::none();
        };
        if f.missing {
            return Task::none();
        }
        let (Some(doc), Some(range)) = (f.doc.clone(), f.edit_range()) else {
            return Task::none();
        };
        if f.selected == Selected::Nothing {
            f.selected = Selected::Intro;
        }
        f.editor = Some(SectionEditor::new(&doc, range));
        iced::widget::operation::focus(EDITOR_ID)
    }

    fn stop_editing(&mut self) {
        if let Some(f) = &mut self.file {
            f.editor = None;
            f.refresh_blocks();
            f.fill_inputs();
        }
    }

    fn editor_action(&mut self, action: Action) {
        if !action.is_edit() {
            if let Some(c) = &mut self.capture {
                c.content.perform(action);
            } else if let Some(ed) = self.file.as_mut().and_then(|f| f.editor.as_mut()) {
                ed.content.perform(action);
            }
            return;
        }
        self.edit_text(Group::Typing, |c, _| {
            c.perform(action);
            true
        });
    }

    /// Runs `change` on the open editor's text (capture's, else the
    /// section's) and keeps the change when it reports one: an undo step,
    /// and for a section, the document.
    fn edit_text(
        &mut self,
        group: Group,
        change: impl FnOnce(&mut iced::widget::text_editor::Content, &mut editor::KillRing) -> bool,
    ) {
        let ring = &mut self.kill_ring;
        if let Some(c) = &mut self.capture {
            c.edit(group, |content| change(content, ring));
            return;
        }
        let Some(f) = &mut self.file else { return };
        let before = f.snapshot();
        let Some(ed) = &mut f.editor else { return };
        if change(&mut ed.content, ring) {
            self.sync_editor(before, group);
        }
    }

    /// A formatting button: changes the open editor's text, then gives the
    /// focus back to it (the click took it).
    /// The level picker: the cursor's line becomes heading `l` or text.
    fn heading_level(&mut self, l: crate::format::Level) -> Task<Message> {
        self.edit_text(Group::Single, |c, _| crate::format::set_level(c, l.0));
        iced::widget::operation::focus(if self.capture.is_some() {
            capture_editor::EDITOR
        } else {
            EDITOR_ID
        })
    }

    fn format(&mut self, f: crate::format::Format) -> Task<Message> {
        // Code: a block over several lines, in the last language (S23 R1).
        let language = self.state.code_language.clone().unwrap_or_default();
        self.edit_text(Group::Single, |c, _| match f {
            crate::format::Format::Code => crate::format::code(c, &language),
            f => crate::format::apply(c, f),
        });
        self.focus_editor()
    }

    /// The language box: the lines in a block for `language`, which is
    /// remembered for the Code button (S23 R2).
    fn code_block(&mut self, language: String) -> Task<Message> {
        self.edit_text(Group::Single, |c, _| crate::format::block(c, &language));
        if self.state.code_language.as_ref() != Some(&language) {
            self.state.code_language = Some(language);
            self.save_app_state();
        }
        self.focus_editor()
    }

    fn focus_editor(&self) -> Task<Message> {
        iced::widget::operation::focus(if self.capture.is_some() {
            capture_editor::EDITOR
        } else {
            EDITOR_ID
        })
    }

    /// The formatting toolbar for the editor whose cursor line is at
    /// `level`.
    fn format_toolbar(&self, level: usize) -> Element<'_, Message> {
        crate::format::toolbar(
            level,
            &self.code_languages,
            self.state.code_language.as_ref(),
            self.capture.is_none(),
        )
    }

    /// Enter in the editor, continuing or ending a list.
    fn enter(&mut self) {
        self.edit_text(Group::Single, |c, _| {
            editor::enter(c);
            true
        });
    }

    /// Tab and Shift+Tab: the lines move a level in or out (S26 R3).
    fn indent(&mut self, deeper: bool) {
        self.edit_text(Group::Single, |c, _| crate::format::indent(c, deeper));
    }

    /// An Emacs kill (the text goes to the kill ring; kills in a row add
    /// up, M-DEL's in front) or C-y (inserts the kill ring's text).
    fn kill_or_yank(&mut self, command: Command) {
        self.edit_text(Group::Single, |c, ring| match command {
            Command::Kill(kind) => editor::kill(c, kind, ring),
            Command::Yank => editor::yank(c, ring),
            _ => false,
        });
    }

    /// Splices the editor's text into the document.
    fn sync_editor(&mut self, before: Option<crate::file::Snapshot>, group: Group) {
        let Some(f) = &mut self.file else { return };
        let (Some(doc), Some(ed)) = (&f.doc, &mut f.editor) else {
            return;
        };
        let mut new = ed.content.text();
        let range = ed.range.clone();
        // The section must keep ending in a line break when text follows,
        // or the next heading would join its last line.
        if range.end < doc.text().len() && !new.ends_with('\n') {
            new.push_str(if doc.text().contains("\r\n") {
                "\r\n"
            } else {
                "\n"
            });
        }
        if new == doc.text()[range.clone()] {
            return;
        }
        let mut d = (**doc).clone();
        d.replace_range(range.clone(), &new);
        ed.range = range.start..range.start + new.len();
        ed.writing.sync(&ed.content.text());
        f.change(before, d, group);
        self.save_open();
    }

    fn undo(&mut self, redo: bool) {
        if let Some(f) = &mut self.file
            && f.undo(redo)
        {
            f.fill_inputs();
            self.save_open();
        }
    }

    /// Conflict: the unsaved edits win.
    fn keep_mine(&mut self) {
        let Some(f) = &self.file else { return };
        let Some(ds) = self.disk.get_mut(&f.path) else {
            return;
        };
        match ds.conflict.take() {
            Some(DiskCopy::Changed(doc, rev)) => {
                ds.base = Some(rev);
                ds.base_text = Arc::new(doc.text().to_string());
            }
            Some(DiskCopy::Deleted) => {
                ds.base = None;
                ds.base_text = Arc::new(String::new());
            }
            None => return,
        }
        let save = Request::Save {
            path: f.path.clone(),
            text: Arc::clone(&ds.latest),
            base: ds.base,
        };
        self.send_save(save);
    }

    /// Conflict: the disk version wins; the unsaved text stays one undo away.
    fn use_disk(&mut self) {
        let Some(f) = &mut self.file else { return };
        let Some(ds) = self.disk.get_mut(&f.path) else {
            return;
        };
        match ds.conflict.take() {
            Some(DiskCopy::Changed(doc, rev)) => {
                *ds = DiskState::clean(Some(rev), doc.text());
                let mine = f.snapshot();
                f.adopt(Arc::clone(&doc));
                let disk_text = Document::parse(doc.text(), doc.keywords().clone());
                // Put the dropped text on the undo stack.
                f.change(mine, disk_text, Group::Single);
                self.say("Kept the disk version; Undo brings your edits back");
            }
            Some(DiskCopy::Deleted) => {
                self.disk.remove(&f.path);
                f.missing = true;
                f.editor = None;
            }
            None => {}
        }
    }

    /// Keys for what floats over the rest: a drag, a menu, the date
    /// picker or tag suggestions, and `~` for the log. `None` when the key
    /// isn't theirs.
    fn early_key(&mut self, key: &Key, modifiers: keyboard::Modifiers) -> Option<Task<Message>> {
        if matches!(key, Key::Named(keyboard::key::Named::Escape))
            && self.drag.take().is_some_and(|d| d.active)
        {
            return Some(Task::none());
        }
        if let Some(task) = self.menu_key(key, modifiers) {
            return Some(task);
        }
        if self.meta_key(key) {
            return Some(Task::none());
        }
        if let Some(task) = self.search_key(key) {
            return Some(task);
        }
        // `~` opens the log; a text field or the editor takes the key
        // first, so typing `~` there still types it (S12 R5).
        if let Key::Character(c) = key
            && c.as_str() == "~"
            && !modifiers.control()
            && !modifiers.alt()
            && !modifiers.logo()
            && self.diagram.is_none()
        {
            self.toggle_log();
            return Some(Task::none());
        }
        None
    }

    /// ↑ and ↓ show the next or previous result; Esc leaves the results
    /// (S16 R5, R6).
    fn search_key(&mut self, key: &Key) -> Option<Task<Message>> {
        use keyboard::key::Named;
        if self.view != View::Search || self.capture.is_some() || self.settings_panel.is_some() {
            return None;
        }
        let Key::Named(named) = key else { return None };
        // ↑ on an empty search screen brings back the last search to
        // change it (S24 R6).
        if *named == Named::ArrowUp
            && self.search_query.trim().is_empty()
            && let Some(last) = self.state.searches.first().cloned()
        {
            self.search_typed(last);
            return Some(iced::widget::operation::move_cursor_to_end(search::INPUT));
        }
        let step: isize = match named {
            Named::ArrowDown => 1,
            Named::ArrowUp => -1,
            Named::Escape => {
                self.view = View::Files;
                return Some(Task::none());
            }
            _ => return None,
        };
        let order = search::order(
            self.search.as_deref()?,
            &search::Arrange {
                sort: self.arranging.search_sort,
                filter: &self.arranging.filter,
                in_progress: self.config.headings.in_progress(),
            },
        );
        if order.is_empty() {
            return None;
        }
        let now = self.file.as_ref().and_then(|f| {
            order
                .iter()
                .position(|(p, s)| *p == f.path && *s == f.selected)
        });
        let n = isize::try_from(order.len()).ok()?;
        let next = match now {
            None if step > 0 => 0,
            None => n - 1,
            Some(i) => (isize::try_from(i).ok()? + step).rem_euclid(n),
        };
        let (path, sel) = order.get(usize::try_from(next).ok()?)?.clone();
        self.open_at(path, sel);
        Some(Task::none())
    }

    /// Esc closes what is open, the topmost first.
    fn escape_key(&mut self) -> Option<Task<Message>> {
        if self.settings_panel.take().is_some()
            || self.new_file.take().is_some()
            || self.close_read()
        {
            return Some(Task::none());
        }
        if self.view == View::Agenda && self.agenda_place.menu {
            self.agenda_place.menu = false;
            return Some(Task::none());
        }
        // The card first, then the highlight.
        if self.view == View::Agenda && self.agenda_place.card {
            self.agenda_place.card = false;
            return Some(Task::none());
        }
        if self.view == View::Agenda && self.agenda_place.focus.take().is_some() {
            return Some(Task::none());
        }
        if self.refile.take().is_some() {
            return Some(Task::none());
        }
        if self.capture.is_some() {
            return Some(self.cancel_capture(false));
        }
        None
    }

    fn on_key(&mut self, event: &keyboard::Event) -> Task<Message> {
        let keyboard::Event::KeyPressed {
            key,
            modifiers,
            physical_key,
            ..
        } = event
        else {
            return Task::none();
        };
        if let Some(task) = self.early_key(key, *modifiers) {
            return task;
        }
        if self.diagram.as_ref().is_some_and(|d| d.text.is_some()) {
            // Typing on the canvas: the text box has the keys.
            return Task::none();
        }
        if self.diagram.is_some() {
            let edit = match key.as_ref() {
                // Enter edits the selected text or shape label (S15 R6).
                Key::Named(keyboard::key::Named::Enter) => Some(draw::Edit::TextOpenSelected),
                Key::Named(keyboard::key::Named::Delete | keyboard::key::Named::Backspace) => {
                    Some(draw::Edit::Delete)
                }
                Key::Named(keyboard::key::Named::Escape) => Some(draw::Edit::Select(None)),
                Key::Character(c) if modifiers.command() && c.eq_ignore_ascii_case("z") => {
                    Some(if modifiers.shift() {
                        draw::Edit::Redo
                    } else {
                        draw::Edit::Undo
                    })
                }
                Key::Character(c) if modifiers.command() && c.eq_ignore_ascii_case("y") => {
                    Some(draw::Edit::Redo)
                }
                // Zoom keys (S15 R3).
                Key::Character(c) if modifiers.command() && c == "0" => Some(draw::Edit::ZoomFit),
                Key::Character(c) if modifiers.command() && c == "1" => Some(draw::Edit::Zoom100),
                Key::Character(c) if modifiers.command() && matches!(c, "=" | "+") => {
                    Some(draw::Edit::ZoomStep(1.25))
                }
                Key::Character(c) if modifiers.command() && c == "-" => {
                    Some(draw::Edit::ZoomStep(1.0 / 1.25))
                }
                _ => None,
            };
            if let (Some(e), Some(d)) = (edit, &mut self.diagram) {
                d.update(e);
            }
            return Task::none();
        }
        if matches!(key, Key::Named(keyboard::key::Named::Escape))
            && let Some(task) = self.escape_key()
        {
            return task;
        }
        if let Some(task) = self.agenda_key(key, *modifiers) {
            return task;
        }
        if let Some(task) = self.text_key(key, *physical_key, *modifiers) {
            return task;
        }
        let editing = self.file.as_ref().is_some_and(|f| f.editor.is_some());
        let Some(action) = keys::app_key(key, *physical_key, *modifiers) else {
            return Task::none();
        };
        let busy = self.capture.is_some() || self.refile.is_some();
        if action != AppKey::Quit && (busy || (editing && !action.in_editor())) {
            return Task::none();
        }
        match action {
            AppKey::Undo => self.undo(false),
            AppKey::Redo => self.undo(true),
            AppKey::Edit if !editing => return self.start_editing(),
            AppKey::Edit => {}
            AppKey::OpenFolder => return self.update(Message::PickFolder),
            AppKey::Capture => return self.open_capture(),
            AppKey::Import => return self.update(Message::ImportPick),
            AppKey::Settings => return self.on_setting(Setting::Open),
            AppKey::Sidebar => self.sidebar = !self.sidebar,
            AppKey::Quit => return self.close(),
            AppKey::Log => self.toggle_log(),
            AppKey::PasteImage => return paste(),
            AppKey::Agenda => return self.update(Message::ShowAgenda),
            AppKey::Search => return self.update(Message::ShowSearch),
        }
        Task::none()
    }

    /// Writes pending saves before closing; an unresolved conflict asks first.
    fn close(&mut self) -> Task<Message> {
        let conflicts = self.disk.values().any(|d| d.conflict.is_some());
        if conflicts && !self.close_warned {
            self.close_warned = true;
            self.say(
                "Some edits conflict with changes on disk and aren't saved. Choose a version, or close again to discard them.",
            );
            return Task::none();
        }
        match &self.worker {
            Some(_) => {
                self.closing = true;
                self.flush();
                Task::none()
            }
            None => iced::exit(),
        }
    }

    fn shoot(&mut self, plan: &shot::Plan) -> Task<Message> {
        if let Some(f) = &mut self.file
            && let Some(i) = plan.heading
        {
            f.selected = Selected::Heading(i);
            f.refresh_blocks();
            f.fill_inputs();
        }
        if plan.diagram.as_deref() == Some("new") {
            let _ = self.update(Message::NewDiagram);
        } else if let Some(path) = &plan.diagram {
            // Captured once the diagram arrives.
            self.image_action(path.clone());
            return Task::none();
        }
        if let Some(name) = &plan.new_file {
            let _ = self.on_new_file(NewFileMsg::Open);
            let _ = self.on_new_file(NewFileMsg::Name(name.clone()));
        }
        if plan.agenda_menu {
            self.agenda_place.menu = true;
        }
        if let Some(name) = &plan.dropped {
            self.imports.dropped.push(PathBuf::from(name));
        }
        // S21: the heading list sorted or filtered (file order unless
        // asked, as the order is remembered between runs).
        {
            use crate::headings::Sort;
            let sort = match plan.heading_sort.as_deref() {
                Some("status") => Sort::Status,
                Some("deadline") => Sort::Deadline,
                Some("scheduled") => Sort::Scheduled,
                Some("edited") => Sort::Edited,
                _ => Sort::File,
            };
            if self.heading_sort() != sort {
                self.sort_headings(sort);
            }
        }
        for chip in plan.heading_filter.as_deref().unwrap_or("").split(',') {
            use crate::headings::Show;
            let show = match chip.trim() {
                "inprogress" => Some(Show::InProgress),
                "todo" => Some(Show::Todo),
                "done" => Some(Show::Done),
                "notes" => Some(Show::Notes),
                _ => None,
            };
            self.arranging.filter.extend(show);
        }
        match plan.menu.as_deref() {
            Some("heading") => {
                let i = plan.heading.unwrap_or(0);
                self.open_menu(menu::Target::Heading(i), iced::Point::new(330.0, 140.0));
            }
            Some("file") => {
                if let Some(path) = self.file.as_ref().map(|f| f.path.clone()) {
                    self.open_menu(menu::Target::File(path), iced::Point::new(90.0, 150.0));
                }
            }
            _ => {}
        }
        if plan.picker {
            self.on_picker(meta::PickerMsg::Toggle(Field::Scheduled));
        }
        if plan.log {
            self.say("Opened the notes folder");
            self.say("Couldn't download the model: huggingface.co didn't answer. Check your internet connection, then press Try again.");
            self.say("Saved work.org");
            self.log.say_undo(
                "Moved to work.org",
                vec![blossom_vault::ops::Change {
                    path: "work.org".into(),
                    before: None,
                    after: String::new(),
                    removed: false,
                }],
                Instant::now(),
            );
            self.toggle_log();
        }
        if let (Some(n), Some(cal)) = (plan.agenda_card, self.agenda_shown.clone()) {
            let targets =
                agenda::targets(&cal, self.agenda_place, &self.settings.agenda, self.today);
            self.agenda_place.focus = targets.get(n).copied();
            self.agenda_place.card = self.agenda_place.focus.is_some();
        }
        if plan.appearance {
            let _ = self.on_setting(Setting::Open);
            if let Some(section) = plan.section {
                let _ = self.on_setting(Setting::Section(section));
            }
        }
        let focus = if plan.capture {
            self.open_capture()
        } else if plan.edit {
            self.start_editing()
        } else {
            Task::none()
        };
        focus.chain(capture())
    }

    fn follow_link(&mut self, target: &str) {
        let lower = target.to_lowercase();
        if lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("mailto:")
        {
            if let Err(e) = open_externally(target) {
                self.say(format!("Couldn't open {target}: {e}"));
            }
            return;
        }
        // `file:other.org` relative to the open file opens it here.
        if let Some(rel) = target.strip_prefix("file:")
            && let Some(f) = &self.file
        {
            let dir = f.path.rsplit_once('/').map_or("", |(d, _)| d);
            let joined = normalize(&if dir.is_empty() {
                rel.to_string()
            } else {
                format!("{dir}/{rel}")
            });
            if self.files.iter().any(|x| x.path == joined) {
                self.select_file(joined);
                return;
            }
        }
        self.open_attached(target);
    }

    /// The whole window.
    pub fn view(&self) -> Element<'_, Message> {
        self.body()
    }

    /// The Settings panel or refile picker, when one is open. It takes the
    /// main area rather than floating over it: iced's layered `stack` drops
    /// a text editor's text.
    fn panel(&self) -> Option<Element<'_, Message>> {
        if let Some(view) = self.settings_view() {
            return Some(view);
        }
        if let Some(r) = &self.refile {
            return Some(panels::refile_view(r));
        }
        self.read_view()
    }

    fn capture_view<'a>(&'a self, c: &'a CaptureEditor) -> Element<'a, Message> {
        let keywords = self
            .file
            .as_ref()
            .and_then(|f| f.doc.as_ref())
            .map_or_else(|| self.template.keywords.clone(), |d| d.keywords().clone());
        let mut files: Vec<String> = self.files.iter().map(|f| f.path.clone()).collect();
        let inbox = self.config.inbox();
        if !files.contains(&inbox) {
            files.insert(0, inbox);
        }
        // The entry's first heading gets the metadata panel (S14 R5).
        let entry = Document::parse(c.entry(), self.template.keywords.clone());
        let panel = entry.heading(0).map(|h| {
            meta::view(&meta::Panel {
                heading: h.clone(),
                keywords: keywords.all().map(String::from).collect(),
                inputs: &c.inputs,
                tags: &self.tags,
                week_start: self.settings.agenda.week_start.weekday(),
                today: self.today,
            })
        });
        self.beside_sidebar(capture_editor::view(
            c,
            &self.template.templates,
            &files,
            &keywords,
            &capture_editor::Look {
                settings: &self.settings,
                size: self.editor_size(Some(&c.file)),
                cjk: self.cjk_family(),
            },
            panel,
            self.format_toolbar(crate::format::cursor_level(&c.content)),
        ))
    }

    fn body(&self) -> Element<'_, Message> {
        let main: Element<'_, Message> = if self.root.is_none()
            && let Some(view) = self.settings_view()
        {
            container(view).center(Fill).into()
        } else if self.root.is_none() {
            self.welcome()
        } else if let Some(d) = &self.diagram {
            self.beside_sidebar(container(draw::view(d)).width(Fill).height(Fill))
        } else if let Some(panel) = self.panel() {
            self.beside_sidebar(container(panel).center(Fill))
        } else if let Some(c) = &self.capture {
            self.capture_view(c)
        } else if self.view == View::Search {
            // The results take the headings list's place; the reading pane
            // shows the one clicked (S16 R5).
            let current = self.file.as_ref().map(|f| (f.path.as_str(), f.selected));
            self.beside_sidebar(
                row![
                    container(search::view(
                        &search::Pane {
                            query: &self.search_query,
                            typing: !self.search_input.trim().is_empty(),
                            history: &self.state.searches,
                            today: self.today,
                            arrange: search::Arrange {
                                sort: self.arranging.search_sort,
                                filter: &self.arranging.filter,
                                in_progress: self.config.headings.in_progress(),
                            },
                            asked: self
                                .asked
                                .as_ref()
                                .filter(|a| a.query == self.search_query.trim()),
                            by: blossom_semantic::Summarizer::from_config(
                                &self.config.import,
                                self.data_dir().as_deref()
                            )
                            .ok(),
                            downloading: self.summary_download.as_ref().map(|d| (d.done, d.total)),
                        },
                        self.search_meaning,
                        self.meaning.as_ref(),
                        self.search.as_deref(),
                        current,
                    ))
                    .width(Length::FillPortion(2))
                    .height(Fill),
                    rule::vertical(1),
                    container(self.reader())
                        .width(Length::FillPortion(3))
                        .height(Fill),
                ]
                .height(Fill),
            )
        } else if self.view == View::Agenda {
            self.beside_sidebar(
                container(agenda::view(&agenda::View {
                    calendar: self.agenda_shown.as_deref(),
                    place: self.agenda_place,
                    prefs: &self.settings.agenda,
                    today: self.today,
                    now: now_hours(),
                    files: &self.files,
                    chosen: self.agenda_files(),
                }))
                .width(Fill)
                .height(Fill),
            )
        } else {
            self.beside_sidebar(
                row![
                    container(self.outline())
                        .width(Length::FillPortion(2))
                        .height(Fill),
                    rule::vertical(1),
                    container(self.reader())
                        .width(Length::FillPortion(3))
                        .height(Fill),
                ]
                .height(Fill),
            )
        };
        self.framed(main)
    }

    /// `main` under the top bar (once a folder is open), with the log
    /// panel (when open) and the message line below.
    fn framed<'a>(&'a self, main: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        let main = main.into();
        let main: Element<'_, Message> = if self.root.is_some() {
            column![
                topbar::view(&topbar::Bar {
                    labels: self.settings.top_bar_labels,
                    sidebar: self.sidebar,
                    search: &self.search_input,
                    meaning: self.view == View::Search && self.search_meaning,
                    active: if self.capture.is_some() {
                        topbar::Active::Capture
                    } else if self.view == View::Agenda {
                        topbar::Active::Agenda
                    } else {
                        topbar::Active::None
                    },
                    width: self.window_size.map_or(1200.0, |s| s.width),
                }),
                rule::horizontal(1),
                main,
            ]
            .into()
        } else {
            main
        };
        let mut body = column![main];
        if self.log.open {
            body = body.push(self.log_panel());
        }
        let out: Element<'_, Message> = body
            .push(rule::horizontal(1))
            .push(self.message_line())
            .into();
        // The dragged heading's title follows the pointer (S13 R6). The
        // layer is always there, so starting a drag doesn't change the
        // widget tree (which would reset scroll positions and focus).
        let label: Element<'_, Message> = match self
            .drag
            .as_ref()
            .filter(|d| d.active)
            .and_then(|d| Some((d, d.at?)))
        {
            Some((d, at)) => container(
                container(
                    text(match self.drop_at(d) {
                        Some((t, part)) => {
                            format!("{} → {} {}", d.heading.title, part.word(), t.title)
                        }
                        None => d.heading.title.clone(),
                    })
                    .size(13),
                )
                .padding([3, 8])
                .style(style::modal),
            )
            .padding(iced::Padding {
                top: at.y + 10.0,
                left: at.x + 14.0,
                ..iced::Padding::ZERO
            })
            .into(),
            None => space::horizontal().width(0).into(),
        };
        let top = match &self.menu {
            Some(m) => menu::view(m, self.menu_items(&m.target)),
            None => label,
        };
        stack![out, top].into()
    }

    /// The message line: the newest message until it fades, Undo when it
    /// can be undone, progress of long work, and the button that opens the
    /// log (S12 R1–R3, R5, R7).
    #[allow(clippy::cast_precision_loss)] // MB and heading counts
    fn message_line(&self) -> Element<'_, Message> {
        let mut line = row![].spacing(8).align_y(iced::Center);
        if let Some(e) = self.log.line(Instant::now()) {
            let kind = e.kind;
            let ink = move |theme: &Theme| text::Style {
                color: Some(log_colour(theme, kind)),
            };
            let words = if e.count > 1 {
                format!("{} (×{})", e.text, e.count)
            } else {
                e.text.clone()
            };
            line = line
                .push(text(kind.mark()).size(13).style(ink).width(12))
                .push(
                    container(with_hint(
                        text(words.clone()).size(13).wrapping(text::Wrapping::None),
                        words,
                    ))
                    .width(Fill)
                    .clip(true),
                );
            if self.log.can_undo() {
                line = line.push(with_hint(
                    button(text("Undo").size(12))
                        .on_press(Message::UndoOp)
                        .padding([1, 10]),
                    "Undo this action",
                ));
            }
            if self.log.made().is_some() {
                line = line.push(with_hint(
                    button(text("Show in folder").size(12))
                        .on_press(Message::ShowMade)
                        .padding([1, 10]),
                    "Open the folder the file is in",
                ));
            }
        } else {
            line = line.push(space::horizontal().width(Fill));
        }
        // Long work shows its progress on the line (S12 R7).
        let work = match &self.meaning {
            Some(meaning::Status::Downloading { done, total }) => Some((
                *done as f32,
                *total as f32,
                format!("Downloading the model: {done} of {total} MB"),
            )),
            Some(meaning::Status::Embedding { done, total }) => Some((
                *done as f32,
                *total as f32,
                format!("Reading headings for search by meaning: {done} of {total}"),
            )),
            _ => None,
        };
        if let Some((done, total, what)) = work {
            line = line.push(with_hint(
                iced::widget::progress_bar(0.0..=total.max(1.0), done)
                    .length(140)
                    .girth(6),
                what,
            ));
        }
        let key = keys::AppKey::Log.hint();
        line = line.push(with_hint(
            button(text(if self.log.open { "Hide log" } else { "Log" }).size(12))
                .on_press(Message::ToggleLog)
                .padding([1, 8])
                .style(button::text),
            format!("Every message since Blossom started (~ or {key})"),
        ));
        container(line)
            .padding([2, 10])
            .height(26)
            .width(Fill)
            .style(style::pane)
            .into()
    }

    /// The log panel: every message, selectable, with Copy all, Save… and
    /// Clear (S12 R5, R6).
    fn log_panel(&self) -> Element<'_, Message> {
        let small = |label: &'static str, hint: &'static str, msg: Message| {
            with_hint(
                button(text(label).size(12))
                    .on_press(msg)
                    .padding([1, 8])
                    .style(button::text),
                hint,
            )
        };
        let edge = mouse_area(
            container(rule::horizontal(1))
                .height(6)
                .width(Fill)
                .center_y(6),
        )
        .on_press(Message::LogResize)
        .interaction(mouse::Interaction::ResizingVertically);
        column![
            edge,
            row![
                text("Messages").size(13).font(bold()),
                text_input(
                    "Filter: words or a kind (error, warning…)",
                    &self.log.filter
                )
                .on_input(Message::LogFilter)
                .size(12)
                .padding([2, 6])
                .width(280),
                space::horizontal().width(Fill),
                small("Copy all", "Copy the whole log", Message::CopyLog),
                small("Save…", "Save the log to a text file", Message::SaveLog),
                small("Clear", "Empty the log", Message::ClearLog),
                small("Close", "Hide the log (~)", Message::ToggleLog),
            ]
            .spacing(4)
            .align_y(iced::Center)
            .padding([2, 10]),
            text_editor(&self.log_content)
                .on_action(Message::LogAction)
                .font(Font::MONOSPACE)
                .size(12)
                .height(Fill)
                .padding([4, 10]),
        ]
        .height(self.log.height)
        .into()
    }

    fn welcome(&self) -> Element<'_, Message> {
        container(
            column![
                text("Blossom").size(32),
                text("Open a folder of .org files").size(15),
                // What Blossom does with them (S04 R12, UX review F20).
                text(
                    "Your notes stay plain .org files: Emacs, git and Syncthing keep working on them."
                )
                .size(13)
                .style(dim),
                button("Choose folder…").on_press(Message::PickFolder),
                text("or type its path:").size(13).style(dim),
                row![
                    text_input(DEFAULT_FOLDER, &self.vault_input)
                        .on_input(Message::VaultInput)
                        .on_submit(Message::OpenTyped)
                        .width(360),
                    button(if self.vault_exists {
                        "Open"
                    } else {
                        "Create and open"
                    })
                    .on_press(Message::OpenTyped)
                    .style(crate::style::outline),
                ]
                .spacing(8),
                text(if self.vault_exists {
                    ""
                } else {
                    "This folder doesn't exist yet; it will be created."
                })
                .size(12)
                .style(dim),
                text("Blossom opens this folder again next time.")
                    .size(12)
                    .style(dim),
                button(text("Settings").size(12))
                    .on_press(Message::Setting(Setting::Open))
                    .padding([2, 0])
                    .style(button::text),
            ]
            .spacing(14),
        )
        .center(Fill)
        .into()
    }

    /// The sidebar, a divider, then `pane`.
    fn beside_sidebar<'a>(&'a self, pane: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        if !self.sidebar {
            return pane.into();
        }
        row![
            container(self.sidebar())
                .width(240)
                .height(Fill)
                .style(style::pane),
            rule::vertical(1),
            pane.into(),
        ]
        .height(Fill)
        .into()
    }

    fn sidebar(&self) -> Element<'_, Message> {
        let name = self
            .root
            .as_ref()
            .and_then(|r| r.file_name())
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let sort = self.file_sort();
        column![
            row![
                text(name).size(13).font(bold()).style(dim).width(Fill),
                button(text("Open folder…").size(12))
                    .on_press(Message::PickFolder)
                    .padding([2, 6])
                    .style(button::text),
            ]
            .align_y(iced::Center)
            .padding(iced::Padding {
                top: 8.0,
                right: 6.0,
                bottom: 4.0,
                left: 12.0
            }),
            row![with_hint(
                pick_list(tree::Sort::ALL, Some(sort), Message::SortFiles)
                    .text_size(12)
                    .padding([1, 6]),
                "The order of the files: by name, or the most recently changed first",
            )]
            .padding(iced::Padding {
                top: 0.0,
                right: 6.0,
                bottom: 6.0,
                left: 8.0
            }),
            rule::horizontal(1),
            iced::widget::responsive(move |size| self.file_list(size.height)),
            rule::horizontal(1),
            newfile::view(self.new_file.as_ref(), &self.files),
        ]
        .into()
    }

    /// Asks what to do with files dropped on the window (S20 R8).
    fn drop_banner(&self) -> Option<Element<'_, Message>> {
        let n = self.imports.dropped.len();
        if n == 0 {
            return None;
        }
        let what = match self.imports.dropped.as_slice() {
            [one] => one
                .file_name()
                .map_or_else(|| "this file".into(), |n| n.to_string_lossy().into_owned()),
            _ => format!("these {n} files"),
        };
        Some(
            container(
                row![
                    text(format!("What should happen with {what}?"))
                        .size(13)
                        .width(Fill),
                    with_hint(
                        button(text("Attach to this note").size(13))
                            .on_press(Message::DropChoose(true))
                            .style(crate::style::outline),
                        "Copy it in and link it here",
                    ),
                    with_hint(
                        button(text("Import as a note").size(13))
                            .on_press(Message::DropChoose(false)),
                        "A new note in the inbox with its details and a link to it",
                    ),
                    button(text("Cancel").size(13))
                        .on_press(Message::DropCancel)
                        .style(button::text),
                ]
                .spacing(8)
                .align_y(iced::Center),
            )
            .padding(10)
            .width(Fill)
            .style(style::banner)
            .into(),
        )
    }

    /// The sidebar's order for the open folder.
    fn file_sort(&self) -> tree::Sort {
        self.root
            .as_ref()
            .map_or_else(tree::Sort::default, |r| self.state.file_sort(r))
    }

    /// The files, cut to what fits `height` with a "Show more" row, or all
    /// of them in a scroll box once expanded (S18 R3).
    fn file_list(&self, height: f32) -> Element<'_, Message> {
        let rows = tree::rows(&self.files, &self.collapsed_folders, self.file_sort());
        let selected = self.file.as_ref().map(|f| f.path.as_str());
        let open = rows.iter().position(
            |r| matches!(r, tree::Row::File { info, .. } if Some(info.path.as_str()) == selected),
        );
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let fit = ((height - 12.0 + 1.0) / (SIDEBAR_ROW + 1.0)).max(1.0) as usize;
        let more = |label: String, expand: bool| -> Element<'_, Message> {
            button(text(label).size(13).style(dim))
                .on_press(Message::ExpandFiles(expand))
                .padding(indent(0, 0.0))
                .height(SIDEBAR_ROW)
                .width(Fill)
                .style(style::row(false))
                .into()
        };
        let count = rows.len();
        let mut items: Vec<Element<'_, Message>> = Vec::new();
        if let Some(keep) = tree::cut(count, fit, open).filter(|_| !self.files_expanded) {
            let hidden = count - keep.len();
            let mut rows: Vec<Option<tree::Row>> = rows.into_iter().map(Some).collect();
            for i in keep {
                if let Some(r) = rows.get_mut(i).and_then(Option::take) {
                    items.push(self.file_row(r));
                }
            }
            items.push(more(format!("Show more ({hidden})"), true));
        } else {
            items.extend(rows.into_iter().map(|r| self.file_row(r)));
            if self.files_expanded && count > fit {
                items.push(more("Show less".into(), false));
            }
        }
        scrollable(Column::with_children(items).spacing(1).padding([6, 6]))
            .height(Fill)
            .into()
    }

    /// The rename field in place of a file's row (S19 R3): what it will be
    /// called, or why not, under it.
    fn rename_row(&self, depth: usize) -> Element<'_, Message> {
        let Some(r) = &self.renaming else {
            return space::horizontal().into();
        };
        let (note, ok) = match r.target(&self.files) {
            Ok(to) => (format!("Enter renames it to {to}; Esc keeps it"), true),
            Err(why) => (why, false),
        };
        let mut field = row![].spacing(2).align_y(iced::Center);
        if let Some(folder) = r.folder.as_ref().filter(|f| !f.is_empty()) {
            field = field.push(text(folder.clone()).size(12).style(dim));
        }
        field = field.push(
            text_input("New name", &r.input)
                .id(RENAME_INPUT)
                .on_input(Message::RenameInput)
                .on_submit(Message::RenameSubmit)
                .size(13)
                .padding([2, 4]),
        );
        column![
            field,
            text(note).size(11).style(move |theme: &Theme| text::Style {
                color: Some(if ok {
                    theme.extended_palette().background.strong.text
                } else {
                    theme.palette().danger
                }),
            }),
        ]
        .spacing(2)
        .padding(indent(depth, 14.0))
        .into()
    }

    /// One row of the file list: a folder, or a file (a drop target while
    /// a heading is dragged, S13).
    fn file_row(&self, r: tree::Row) -> Element<'_, Message> {
        let selected = self.file.as_ref().map(|f| f.path.as_str());
        let dragging = self.drag.as_ref().filter(|d| d.active);
        match r {
            tree::Row::Folder {
                path,
                name,
                depth,
                expanded,
            } => button(
                row![
                    icons::view(
                        if expanded {
                            &icons::CHEVRON_DOWN
                        } else {
                            &icons::CHEVRON_RIGHT
                        },
                        16.0,
                        false
                    ),
                    text(name).size(14)
                ]
                .spacing(4)
                .align_y(iced::Center),
            )
            .on_press(Message::ToggleFolder(path))
            .padding(indent(depth, 14.0))
            .height(SIDEBAR_ROW)
            .width(Fill)
            .style(style::row(false))
            .into(),
            tree::Row::File { info, depth, .. }
                if self.renaming.as_ref().is_some_and(|r| r.from == info.path) =>
            {
                self.rename_row(depth)
            }
            tree::Row::File {
                info,
                name,
                folder,
                depth,
            } => {
                let count = if info.open_tasks > 0 {
                    info.open_tasks.to_string()
                } else {
                    String::new()
                };
                let mut line = row![].spacing(4).align_y(iced::Center);
                if !folder.is_empty() {
                    line = line.push(text(folder).size(12).style(dim));
                }
                line = line.push(text(name).size(14).width(Fill));
                if info.conflict {
                    line = line.push(
                        container(text("conflict").size(11))
                            .padding([0, 4])
                            .style(|t| style::chip(t, Chip::Overdue)),
                    );
                }
                line = line.push(text(count).size(12).style(dim));
                let is_selected = selected == Some(info.path.as_str());
                let drop_here = dragging.is_some_and(|d| {
                    d.target(self.hover_file.as_deref()) == Some(info.path.as_str())
                });
                let path = info.path.clone();
                mouse_area(
                    button(line)
                        .on_press(Message::SelectFile(info.path))
                        .padding(indent(depth, 14.0))
                        .height(SIDEBAR_ROW)
                        .width(Fill)
                        .style(move |theme, status| {
                            if drop_here {
                                style::drop_target(theme, status)
                            } else {
                                style::row(is_selected)(theme, status)
                            }
                        }),
                )
                .on_enter(Message::HoverFile(path.clone(), true))
                .on_exit(Message::HoverFile(path, false))
                .into()
            }
        }
    }

    fn outline(&self) -> Element<'_, Message> {
        let Some(f) = &self.file else {
            return placeholder("Choose a file");
        };
        let Some(doc) = &f.doc else {
            return placeholder(if f.missing {
                "This file was deleted or moved"
            } else {
                "Loading…"
            });
        };
        let title = doc
            .preamble()
            .keywords
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("TITLE"))
            .map_or_else(|| f.path.clone(), |(_, v)| v.clone());
        let mut items: Vec<Element<'_, Message>> = Vec::new();
        if crate::file::has_top(doc) {
            items.push(intro_row(f.selected == Selected::Intro));
        }
        // The outline keeps the app's font; the chosen fonts are the note's.
        let ink = self.ink().ui();
        // File order is the tree; a sort or a filter makes it flat, each
        // heading with its path (S21 R5).
        let sort = self.heading_sort();
        let in_progress = self.config.headings.in_progress();
        let flat = crate::headings::flat(sort, &self.arranging.filter);
        let shown = self.outline_rows(doc, f, sort, &in_progress);
        if shown.is_empty() && !doc.headings().is_empty() {
            items.push(
                text("No headings match the filter")
                    .size(13)
                    .style(dim)
                    .into(),
            );
        }
        for (i, depth, toggle) in shown {
            let Some(h) = doc.heading(i) else {
                continue;
            };
            let title_spans = f.titles.get(i).map_or(&[][..], Vec::as_slice);
            let k = blossom_core::kind::kind(doc, i, &in_progress);
            let line = heading_line(h, title_spans, doc, self.today, ink, k);
            let line = if flat {
                flat_line(line, doc, i, sort, k)
            } else {
                line
            };
            let selected = f.selected == Selected::Heading(i);
            items.push(self.outline_row(i, depth, toggle, line, selected));
        }
        column![
            row![
                text(title).size(18).font(bold()).width(Fill),
                text(self.save_state(f)).size(12).style(dim),
            ]
            .align_y(iced::Center)
            .padding([10, 14]),
            self.heading_controls(sort),
            scrollable(
                Column::with_children(items)
                    .spacing(1)
                    .padding(iced::Padding {
                        top: 0.0,
                        right: 8.0,
                        bottom: 12.0,
                        left: 8.0
                    })
            )
            .height(Fill),
        ]
        .into()
    }

    /// The headings the list shows, in order, each with its depth and fold
    /// toggle: the outline tree, or flat when sorted or filtered (S21 R5).
    fn outline_rows(
        &self,
        doc: &Document,
        f: &OpenFile,
        sort: crate::headings::Sort,
        in_progress: &[String],
    ) -> Vec<(usize, usize, Element<'_, Message>)> {
        if crate::headings::flat(sort, &self.arranging.filter) {
            let edited = if sort == crate::headings::Sort::Edited {
                self.edit_times(doc)
            } else {
                Vec::new()
            };
            crate::headings::list(doc, sort, &self.arranging.filter, in_progress, &edited)
                .into_iter()
                .map(|i| (i, 0, space::horizontal().width(0).into()))
                .collect()
        } else {
            outline::rows(doc, &f.folded)
                .into_iter()
                .map(|r| (r.index, r.depth, fold_toggle(&r)))
                .collect()
        }
    }

    /// The heading list's sort menu and filter chips (S21 R1, R4).
    fn heading_controls(&self, sort: crate::headings::Sort) -> Element<'_, Message> {
        row![
            pick_list(
                crate::headings::Sort::ALL,
                Some(sort),
                Message::SortHeadings
            )
            .text_size(12)
            .padding([2, 8]),
            crate::headings::chips(&self.arranging.filter),
        ]
        .spacing(8)
        .align_y(iced::Center)
        .padding(iced::Padding::default().left(14).right(14).bottom(6))
        .into()
    }

    /// "Saving…", "Not saved" or nothing.
    fn save_state(&self, f: &OpenFile) -> &'static str {
        match self.disk.get(&f.path) {
            Some(ds) if ds.conflict.is_some() => "Not saved",
            Some(ds) if ds.dirty() => "Saving…",
            _ => "",
        }
    }

    fn reader(&self) -> Element<'_, Message> {
        let Some(f) = self.file.as_ref().filter(|f| !f.missing) else {
            return placeholder("");
        };
        let Some(doc) = &f.doc else {
            return placeholder("");
        };
        let mut parts: Vec<Element<'_, Message>> = Vec::new();
        let mut body: Vec<Element<'_, Message>> = Vec::new();
        if let Some(banner) = self.drop_banner() {
            parts.push(banner);
        }
        if let Some(banner) = self.conflict_banner(f) {
            parts.push(banner);
        }
        let heading = match f.selected {
            Selected::Heading(i) => doc.heading(i),
            _ => None,
        };
        if let Some(ed) = &f.editor {
            return self.editing(parts, f, ed, doc, heading);
        }
        let ink = self.ink();
        let actions = Actions {
            link: Message::Link,
            check: Message::ToggleCheckbox,
            image: Message::ImageAction,
            copy: Message::CopyText,
            pick: Message::Pick,
            menu: Message::LinkMenu,
        };
        // The head stays in place; only the text scrolls (S26 R1).
        match (f.selected, heading) {
            (Selected::Heading(i), Some(h)) => {
                let title = f.titles.get(i).map_or(&[][..], Vec::as_slice);
                parts.push(heading_toolbar(f));
                parts.push(self.title_row(title, ink));
                parts.push(self.metadata(h, doc));
                let chips = reader_chips(h, doc, self.today);
                if !chips.is_empty() {
                    parts.push(row(chips).spacing(6).wrap().into());
                }
                if !h.properties.is_empty() {
                    body.push(properties(h));
                }
            }
            (Selected::Heading(_), None) | (Selected::Nothing, _) => {
                return placeholder("Select a heading to read it");
            }
            (Selected::Intro, _) => parts.push(
                row![
                    text(crate::file::TOP_LABEL)
                        .size(22)
                        .font(bold())
                        .width(Fill),
                    self.size_buttons(false),
                    history_buttons(f),
                    picture_action(),
                    edit_action()
                ]
                .spacing(6)
                .into(),
            ),
        }
        if f.blocks.is_empty() {
            body.push(
                text(match f.selected {
                    Selected::Heading(_) => "No text under this heading",
                    _ => "Nothing here yet. Choose Edit to write.",
                })
                .size(14)
                .style(dim)
                .into(),
            );
        } else {
            body.push(read::blocks(&f.blocks, ink, actions, &f.pictures, f.picked));
        }
        column![
            Column::with_children(parts)
                .spacing(12)
                .padding(iced::Padding::from([0, 28]).top(20).bottom(12))
                .max_width(820),
            rule::horizontal(1),
            crate::select::right_click(
                scrollable(
                    Column::with_children(body)
                        .spacing(12)
                        .padding(iced::Padding::from([0, 28]).top(12).bottom(20))
                        .max_width(820),
                )
                .height(Fill)
                .width(Fill),
                Message::TextMenu,
            ),
        ]
        .into()
    }

    /// The read pane while editing: header, metadata panel and editor.
    fn editing<'a>(
        &'a self,
        mut parts: Vec<Element<'a, Message>>,
        f: &'a OpenFile,
        ed: &'a SectionEditor,
        doc: &'a Document,
        heading: Option<&'a Heading>,
    ) -> Element<'a, Message> {
        parts.push(
            row![
                text(if heading.is_some() {
                    "Editing heading"
                } else {
                    "Editing top of file"
                })
                .size(13)
                .style(dim)
                .width(Fill),
                self.size_buttons(true),
                history_buttons(f),
                icon_action(
                    &icons::CHECK,
                    "Check",
                    "Check spelling and style of this text, or of the part selected".into(),
                    Some(Message::Check(Check::Start)),
                ),
                with_hint(
                    button(text("Done").size(13))
                        .on_press(Message::StopEditing)
                        .padding([3, 10]),
                    "Finish editing (Esc)",
                ),
            ]
            .spacing(10)
            .align_y(iced::Center)
            .into(),
        );
        if let Some(h) = heading {
            parts.push(self.metadata(h, doc));
        }
        parts.push(self.format_toolbar(crate::format::cursor_level(&ed.content)));
        parts.push(if ed.writing.open {
            // Beside the text when there is room, else under it.
            iced::widget::responsive(move |size| {
                let (text, list) = (self.text_area(ed, doc), self.check_list(ed));
                if size.width >= 760.0 {
                    row![text, container(list).width(320)].spacing(10).into()
                } else {
                    column![
                        container(text).height(iced::Length::FillPortion(1)),
                        container(list).height(iced::Length::FillPortion(1)),
                    ]
                    .spacing(10)
                    .into()
                }
            })
            .into()
        } else {
            self.text_area(ed, doc)
        });
        Column::with_children(parts)
            .spacing(10)
            .padding([16, 20])
            .height(Fill)
            .into()
    }

    /// The editor's text.
    fn text_area<'a>(&'a self, ed: &'a SectionEditor, doc: &Document) -> Element<'a, Message> {
        let ink = self.ink();
        text_editor(&ed.content)
            .id(EDITOR_ID)
            .on_action(Message::EditorAction)
            .highlight_with::<editor::Org>(
                editor::Settings {
                    keywords: doc.keywords().clone(),
                    family: ink.code.family,
                    cjk: self.cjk_family(),
                    findings: ed.writing.marks(),
                },
                editor::format,
            )
            .key_binding(editor::bindings(
                Message::EditorCommand,
                self.settings.emacs_keys,
            ))
            .font(ink.code)
            .size(self.editor_size(None))
            .line_height(editor::line_height(&ed.content, self.settings.cjk_size))
            .padding(12)
            .height(Fill)
            .style(style::editor)
            .into()
    }

    fn conflict_banner(&self, f: &OpenFile) -> Option<Element<'_, Message>> {
        let copy = self.disk.get(&f.path)?.conflict.as_ref()?;
        let msg = match copy {
            DiskCopy::Changed(..) => {
                "Another program changed this file where you were editing. Your edits aren't saved yet."
            }
            DiskCopy::Deleted => "This file was deleted. Your edits aren't saved.",
        };
        let disk_label = match copy {
            DiskCopy::Changed(..) => "Use the disk version",
            DiskCopy::Deleted => "Discard my edits",
        };
        Some(
            container(
                column![
                    text(msg).size(13),
                    row![
                        button(text("Keep mine").size(13)).on_press(Message::KeepMine),
                        button(text(disk_label).size(13))
                            .on_press(Message::UseDisk)
                            .style(crate::style::outline),
                    ]
                    .spacing(8),
                ]
                .spacing(8),
            )
            .padding(10)
            .width(Fill)
            .style(style::banner)
            .into(),
        )
    }

    /// The metadata panel: keyword, priority, tags, scheduled, deadline.
    fn metadata<'a>(&'a self, h: &Heading, doc: &Document) -> Element<'a, Message> {
        let Some(f) = &self.file else {
            return space::horizontal().into();
        };
        meta::view(&meta::Panel {
            heading: h.clone(),
            keywords: doc.keywords().all().map(String::from).collect(),
            inputs: &f.inputs,
            tags: &self.tags,
            week_start: self.settings.agenda.week_start.weekday(),
            today: self.today,
        })
    }

    fn ink(&self) -> Ink {
        Ink {
            size: self.read_size(),
            ..Ink::of(&style::theme(self.colours(), self.mode()), &self.settings)
        }
    }
}

/// The read view's buttons for a heading: icons with their names under
/// them and a hint each (S14 R2, R3).
fn heading_toolbar<'a>(f: &OpenFile) -> Element<'a, Message> {
    // In a narrow window these take two rows rather than losing the last.
    let actions = row![
        picture_action(),
        icon_action(
            &icons::DIAGRAM,
            "Diagram…",
            "Draw a diagram and link it under this heading".into(),
            Some(Message::NewDiagram),
        ),
        icon_action(
            &icons::MOVE,
            "Move to…",
            "Move this heading and everything under it to another file or under another heading"
                .into(),
            Some(Message::StartRefile),
        ),
        icon_action(
            &icons::EXPORT,
            "Export…",
            "Save this heading and everything under it as a PDF or Markdown file".into(),
            Some(Message::OfferExport),
        ),
        icon_action(
            &icons::ARCHIVE,
            "Archive",
            "Move this heading to the archive file (Undo brings it back)".into(),
            Some(Message::Archive),
        ),
        edit_action(),
    ]
    .spacing(4)
    .align_y(iced::Center)
    .wrap()
    .align_x(iced::alignment::Horizontal::Right);
    row![history_buttons(f), container(actions).align_right(Fill)]
        .spacing(4)
        .into()
}

/// A toolbar button: `face` with `label` under it and `hint` on hover, at
/// least [`ACTION_WIDTH`] wide so it is easy to hit (S14 R2). `primary`
/// gives the accent colour of the main action; no `msg` disables it.
pub fn action_button<'a>(
    face: Element<'a, Message>,
    label: &'static str,
    hint: String,
    msg: Option<Message>,
    primary: bool,
) -> Element<'a, Message> {
    with_hint(
        button(
            column![face, text(label).size(11)]
                .spacing(2)
                .align_x(iced::Center),
        )
        .on_press_maybe(msg)
        .width(ACTION_WIDTH)
        .padding([4, 2])
        .style(if primary {
            button::primary
        } else {
            button::text
        }),
        hint,
    )
}

/// [`action_button`] with an icon.
pub fn icon_action<'a>(
    icon: &iced::widget::svg::Handle,
    label: &'static str,
    hint: String,
    msg: Option<Message>,
) -> Element<'a, Message> {
    let face = if msg.is_some() {
        icons::view(icon, ACTION_ICON, false)
    } else {
        icons::dim(icon, ACTION_ICON)
    };
    action_button(
        container(face).center_x(Fill).into(),
        label,
        hint,
        msg,
        false,
    )
}

/// How wide a toolbar button is at least.
const ACTION_WIDTH: f32 = 60.0;

/// The size of a toolbar button's icon.
pub const ACTION_ICON: f32 = 20.0;

/// `content` with `hint` shown on hover, in the shared hint style.
pub fn with_hint<'a>(
    content: impl Into<Element<'a, Message>>,
    hint: impl Into<String>,
) -> Element<'a, Message> {
    iced::widget::tooltip(
        content,
        container(text(hint.into()).size(12))
            .padding([3, 8])
            .style(style::modal),
        iced::widget::tooltip::Position::Bottom,
    )
    .delay(std::time::Duration::from_millis(500))
    .into()
}

/// Edit: the main action, in the accent colour (S14 R1).
fn edit_action<'a>() -> Element<'a, Message> {
    let key = crate::keys::AppKey::Edit.hint();
    action_button(
        container(icons::view(&icons::EDIT, ACTION_ICON, true))
            .center_x(Fill)
            .into(),
        "Edit",
        format!("Edit this heading's text ({key})"),
        Some(Message::StartEditing),
        true,
    )
}

/// Picks pictures to put into the note (S31 R1).
fn picture_action<'a>() -> Element<'a, Message> {
    icon_action(
        &icons::PICTURE,
        "Picture…",
        PICTURE_HINT.into(),
        Some(Message::InsertPicture),
    )
}

/// Undo and Redo, enabled when there is a step.
fn history_buttons(f: &OpenFile) -> Element<'static, Message> {
    let (undo, redo) = f.history();
    let (undo_key, redo_key) = (
        crate::keys::AppKey::Undo.hint(),
        crate::keys::AppKey::Redo.hint(),
    );
    row![
        icon_action(
            &icons::UNDO,
            "Undo",
            format!("Undo the last change to this file ({undo_key})"),
            undo.then_some(Message::Undo),
        ),
        icon_action(
            &icons::REDO,
            "Redo",
            format!("Redo the change you undid ({redo_key})"),
            redo.then_some(Message::Redo),
        ),
    ]
    .spacing(2)
    .into()
}

/// A heading's properties, one `KEY: value` per line.
fn properties(h: &Heading) -> Element<'_, Message> {
    let props = h.properties.iter().map(|(k, v)| {
        row![
            text(format!("{k}:"))
                .size(12)
                .font(Font::MONOSPACE)
                .style(dim),
            text(v.as_str()).size(12).font(Font::MONOSPACE),
        ]
        .spacing(8)
        .into()
    });
    Column::with_children(props).spacing(2).into()
}

/// Reads a date typed into the metadata panel: an org timestamp,
/// `YYYY-MM-DD` with an optional `HH:MM`, `today`, `tomorrow` or `+N` days
/// (`+Nw` weeks). Empty clears the date (`Ok(None)`).
fn parse_when(input: &str, today: NaiveDate) -> Result<Option<Timestamp>, ()> {
    let s = input.trim();
    if s.is_empty() {
        return Ok(None);
    }
    if s.starts_with(['<', '[']) {
        let mut ts = Timestamp::parse(s).ok_or(())?;
        ts.active = true;
        return Ok(Some(ts));
    }
    // As the field shows it: `Sat 28 Nov 2026 09:30 · +1w` (S14 R13).
    if let Some(org) = meta::from_words(s) {
        return Timestamp::parse(&org).map(Some).ok_or(());
    }
    let lower = s.to_lowercase();
    let mut words = lower.split_whitespace();
    let day = words.next().ok_or(())?;
    let date = match day {
        "today" => today,
        "tomorrow" => today.succ_opt().ok_or(())?,
        d if d.starts_with('+') => {
            let (n, unit) = d[1..].split_at(
                d[1..]
                    .find(|c: char| !c.is_ascii_digit())
                    .unwrap_or(d.len() - 1),
            );
            let n: u64 = n.parse().map_err(|_| ())?;
            let days = match unit {
                "" | "d" => n,
                "w" => n * 7,
                _ => return Err(()),
            };
            today.checked_add_days(chrono::Days::new(days)).ok_or(())?
        }
        d => NaiveDate::parse_from_str(d, "%Y-%m-%d").map_err(|_| ())?,
    };
    let mut ts = Timestamp::new(date, true);
    if let Some(t) = words.next() {
        ts.time = Some(NaiveTime::parse_from_str(t, "%H:%M").map_err(|_| ())?);
    }
    if words.next().is_some() {
        return Err(());
    }
    Ok(Some(ts))
}

/// The summary model's download under way (S20 R15).
#[derive(Debug)]
struct SummaryDownload {
    /// MB received.
    done: u64,
    /// MB in all.
    total: u64,
    /// Set to stop it.
    cancel: Arc<std::sync::atomic::AtomicBool>,
}

/// Downloads a summary model on a thread of its own, reporting progress
/// in MB, until done or `cancel` is set.
#[cfg(feature = "builtin-model")]
fn download_summary(
    model: blossom_semantic::SummaryModel,
    data_dir: PathBuf,
    cancel: Arc<std::sync::atomic::AtomicBool>,
) -> Task<Message> {
    use iced::futures::{SinkExt as _, StreamExt as _};
    let stream = iced::stream::channel(
        16,
        async move |mut output: iced::futures::channel::mpsc::Sender<
            settings_panel::ImportSetting,
        >| {
            let (tx, mut rx) = iced::futures::channel::mpsc::unbounded();
            std::thread::spawn(move || {
                let mut last = u64::MAX;
                let r = blossom_semantic::download_summary(model, &data_dir, &mut |p| {
                    let mb = (p.done / 1_000_000, p.total.div_ceil(1_000_000));
                    if mb.0 != last {
                        last = mb.0;
                        let _ =
                            tx.unbounded_send(settings_panel::ImportSetting::Progress(mb.0, mb.1));
                    }
                    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                        std::ops::ControlFlow::Break(())
                    } else {
                        std::ops::ControlFlow::Continue(())
                    }
                });
                let _ = tx.unbounded_send(settings_panel::ImportSetting::Downloaded(
                    r.map(|()| model.display_name().to_string())
                        .map_err(|e| e.to_string()),
                ));
            });
            while let Some(m) = rx.next().await {
                if output.send(m).await.is_err() {
                    break;
                }
            }
        },
    );
    Task::run(stream, |m| Message::Setting(Setting::Import(m)))
}

#[cfg(not(feature = "builtin-model"))]
fn download_summary(
    _: blossom_semantic::SummaryModel,
    _: PathBuf,
    _: Arc<std::sync::atomic::AtomicBool>,
) -> Task<Message> {
    Task::none()
}

/// Checks and copies a model's files from `from` (spec S16 R8), off the
/// window's thread: hashing a large model takes a while.
#[cfg(feature = "builtin-model")]
fn install_model(
    model: blossom_semantic::Model,
    from: PathBuf,
    data_dir: PathBuf,
) -> Task<Message> {
    Task::perform(
        async move {
            blossom_semantic::install_from(model, &from, &data_dir)
                .map(|()| model.display_name().to_string())
                .map_err(|e| e.to_string())
        },
        |r| Message::Setting(Setting::Installed(r)),
    )
}

#[cfg(not(feature = "builtin-model"))]
fn install_model(_: blossom_semantic::Model, _: PathBuf, _: PathBuf) -> Task<Message> {
    Task::none()
}

/// Checks and copies a summary model's files from `from` (S26 R2), off
/// the window's thread.
#[cfg(feature = "builtin-model")]
fn install_summary(
    model: blossom_semantic::SummaryModel,
    from: PathBuf,
    data_dir: PathBuf,
) -> Task<Message> {
    Task::perform(
        async move {
            blossom_semantic::install_summary_from(model, &from, &data_dir)
                .map(|()| model.display_name().to_string())
                .map_err(|e| e.to_string())
        },
        |r| Message::Setting(Setting::Import(settings_panel::ImportSetting::Installed(r))),
    )
}

#[cfg(not(feature = "builtin-model"))]
fn install_summary(_: blossom_semantic::SummaryModel, _: PathBuf, _: PathBuf) -> Task<Message> {
    Task::none()
}

/// The walkthrough's next step after `d`.
fn script_after(d: Duration) -> Task<Message> {
    Task::perform(async move { std::thread::sleep(d) }, |()| {
        Message::ScriptStep
    })
}

/// A walkthrough screenshot named `name`.
fn script_screenshot(name: String) -> Task<Message> {
    iced::window::latest()
        .and_then(iced::window::screenshot)
        .map(move |s| Message::ScriptShot(name.clone(), s))
}

/// Asks for a folder of notes with the system's folder picker.
/// Files waiting to be imported (S20 R8).
#[derive(Debug, Default)]
struct Imports {
    /// Picked or dropped for import, one capture at a time.
    queue: std::collections::VecDeque<PathBuf>,
    /// Sent to the worker to prepare, and not back yet (S25 R2).
    preparing: Option<PathBuf>,
    /// Prepared while another capture was open, waiting their turn: the
    /// org file each goes to and its entry (S25 R2).
    ready: std::collections::VecDeque<(String, Arc<blossom_vault::Prepared>)>,
    /// Dropped, waiting for "Attach" or "Import".
    dropped: Vec<PathBuf>,
}

/// The Import file picker (S20 R8).
fn pick_imports() -> Task<Message> {
    Task::perform(
        async {
            rfd::AsyncFileDialog::new()
                .set_title("Import emails and documents as notes")
                .add_filter(
                    "Emails and documents",
                    &["eml", "pdf", "docx", "odt", "doc", "rtf"],
                )
                .add_filter("Any file", &["*"])
                .pick_files()
                .await
                .map_or_else(Vec::new, |files| {
                    files.iter().map(|h| h.path().to_path_buf()).collect()
                })
        },
        Message::Import,
    )
}

fn pick_folder() -> Task<Message> {
    Task::perform(
        async {
            rfd::AsyncFileDialog::new()
                .set_title("Open a folder of .org files")
                .pick_folder()
                .await
                .map(|h| h.path().to_path_buf())
        },
        Message::Picked,
    )
}

/// The planning line a date field sets.
fn planning_kind(field: Field) -> PlanningKind {
    match field {
        Field::Deadline => PlanningKind::Deadline,
        _ => PlanningKind::Scheduled,
    }
}

/// `cursor` moved inside `content` (after its text was replaced).
fn clamp_cursor(
    content: &text_editor::Content,
    cursor: text_editor::Cursor,
) -> text_editor::Cursor {
    let clamp = |p: text_editor::Position| {
        let line = p.line.min(content.line_count().saturating_sub(1));
        let len = content.line(line).map_or(0, |l| l.text.len());
        text_editor::Position {
            line,
            column: p.column.min(len),
        }
    };
    text_editor::Cursor {
        position: clamp(cursor.position),
        selection: cursor.selection.map(clamp),
    }
}

/// The colour for messages of `kind` (with the mark, so colour is never
/// the only sign).
fn log_colour(theme: &Theme, kind: log::Kind) -> iced::Color {
    let p = theme.palette();
    match kind {
        log::Kind::Info => p.text,
        log::Kind::Done => p.success,
        log::Kind::Warning => p.warning,
        log::Kind::Error => p.danger,
    }
}

/// A status line for a problem in `config.toml`.
fn config_problem(message: &str) -> String {
    format!("Settings: {message}")
}

/// `Message::ConfigChanged` whenever `config.toml` at `path` changes on disk.
fn watch_config(path: PathBuf) -> Subscription<Message> {
    Subscription::run_with(path, |path| {
        let path = path.clone();
        iced::stream::channel(
            4,
            async move |mut output: iced::futures::channel::mpsc::Sender<Message>| {
                use iced::futures::{SinkExt as _, StreamExt as _};
                let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
                    return;
                };
                let name = name.to_string_lossy().into_owned();
                let Ok(watcher) =
                    blossom_vault::VaultWatcher::start(dir, std::time::Duration::from_millis(150))
                else {
                    return;
                };
                let (tx, mut rx) = iced::futures::channel::mpsc::unbounded();
                std::thread::spawn(move || {
                    while let Ok(batch) = watcher.changes().recv() {
                        // Empty: the platform lost track, so look anyway.
                        if (batch.is_empty() || batch.contains(&name))
                            && tx.unbounded_send(()).is_err()
                        {
                            break;
                        }
                    }
                });
                while rx.next().await.is_some() {
                    if output.send(Message::ConfigChanged).await.is_err() {
                        break;
                    }
                }
            },
        )
    })
}

/// The folder the welcome screen suggests: the one being opened, else
/// the default.
fn first_folder(open: Option<&OpenVault>) -> String {
    open.map_or_else(|| DEFAULT_FOLDER.into(), |o| o.root.display().to_string())
}

/// Whether the welcome screen's typed path is an existing folder. An empty
/// field counts as existing, so no "will be created" hint shows.
fn typed_folder_exists(input: &str) -> bool {
    let input = input.trim();
    input.is_empty() || blossom_vault::config::expand(input).is_dir()
}

/// The folder typed on the welcome screen, made (with any missing parents)
/// if it doesn't exist. `None` for an empty field.
fn create_folder(input: &str) -> Result<Option<PathBuf>, String> {
    let input = input.trim();
    if input.is_empty() {
        return Ok(None);
    }
    let root = blossom_vault::config::expand(input);
    std::fs::create_dir_all(&root)
        .map(|()| Some(root.clone()))
        .map_err(|e| format!("Couldn't create {}: {e}", root.display()))
}

/// Whether a link path is an SVG.
fn is_svg(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg") || e.eq_ignore_ascii_case("svgz"))
}

/// Reads an image from the clipboard (off the UI thread) as PNG bytes.
fn paste() -> Task<Message> {
    Task::perform(async { clipboard_png() }, |png| {
        Message::Pasted(png.map(Arc::new))
    })
}

/// The clipboard's image encoded as PNG, or `None` (no image, or no
/// clipboard).
fn clipboard_png() -> Option<Vec<u8>> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    let img = clipboard.get_image().ok()?;
    let width = u32::try_from(img.width).ok()?;
    let height = u32::try_from(img.height).ok()?;
    let rgba = image::RgbaImage::from_raw(width, height, img.bytes.into_owned())?;
    let mut out = std::io::Cursor::new(Vec::new());
    rgba.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// Waits for the window to settle, then captures it.
fn capture() -> Task<Message> {
    Task::perform(
        async { std::thread::sleep(std::time::Duration::from_millis(1500)) },
        |()| (),
    )
    .then(|()| iced::window::latest())
    .and_then(iced::window::screenshot)
    .map(Message::Shot)
}

/// One outline row: keyword, priority and title; tags and dates on a second
/// line, so a long title keeps the full width.
fn heading_line<'a>(
    h: &'a Heading,
    title: &'a [Span],
    doc: &Document,
    today: NaiveDate,
    ink: Ink,
    kind: blossom_core::kind::Kind,
) -> Element<'a, Message> {
    use blossom_core::kind::Kind;
    let done = is_done(h, doc);
    let mut first = row![].spacing(6).align_y(iced::Center);
    if let Some(k) = &h.keyword {
        first = first.push(chip(k.clone(), if done { Chip::Done } else { Chip::Todo }));
    }
    // Notes and journal entries are labelled where a task shows its
    // keyword (S21 R6).
    match kind {
        Kind::Note => first = first.push(chip("Note".into(), Chip::Note)),
        Kind::Journal => first = first.push(chip("Journal".into(), Chip::Journal)),
        _ => {}
    }
    if let Some(p) = &h.priority {
        first = first.push(chip(format!("#{p}"), Chip::Priority));
    }
    first = first.push(container(read::paragraph(title, ink, Message::Link)).width(Fill));
    let mut chips: Vec<Element<'a, Message>> =
        h.tags.iter().map(|t| chip(t.clone(), Chip::Tag)).collect();
    chips.extend(date_chips(h, doc, today));
    chips.extend(event_chips(h, today));
    if chips.is_empty() {
        return first.into();
    }
    column![first, row(chips).spacing(6).wrap()]
        .spacing(4)
        .into()
}

fn is_done(h: &Heading, doc: &Document) -> bool {
    h.keyword
        .as_deref()
        .is_some_and(|k| doc.keywords().is_done(k))
}

/// What the read view shows besides the metadata panel: inherited tags,
/// event dates and CLOSED.
fn reader_chips<'a>(h: &Heading, doc: &Document, today: NaiveDate) -> Vec<Element<'a, Message>> {
    let mut out: Vec<Element<'a, Message>> = doc
        .inherited_tags(h.index)
        .into_iter()
        .filter(|t| !h.tags.contains(t))
        .map(|t| chip(format!("{t} (inherited)"), Chip::Tag))
        .collect();
    out.extend(event_chips(h, today));
    if let Some(c) = &h.planning.closed {
        out.push(chip(format!("Closed {}", short_date(c, today)), Chip::Date));
    }
    out
}

/// A search result's tags, SCHEDULED, DEADLINE and first event, as the
/// heading list shows them (S24 R5).
pub(crate) fn note_chips<'a>(
    n: &blossom_index::Note,
    today: NaiveDate,
) -> Vec<Element<'a, Message>> {
    let mut out: Vec<Element<'a, Message>> = n
        .record
        .tags
        .iter()
        .map(|t| chip(t.clone(), Chip::Tag))
        .collect();
    out.extend(planning_chips(
        n.record.done,
        n.scheduled.as_ref(),
        n.deadline.as_ref(),
        today,
    ));
    if let Some(e) = n.events.first() {
        out.push(chip(short_date(e, today), Chip::Date));
    }
    out
}

/// The heading list's first row, for the text before the first heading.
fn intro_row<'a>(selected: bool) -> Element<'a, Message> {
    button(text(crate::file::TOP_LABEL).size(14).font(Font {
        style: font::Style::Italic,
        ..Font::DEFAULT
    }))
    .on_press(Message::Select(Selected::Intro))
    .width(Fill)
    .padding([4, 8])
    .style(style::row(selected))
    .into()
}

/// A heading's line in a flat (sorted or filtered) list: its path above
/// it, and done items dimmed when sorted by status (S21 R2, R4).
fn flat_line<'a>(
    line: Element<'a, Message>,
    doc: &Document,
    index: usize,
    sort: crate::headings::Sort,
    kind: blossom_core::kind::Kind,
) -> Element<'a, Message> {
    let crumb = crate::headings::path(doc, index);
    let line = if crumb.is_empty() {
        line
    } else {
        column![text(crumb).size(11).style(dim), line]
            .spacing(2)
            .into()
    };
    if sort == crate::headings::Sort::Status && kind == blossom_core::kind::Kind::Done {
        container(line)
            .style(|theme: &Theme| container::Style {
                text_color: Some(style::dim(theme)),
                ..container::Style::default()
            })
            .into()
    } else {
        line
    }
}

/// SCHEDULED and DEADLINE chips; red when past on an open item.
fn date_chips<'a>(h: &Heading, doc: &Document, today: NaiveDate) -> Vec<Element<'a, Message>> {
    planning_chips(
        is_done(h, doc),
        h.planning.scheduled.as_ref(),
        h.planning.deadline.as_ref(),
        today,
    )
}

/// The chips for `scheduled` and `deadline`.
fn planning_chips<'a>(
    done: bool,
    scheduled: Option<&Timestamp>,
    deadline: Option<&Timestamp>,
    today: NaiveDate,
) -> Vec<Element<'a, Message>> {
    let dated = |label: &str, ts: &Timestamp| {
        let late = !done && ts.date < today;
        chip(
            format!("{label} {}", short_date(ts, today)),
            if late { Chip::Overdue } else { Chip::Date },
        )
    };
    let mut out = Vec::new();
    if let Some(s) = scheduled {
        out.push(dated("Scheduled", s));
    }
    if let Some(d) = deadline {
        out.push(dated("Due", d));
    }
    out
}

/// Events: the dedicated timestamp line, else the first stamp in the body.
fn event_chips<'a>(h: &Heading, today: NaiveDate) -> Vec<Element<'a, Message>> {
    let events = if h.dedicated_timestamps.is_empty() {
        h.active_timestamps.iter().take(1).collect::<Vec<_>>()
    } else {
        h.dedicated_timestamps.iter().collect()
    };
    events
        .into_iter()
        .map(|e| chip(short_date(e, today), Chip::Date))
        .collect()
}

/// `Nov 23`, `Nov 23 09:00`, `Nov 23, 2027`.
fn short_date(ts: &Timestamp, today: NaiveDate) -> String {
    let mut s = if ts.date.year() == today.year() {
        ts.date.format("%b %-d").to_string()
    } else {
        ts.date.format("%b %-d, %Y").to_string()
    };
    if let Some(t) = ts.time {
        s.push(' ');
        s.push_str(&t.format("%H:%M").to_string());
    }
    if ts.repeats() {
        s.push_str(" ↻");
    }
    s
}

pub(crate) fn chip<'a>(label: String, kind: Chip) -> Element<'a, Message> {
    container(text(label).size(11).font(bold()))
        .padding([1, 6])
        .style(move |t| style::chip(t, kind))
        .into()
}

/// The local time now as hours: 10.5 is 10:30.
fn now_hours() -> f32 {
    use chrono::Timelike;
    let t = chrono::Local::now().time();
    #[allow(clippy::cast_precision_loss)]
    let h = t.hour() as f32 + t.minute() as f32 / 60.0;
    h
}

pub(crate) fn placeholder(msg: &str) -> Element<'_, Message> {
    container(text(msg).size(14).style(dim)).center(Fill).into()
}

pub(crate) fn dim(theme: &Theme) -> text::Style {
    text::Style {
        color: Some(style::dim(theme)),
    }
}

pub(crate) fn bold() -> Font {
    Font {
        weight: font::Weight::Bold,
        ..Font::DEFAULT
    }
}

fn depth_width(depth: usize) -> f32 {
    // Precision loss is irrelevant for an indent of a few levels.
    #[allow(clippy::cast_precision_loss)]
    let d = depth as f32;
    d * 16.0
}

/// The rename field's widget id.
const RENAME_INPUT: &str = "rename-file";

/// The height of a row in the sidebar's file list: fixed, so the list
/// knows how many fit (S18 R3).
const SIDEBAR_ROW: f32 = 28.0;

fn indent(depth: usize, step: f32) -> iced::Padding {
    #[allow(clippy::cast_precision_loss)]
    let d = depth as f32;
    iced::Padding {
        top: 4.0,
        bottom: 4.0,
        left: 6.0 + d * step,
        right: 6.0,
    }
}

/// `a/./b/../c.org` → `a/c.org`.
fn normalize(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for p in path.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(p),
        }
    }
    parts.join("/")
}

/// Opens a web or mail link with the system handler. The opener is waited
/// for on a thread of its own, so it doesn't linger as a zombie.
fn open_externally(target: &str) -> std::io::Result<()> {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener)
        .arg(target)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|mut child| {
            std::thread::spawn(move || drop(child.wait()));
        })
}

/// A heading's fold button: a 16 px chevron in a 20 px target (S04 R9,
/// UX review F5), or a gap the same width.
fn fold_toggle<'a>(r: &outline::Row) -> Element<'a, Message> {
    if r.has_children {
        with_hint(
            button(icons::view(
                if r.folded {
                    &icons::CHEVRON_RIGHT
                } else {
                    &icons::CHEVRON_DOWN
                },
                16.0,
                false,
            ))
            .on_press(Message::ToggleFold(r.index))
            .padding(2)
            .style(button::text)
            .width(20)
            .height(20),
            if r.folded {
                "Show what is under this heading"
            } else {
                "Hide what is under this heading"
            },
        )
    } else {
        space::horizontal().width(20).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use blossom_core::Keywords;
    use blossom_core::render::Block;
    use blossom_vault::ops::Change;
    use iced::widget::text_editor::Motion;

    fn app() -> App {
        let template = OpenVault::new(PathBuf::new(), &blossom_vault::config::Config::default());
        App::new(
            None,
            template,
            NaiveDate::from_ymd_opt(2026, 11, 23).unwrap(),
            None,
            (Config::default(), None),
        )
        .0
    }

    /// The appearance in the config at `path`.
    fn saved(path: &Path) -> Settings {
        Settings::from_all(&Config::load(path).unwrap()).0
    }

    #[test]
    fn hand_edits_to_the_config_apply_while_running() {
        use crate::style::ModeChoice;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        edit::create(&path).unwrap();
        let mut a = app();
        a.config_path = Some(path.clone());
        a.root = Some(PathBuf::from("/v"));
        let _ = a.update(Message::Setting(Setting::Mode(ModeChoice::Dark)));
        // The app's own write changes nothing more when it's read back.
        let _ = a.update(Message::ConfigChanged);
        assert_eq!(a.settings.mode, ModeChoice::Dark);
        assert!(a.pending.is_none() && a.log.last_text().is_none());
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(
            &path,
            text.replace("\nmode = \"dark\"", "\nmode = \"light\"")
                .replace("# colours = \"blossom\"", "colours = \"gray\"")
                .replace("# inbox = \"inbox.org\"", "inbox = \"in.org\""),
        )
        .unwrap();
        let _ = a.update(Message::ConfigChanged);
        assert_eq!(
            (a.settings.mode, a.settings.colours),
            (ModeChoice::Light, Colours::Gray)
        );
        // The inbox changed: the vault is reopened with it.
        assert_eq!(a.template.templates[0].file, "in.org");
        assert_eq!(
            a.pending.as_ref().map(|o| o.root.clone()),
            Some(PathBuf::from("/v"))
        );
        // A file that doesn't parse leaves everything as it was.
        std::fs::write(&path, "colours = \n").unwrap();
        let _ = a.update(Message::ConfigChanged);
        assert_eq!(a.settings.colours, Colours::Gray);
        assert!(a.log.last_text().unwrap().starts_with("Settings: "));
        // A bad value gives the default and says so.
        std::fs::write(&path, "[appearance]\ncolours = \"teal\"\n").unwrap();
        let _ = a.update(Message::ConfigChanged);
        assert_eq!(a.settings.colours, Colours::Blossom);
        assert!(a.log.last_text().unwrap().contains("teal"));
    }

    #[test]
    fn a_settings_section_resets_to_its_defaults() {
        // S10 R9 (UX review F16).
        use crate::settings_panel::Section;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        edit::create(&path).unwrap();
        let mut a = app();
        a.config_path = Some(path.clone());
        let _ = a.update(Message::Setting(Setting::Open));
        let _ = a.update(Message::Setting(Setting::Colours(Colours::Gray)));
        let _ = a.update(Message::Setting(Setting::Mode(style::ModeChoice::Dark)));
        assert_eq!(a.settings.colours, Colours::Gray);
        let _ = a.update(Message::Setting(Setting::Reset(Section::Appearance)));
        assert_eq!(a.settings.colours, Colours::Blossom);
        assert_eq!(a.settings.mode, style::ModeChoice::System);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            !text.contains("\ncolours = ") && !text.contains("\nmode = "),
            "{text}"
        );
        assert!(Section::Notes.keys().is_none(), "no default notes folder");
        // Delete stands apart in the menus (S19 R7).
        let a = loaded("* TODO one\n");
        let items = a.menu_items(&menu::Target::Heading(0));
        let last = items.last().unwrap();
        assert!(last.label == "Delete" && last.danger);
        assert_eq!(items.iter().filter(|i| i.danger).count(), 1);
    }

    #[test]
    fn the_settings_panel_writes_a_custom_model() {
        // S16 R9, R10.
        use crate::settings_panel::ModelChoice;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        edit::create(&path).unwrap();
        let mut a = app();
        a.config_path = Some(path.clone());
        a.root = Some(PathBuf::from("/v"));
        let _ = a.update(Message::Setting(Setting::Open));
        // Every built-in model is offered, then Custom and Server.
        let offered = ModelChoice::offered();
        if cfg!(feature = "builtin-model") {
            assert_eq!(offered.len(), blossom_semantic::Model::ALL.len() + 2);
        }
        let _ = a.update(Message::Setting(Setting::Model(ModelChoice::Custom)));
        let _ = a.update(Message::Setting(Setting::CustomPath(
            " ~/models/mine ".into(),
        )));
        let _ = a.update(Message::Setting(Setting::QueryPrefix("query: ".into())));
        let _ = a.update(Message::Setting(Setting::ApplyCustom));
        let c = Config::load(&path).unwrap().semantic;
        assert_eq!(
            (
                c.model.as_deref(),
                c.custom_path.as_deref(),
                c.query_prefix.as_deref(),
                c.passage_prefix
            ),
            (Some("custom"), Some("~/models/mine"), Some("query: "), None)
        );
        let _ = a.view();
        assert_eq!(
            ModelChoice::from_config(Some("english-base")),
            Some(ModelChoice::Builtin(blossom_semantic::Model::EnglishBase))
        );
    }

    #[test]
    fn the_settings_panel_writes_import_choices() {
        // S20 R15: the summary model, its server, and Reset.
        use crate::settings_panel::{ImportSetting, Section, SummaryChoice};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        edit::create(&path).unwrap();
        let mut a = app();
        a.config_path = Some(path.clone());
        a.template.data_dir = Some(dir.path().to_path_buf());
        let import = |m| Message::Setting(Setting::Import(m));
        let _ = a.update(Message::Setting(Setting::Open));
        let _ = a.update(Message::Setting(Setting::Section(Section::Import)));
        let _ = a.view();
        // No choice written: the default model.
        assert_eq!(
            SummaryChoice::from_config(a.config.import.summary.as_deref(), Some(dir.path())),
            Some(SummaryChoice::Builtin(
                blossom_semantic::SummaryModel::Gemma4
            ))
        );
        let _ = a.update(import(ImportSetting::Summary(SummaryChoice::Server)));
        assert_eq!(
            Config::load(&path).unwrap().import.summary.as_deref(),
            Some("server")
        );
        // Typing writes nothing until applied; an empty field is unset.
        let _ = a.update(import(ImportSetting::Server("http://box:11434/v1".into())));
        let _ = a.update(import(ImportSetting::ServerModel(" ".into())));
        assert_eq!(Config::load(&path).unwrap().import.server, None);
        let _ = a.update(import(ImportSetting::ApplyServer));
        let c = Config::load(&path).unwrap().import;
        assert_eq!(
            (c.server.as_deref(), c.server_model),
            (Some("http://box:11434/v1"), None)
        );
        let _ = a.view();
        let _ = a.update(import(ImportSetting::Summary(SummaryChoice::Off)));
        assert_eq!(a.config.import.summary.as_deref(), Some("off"));
        // How scans are read (S20 R13).
        let _ = a.update(import(ImportSetting::Ocr(
            blossom_semantic::ocr::OcrChoice::Tesseract,
        )));
        assert_eq!(
            Config::load(&path).unwrap().import.ocr.as_deref(),
            Some("tesseract")
        );
        let _ = a.view();
        // A download's progress and end; one that was cancelled says so.
        a.summary_download = Some(SummaryDownload {
            done: 0,
            total: 1933,
            cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        });
        let _ = a.update(import(ImportSetting::Progress(120, 1933)));
        assert_eq!(a.summary_download.as_ref().map(|d| d.done), Some(120));
        let _ = a.update(import(ImportSetting::Summary(SummaryChoice::Builtin(
            blossom_semantic::SummaryModel::Lfm2,
        ))));
        let _ = a.view();
        let _ = a.update(import(ImportSetting::Cancel));
        let _ = a.update(import(ImportSetting::Downloaded(Err("stopped".into()))));
        assert!(a.summary_download.is_none());
        // Reset clears [import]: the defaults again.
        let _ = a.update(Message::Setting(Setting::Reset(Section::Import)));
        let c = Config::load(&path).unwrap().import;
        assert_eq!((c.summary, c.server), (None, None));
    }

    #[test]
    fn the_settings_panel_writes_search_choices() {
        use crate::settings_panel::{ModelChoice, Section};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        edit::create(&path).unwrap();
        let mut a = app();
        a.config_path = Some(path.clone());
        a.root = Some(PathBuf::from("/v"));
        let _ = a.update(Message::Setting(Setting::Open));
        let _ = a.update(Message::Setting(Setting::Section(Section::Search)));
        assert_eq!(a.settings_panel.as_ref().unwrap().section, Section::Search);
        let _ = a.update(Message::Setting(Setting::Model(ModelChoice::Server)));
        // Written, applied, and the vault reopened with it.
        assert_eq!(
            Config::load(&path).unwrap().semantic.model.as_deref(),
            Some("server")
        );
        assert_eq!(a.template.semantic.model.as_deref(), Some("server"));
        assert!(a.pending.is_some());
        // Typing writes nothing until applied; an empty field is unset.
        let _ = a.update(Message::Setting(Setting::Server(
            "http://box:11434/v1".into(),
        )));
        let _ = a.update(Message::Setting(Setting::ServerModel("  ".into())));
        assert_eq!(Config::load(&path).unwrap().semantic.server, None);
        let _ = a.update(Message::Setting(Setting::ApplyServer));
        let c = Config::load(&path).unwrap().semantic;
        assert_eq!(
            (c.server.as_deref(), c.server_model),
            (Some("http://box:11434/v1"), None)
        );
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("\n# server_model = \"nomic-embed-text\"\n"),
            "{text}"
        );
        // Reopening the panel fills the fields from the config.
        let _ = a.update(Message::Setting(Setting::Close));
        let _ = a.update(Message::Setting(Setting::Open));
        assert_eq!(
            a.settings_panel.as_ref().unwrap().server,
            "http://box:11434/v1"
        );
        assert!(a.settings_view().is_some());
    }

    #[test]
    fn the_top_bar_searches_and_hides_the_sidebar() {
        let mut a = app();
        a.root = Some(PathBuf::from("/v"));
        assert!(a.sidebar);
        let _ = a.update(Message::ToggleSidebar);
        assert!(!a.sidebar);
        let _ = a.view();
        let _ = a.update(Message::ToggleSidebar);
        assert!(a.sidebar);
        // Typing in the field shows the search screen for it.
        assert_eq!(a.view, View::Files);
        let _ = a.update(Message::SearchInput("t.work".into()));
        assert_eq!((a.view, a.search_input.as_str()), (View::Search, "t.work"));
        let _ = a.view();
    }

    #[test]
    fn new_file_form_creates_and_opens_the_file() {
        use blossom_vault::ops::{Change, Outcome};
        let mut a = app();
        a.root = Some(PathBuf::from("/v"));
        a.files = Arc::new(vec![FileInfo {
            path: "inbox.org".into(),
            headings: 0,
            open_tasks: 0,
            conflict: false,
            modified_ns: 0,
        }]);
        a.sidebar = false;
        let _ = a.update(Message::NewFile(NewFileMsg::Open));
        assert!(a.sidebar, "the form is in the sidebar");
        // An existing name isn't created.
        let _ = a.update(Message::NewFile(NewFileMsg::Name("Inbox".into())));
        let _ = a.update(Message::NewFile(NewFileMsg::Create));
        assert_eq!(a.awaiting, Awaiting::Nothing);
        assert!(a.log.last_text().unwrap().contains("exists"));
        let _ = a.view();
        let _ = a.update(Message::NewFile(NewFileMsg::Name("work/garden".into())));
        let _ = a.update(Message::NewFile(NewFileMsg::Title("Garden".into())));
        let _ = a.update(Message::NewFile(NewFileMsg::Create));
        assert_eq!(a.awaiting, Awaiting::NewFile);
        let _ = a.update(Message::Worker(Event::Done(Arc::new(Outcome {
            changes: vec![Change {
                path: "work/garden.org".into(),
                before: None,
                after: "#+TITLE: Garden\n".into(),
                removed: false,
            }],
            path: "work/garden.org".into(),
            heading: None,
            line: 1,
            message: "Created work/garden.org".into(),
        }))));
        assert!(a.new_file.is_none());
        assert_eq!(
            a.file.as_ref().map(|f| f.path.as_str()),
            Some("work/garden.org")
        );
        assert!(a.log.can_undo(), "with undo");
        // Cancel closes the form.
        let _ = a.update(Message::NewFile(NewFileMsg::Open));
        let _ = a.update(Message::NewFile(NewFileMsg::Cancel));
        assert!(a.new_file.is_none());
    }

    #[test]
    fn the_agenda_moves_remembers_its_layout_and_follows_its_settings() {
        use crate::agenda::{AgendaMsg, Scope};
        use crate::settings_panel::{Hour, Section};
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.toml");
        edit::create(&config).unwrap();
        let state = dir.path().join("state.toml");
        let mut a = loaded("* one\n").with_state(Some(state.clone()));
        a.config_path = Some(config.clone());
        let _ = a.update(Message::ShowAgenda);
        assert_eq!(a.view, View::Agenda);
        // Every scope draws, with a calendar or while it loads.
        let today = a.today;
        let notes: Vec<blossom_index::Note> = blossom_index::records(
            "a.org",
            &Document::parse(
                "* TODO Plan [1/2]\nSCHEDULED: <2026-11-01 Sun> DEADLINE: <2026-12-24 Thu>\n\
                 * Meet\n<2026-11-27 Fri 10:00>\n* TODO Due\nDEADLINE: <2026-11-20 Fri>\n",
                Keywords::default(),
            ),
            &Keywords::default(),
            0,
        )
        .into_iter()
        .map(blossom_index::Note::from)
        .collect();
        for scope in Scope::ALL {
            let _ = a.update(Message::Agenda(AgendaMsg::Scope(scope)));
            let _ = a.view();
            let (from, to) = a.agenda_place.fetch(&a.settings.agenda);
            let cal = blossom_index::calendar::build(&notes, from, to, today);
            let _ = a.update(Message::Worker(Event::Agenda(Arc::new(cal))));
            let _ = a.view();
        }
        let _ = a.update(Message::Agenda(AgendaMsg::Scope(Scope::Month)));
        let _ = a.update(Message::Agenda(AgendaMsg::ToggleTimeline));
        // S06 R9: the month strip folds too, and is remembered.
        let _ = a.update(Message::Agenda(AgendaMsg::ToggleMonths));
        let _ = a.view();
        // S29 R3: so is the dragged border.
        let _ = a.update(Message::Agenda(AgendaMsg::Bars(Some(90.0))));
        assert_eq!(State::load(&state).agenda_bars, None, "still dragging");
        let _ = a.update(Message::Agenda(AgendaMsg::BarsDone));
        assert_eq!(State::load(&state).agenda_bars, Some(90));
        let _ = a.update(Message::Agenda(AgendaMsg::Next));
        assert_ne!(a.agenda_place.anchor, today);
        let _ = a.update(Message::Agenda(AgendaMsg::Today));
        assert_eq!(a.agenda_place.anchor, today);
        let saved = State::load(&state);
        assert_eq!(
            (
                saved.agenda_scope,
                saved.timeline_closed,
                saved.months_closed
            ),
            (Scope::Month, true, true)
        );
        // A new run starts where this one left off.
        let b = app().with_state(Some(state));
        assert_eq!(b.agenda_place.scope, Scope::Month);
        assert!(!b.agenda_place.timeline && !b.agenda_place.months);
        // The Settings panel's Agenda section writes [agenda].
        let _ = a.update(Message::Setting(Setting::Open));
        let _ = a.update(Message::Setting(Setting::Section(Section::Agenda)));
        let _ = a.view();
        let _ = a.update(Message::Setting(Setting::WeekStart(
            crate::agenda::prefs::WeekStart::Monday,
        )));
        let _ = a.update(Message::Setting(Setting::WorkStart(Hour(9))));
        let _ = a.update(Message::Setting(Setting::WorkEnd(Hour(9))));
        assert_eq!(a.settings.agenda.work, (8, 9));
        let _ = a.update(Message::Setting(Setting::AddZone("Asia/Tokyo".into())));
        let _ = a.update(Message::Setting(Setting::AddZone("Asia/Tokyo".into())));
        let _ = a.update(Message::Setting(Setting::AddZone("Nowhere".into())));
        let c = Config::load(&config).unwrap().agenda;
        assert_eq!(c.week_start.as_deref(), Some("monday"));
        assert_eq!(c.working_hours.as_deref(), Some("08:00-09:00"));
        assert_eq!(c.time_zones, ["Asia/Tokyo"]);
        let _ = a.update(Message::Setting(Setting::RemoveZone(0)));
        assert_eq!(
            Config::load(&config).unwrap().agenda.time_zones,
            Vec::<String>::new()
        );
    }

    #[test]
    fn the_agenda_shows_the_chosen_files_and_remembers_them() {
        use crate::agenda::AgendaMsg;
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state.toml");
        let mut a = loaded("* one\n").with_state(Some(state.clone()));
        a.root = Some(dir.path().to_path_buf());
        a.files = Arc::new(
            ["a.org", "b.org"]
                .map(|p| FileInfo {
                    path: p.into(),
                    headings: 0,
                    open_tasks: 0,
                    conflict: false,
                    modified_ns: 0,
                })
                .to_vec(),
        );
        let _ = a.update(Message::ShowAgenda);
        let notes: Vec<blossom_index::Note> = ["a.org", "b.org"]
            .iter()
            .flat_map(|p| {
                blossom_index::records(
                    p,
                    &Document::parse("* Meet\n<2026-11-27 Fri 10:00>\n", Keywords::default()),
                    &Keywords::default(),
                    0,
                )
            })
            .map(blossom_index::Note::from)
            .collect();
        let day = NaiveDate::from_ymd_opt(2026, 11, 27).unwrap();
        let cal = blossom_index::calendar::build(&notes, day, day, day);
        let _ = a.update(Message::Worker(Event::Agenda(Arc::new(cal))));
        let shown = |a: &App| a.agenda_shown.as_ref().unwrap().on(day).len();
        assert_eq!(shown(&a), 2);
        let _ = a.update(Message::Agenda(AgendaMsg::FilesMenu));
        assert!(a.agenda_place.menu);
        let _ = a.view();
        let _ = a.update(Message::Agenda(AgendaMsg::File("a.org".into(), false)));
        assert_eq!(shown(&a), 1);
        assert_eq!(a.agenda_files(), Some(&["b.org".to_string()][..]));
        // Remembered for this folder.
        let b = app().with_state(Some(state.clone()));
        assert_eq!(
            b.state.agenda_files(dir.path()),
            Some(&["b.org".to_string()][..])
        );
        // Ticking it again is all files once more; none is none.
        let _ = a.update(Message::Agenda(AgendaMsg::File("a.org".into(), true)));
        assert_eq!((a.agenda_files(), shown(&a)), (None, 2));
        let _ = a.update(Message::Agenda(AgendaMsg::AllFiles(false)));
        assert_eq!(a.agenda_shown.as_ref().unwrap().on(day), []);
        let _ = a.view();
        let _ = a.update(Message::Agenda(AgendaMsg::AllFiles(true)));
        assert_eq!(shown(&a), 2);
        // Esc closes the menu.
        let _ = a.update(Message::Key(keyboard::Event::KeyPressed {
            key: Key::Named(keyboard::key::Named::Escape),
            modified_key: Key::Named(keyboard::key::Named::Escape),
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            text: None,
            repeat: false,
        }));
        assert!(!a.agenda_place.menu);
    }

    #[test]
    fn the_agenda_answers_the_keyboard() {
        use crate::agenda::{AgendaMsg, Scope, Target};
        use keyboard::key::Named;
        let mut a = loaded("* one\n");
        let _ = a.update(Message::ShowAgenda);
        let _ = a.update(Message::Agenda(AgendaMsg::Scope(Scope::Week)));
        let today = a.today;
        let text = format!(
            "* TODO Plan\nSCHEDULED: <{0}> DEADLINE: <{1}>\n* Meet\n<{0} 10:00>\n* TODO Call\nDEADLINE: <{0}>\n",
            today.format("%Y-%m-%d %a"),
            (today + chrono::Days::new(30)).format("%Y-%m-%d %a"),
        );
        let notes: Vec<blossom_index::Note> = blossom_index::records(
            "a.org",
            &Document::parse(&text, Keywords::default()),
            &Keywords::default(),
            0,
        )
        .into_iter()
        .map(blossom_index::Note::from)
        .collect();
        let (from, to) = a.agenda_place.fetch(&a.settings.agenda);
        let cal = blossom_index::calendar::build(&notes, from, to, today);
        let _ = a.update(Message::Worker(Event::Agenda(Arc::new(cal))));
        let press = |a: &mut App, key: Named, modifiers: keyboard::Modifiers| {
            let _ = a.update(Message::Key(keyboard::Event::KeyPressed {
                key: Key::Named(key),
                modified_key: Key::Named(key),
                physical_key: keyboard::key::Physical::Unidentified(
                    keyboard::key::NativeCode::Unidentified,
                ),
                location: keyboard::Location::Standard,
                modifiers,
                text: None,
                repeat: false,
            }));
        };
        let none = keyboard::Modifiers::empty();
        // Tab: the timeline's bar, then today's untimed item, then the timed one.
        press(&mut a, Named::Tab, none);
        assert_eq!(a.agenda_place.focus, Some(Target::Span(0)));
        press(&mut a, Named::ArrowDown, none);
        let call = a.agenda_place.focus;
        assert!(matches!(call, Some(Target::Item(d, _)) if d == today));
        press(&mut a, Named::Tab, none);
        press(&mut a, Named::Tab, keyboard::Modifiers::SHIFT);
        assert_eq!(a.agenda_place.focus, call);
        // Up from the first wraps to the last.
        press(&mut a, Named::ArrowUp, none);
        press(&mut a, Named::ArrowUp, none);
        let last = a.agenda_place.focus;
        assert!(matches!(last, Some(Target::Item(..))));
        // Enter shows the card (and it draws); Esc hides it, then the highlight.
        press(&mut a, Named::Enter, none);
        assert!(a.agenda_place.card);
        let _ = a.view();
        press(&mut a, Named::Escape, none);
        assert!(!a.agenda_place.card && a.agenda_place.focus.is_some());
        press(&mut a, Named::Escape, none);
        assert_eq!(a.agenda_place.focus, None);
        // Enter, Enter: the card, then the heading opens.
        press(&mut a, Named::Enter, none);
        assert_eq!(a.agenda_place.focus, Some(Target::Span(0)));
        press(&mut a, Named::Enter, none);
        assert_eq!(a.view, View::Files);
        assert_eq!(a.agenda_place.focus, None);
    }

    #[test]
    fn a_folder_opens_on_its_last_file_else_the_inbox() {
        let dir = tempfile::tempdir().unwrap();
        let state_path = dir.path().join("state.toml");
        let infos = |paths: &[&str]| {
            Arc::new(
                paths
                    .iter()
                    .map(|p| FileInfo {
                        path: (*p).into(),
                        headings: 0,
                        open_tasks: 0,
                        conflict: false,
                        modified_ns: 0,
                    })
                    .collect::<Vec<_>>(),
            )
        };
        let open = |a: &mut App, files: &[&str]| {
            let _ = a.update(Message::Worker(Event::Opened(PathBuf::from("/v"))));
            let _ = a.update(Message::Worker(Event::Files(infos(files))));
        };
        // First time: the inbox.
        let mut a = app().with_state(Some(state_path.clone()));
        open(&mut a, &["inbox.org", "work.org"]);
        assert_eq!(a.file.as_ref().map(|f| f.path.as_str()), Some("inbox.org"));
        // Choosing another file is remembered for next time.
        let _ = a.update(Message::SelectFile("work.org".into()));
        let mut a = app().with_state(Some(state_path.clone()));
        open(&mut a, &["inbox.org", "work.org"]);
        assert_eq!(a.file.as_ref().map(|f| f.path.as_str()), Some("work.org"));
        // A later file list (after a save) doesn't switch files.
        let _ = a.update(Message::SelectFile("inbox.org".into()));
        let _ = a.update(Message::Worker(Event::Files(infos(&[
            "inbox.org",
            "work.org",
        ]))));
        assert_eq!(a.file.as_ref().map(|f| f.path.as_str()), Some("inbox.org"));
        // Neither there: nothing opens.
        let mut a = app().with_state(Some(state_path));
        open(&mut a, &["notes.org"]);
        assert!(a.file.is_none());
    }

    #[test]
    fn a_folder_opened_in_the_app_is_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        edit::create(&path).unwrap();
        let mut a = app();
        a.config_path = Some(path.clone());
        let notes = dir.path().join("notes");
        let _ = a.update(Message::Picked(Some(notes.clone())));
        let config = Config::load(&path).unwrap();
        assert_eq!(config.vault.as_deref(), Some(notes.to_str().unwrap()));
        assert_eq!(
            a.pending.as_ref().map(|o| o.root.clone()),
            Some(notes.clone())
        );
        // Reading the app's own write back doesn't open it again.
        a.pending = None;
        let _ = a.update(Message::ConfigChanged);
        assert!(a.pending.is_none());
        // A hand edit to `vault` opens the new folder.
        let other = dir.path().join("other");
        edit::apply(
            &path,
            &[edit::Change::set(None, "vault", other.to_str().unwrap())],
        )
        .unwrap();
        let _ = a.update(Message::ConfigChanged);
        assert_eq!(a.pending.as_ref().map(|o| o.root.clone()), Some(other));
    }

    #[test]
    fn theme_follows_the_system_unless_chosen() {
        use crate::style::ModeChoice;
        let mut a = app();
        assert!(a.theme().is_none(), "system mode not known yet");
        let _ = a.update(Message::Mode(Mode::Dark));
        assert_eq!(a.mode(), Mode::Dark);
        let _ = a.update(Message::Setting(Setting::Mode(ModeChoice::Light)));
        let _ = a.update(Message::Mode(Mode::Dark));
        assert_eq!(a.mode(), Mode::Light);
        let _ = a.update(Message::Setting(Setting::Colours(Colours::Gray)));
        assert_eq!(a.theme().map(|t| t.to_string()), Some("Gray Light".into()));
        let _ = a.update(Message::Setting(Setting::Mode(ModeChoice::System)));
        assert_eq!(a.mode(), Mode::Dark);
    }

    #[test]
    fn font_choices_reach_the_read_view_and_are_saved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut a = app();
        a.config_path = Some(path.clone());
        assert_eq!(a.ink().body, Font::DEFAULT);
        assert_eq!(a.ink().code, Font::MONOSPACE);
        let _ = a.update(Message::Setting(Setting::ReadFont(fonts::Choice(Some(
            "Inter".into(),
        )))));
        let _ = a.update(Message::Setting(Setting::ReadSize(18)));
        let _ = a.update(Message::Setting(Setting::EditorFont(fonts::Choice(Some(
            "Fira Code".into(),
        )))));
        let ink = a.ink();
        assert_eq!(ink.body.family, iced::font::Family::Name("Inter"));
        assert_eq!(ink.code.family, iced::font::Family::Name("Fira Code"));
        assert_eq!(ink.size, 18);
        assert_eq!(saved(&path), a.settings);
        let _ = a.update(Message::Setting(Setting::ReadFont(fonts::Choice(None))));
        assert_eq!(a.ink().body, Font::DEFAULT);
    }

    #[test]
    fn appearance_choices_are_saved_and_escape_closes_the_panel() {
        use crate::style::ModeChoice;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut a = app();
        a.config_path = Some(path.clone());
        let _ = a.update(Message::Setting(Setting::Open));
        assert!(a.settings_panel.is_some());
        let _ = a.update(Message::Setting(Setting::Colours(Colours::Solarized)));
        let _ = a.update(Message::Setting(Setting::Mode(ModeChoice::Dark)));
        assert_eq!(saved(&path), a.settings);
        let _ = a.update(Message::Key(keyboard::Event::KeyPressed {
            key: Key::Named(keyboard::key::Named::Escape),
            modified_key: Key::Named(keyboard::key::Named::Escape),
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            text: None,
            repeat: false,
        }));
        assert!(a.settings_panel.is_none());
    }

    fn doc(s: &str) -> Arc<Document> {
        Arc::new(Document::parse(s, Keywords::default()))
    }

    fn rev(n: u64) -> Revision {
        Revision {
            mtime_ns: n,
            size: n,
        }
    }

    /// Loads `text` as `a.org` at revision 1.
    fn loaded(text: &str) -> App {
        let mut a = app();
        let _ = a.update(Message::Worker(Event::Opened(PathBuf::from("/v"))));
        let _ = a.update(Message::SelectFile("a.org".into()));
        let _ = a.update(Message::Worker(Event::Document(
            "a.org".into(),
            doc(text),
            rev(1),
        )));
        a
    }

    fn text_of(a: &App) -> String {
        a.file
            .as_ref()
            .unwrap()
            .doc
            .as_ref()
            .unwrap()
            .text()
            .to_string()
    }

    #[test]
    fn arrows_walk_through_the_results() {
        // S16 R5, R6.
        let mut a = loaded("* one\n* two\n");
        let _ = a.update(Message::ShowSearch);
        let _ = a.update(Message::SearchInput("o".into()));
        let d = doc("* one\n* two\n");
        let notes: Vec<blossom_index::Note> =
            blossom_index::records("a.org", &d, &Keywords::default(), 0)
                .into_iter()
                .map(blossom_index::Note::from)
                .collect();
        let _ = a.update(Message::Worker(Event::Search(Arc::new(SearchResults {
            query: "o".into(),
            notes,
            ..SearchResults::default()
        }))));
        let sel = |a: &App| a.file.as_ref().unwrap().selected;
        // Nothing shown yet: ↓ shows the first result.
        a.file.as_mut().unwrap().selected = Selected::Nothing;
        let _ = a.update(key(keyboard::key::Named::ArrowDown));
        assert_eq!((a.view, sel(&a)), (View::Search, Selected::Heading(0)));
        let _ = a.update(key(keyboard::key::Named::ArrowDown));
        assert_eq!(sel(&a), Selected::Heading(1));
        let _ = a.update(key(keyboard::key::Named::ArrowDown));
        assert_eq!(sel(&a), Selected::Heading(0), "round the end");
        let _ = a.update(key(keyboard::key::Named::ArrowUp));
        assert_eq!(sel(&a), Selected::Heading(1));
        let _ = a.view();
        let _ = a.update(key(keyboard::key::Named::Escape));
        assert_eq!(a.view, View::Files);
        // Picking a file in the sidebar leaves search too.
        let _ = a.update(Message::ShowSearch);
        let _ = a.update(Message::SelectFile("a.org".into()));
        assert_eq!(a.view, View::Files);
    }

    #[test]
    fn search_screen_keeps_only_current_results() {
        let mut a = loaded("* one\n");
        let _ = a.update(Message::ShowSearch);
        assert_eq!(a.view, View::Search);
        let _ = a.update(Message::SearchInput("on".into()));
        let _ = a.update(Message::SearchInput("one ".into()));
        let results = |q: &str| {
            Message::Worker(Event::Search(Arc::new(SearchResults {
                query: q.into(),
                ..SearchResults::default()
            })))
        };
        // Results for earlier typing are dropped; the trimmed query matches.
        let _ = a.update(results("on"));
        assert!(a.search.is_none());
        let _ = a.update(results("one"));
        assert_eq!(a.search.as_ref().unwrap().query, "one");
        // By meaning: only results by meaning count.
        let _ = a.update(Message::SearchMeaning(true));
        assert!(a.search.is_none(), "words results are dropped");
        let _ = a.update(results("one"));
        assert!(a.search.is_none());
        let _ = a.update(Message::Worker(Event::Search(Arc::new(SearchResults {
            query: "one".into(),
            meaning: true,
            ..SearchResults::default()
        }))));
        assert!(a.search.as_ref().unwrap().meaning);
        let _ = a.update(Message::Worker(Event::Meaning(meaning::Status::Ready)));
        assert_eq!(a.meaning, Some(meaning::Status::Ready));
        // Opening a result keeps the results beside it (S16 R5); the
        // query stays; ✕ goes back to the file's headings (R6).
        let _ = a.update(Message::OpenHeading("a.org".into(), 0));
        assert_eq!(a.view, View::Search);
        assert_eq!(a.file.as_ref().unwrap().selected, Selected::Heading(0));
        assert_eq!(a.search_input, "one ");
        let _ = a.view();
        let _ = a.update(Message::CloseSearch);
        assert_eq!(a.view, View::Files);
    }

    #[test]
    fn welcome_opens_or_creates_the_typed_folder() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = app();
        assert_eq!(a.vault_input, "~/Notes");
        // A missing folder: flagged, then created and opened.
        let target = dir.path().join("Notes/work");
        let _ = a.update(Message::VaultInput(target.display().to_string()));
        assert!(!a.vault_exists);
        let _ = a.update(Message::OpenTyped);
        assert!(target.is_dir());
        assert_eq!(a.pending.as_ref().map(|o| &o.root), Some(&target));
        // An existing folder just opens.
        let _ = a.update(Message::VaultInput(target.display().to_string()));
        assert!(a.vault_exists);
        let _ = a.update(Message::OpenTyped);
        assert!(a.log.last_text().is_none());
        // A file in the way is reported.
        let file = dir.path().join("f");
        std::fs::write(&file, "").unwrap();
        let _ = a.update(Message::VaultInput(file.display().to_string()));
        assert!(!a.vault_exists);
        let _ = a.update(Message::OpenTyped);
        assert!(a.log.last_text().unwrap().starts_with("Couldn't create"));
    }

    fn type_text(a: &mut App, s: &str) {
        for c in s.chars() {
            let edit = if c == '\n' {
                Edit::Enter
            } else {
                Edit::Insert(c)
            };
            let _ = a.update(Message::EditorAction(Action::Edit(edit)));
        }
    }

    #[test]
    fn enter_keeps_the_search_and_clears_the_field() {
        // S24 R6, R7.
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state.toml");
        let mut a =
            loaded("* one :garden:\nSCHEDULED: <2026-11-30 Mon>\n").with_state(Some(state.clone()));
        let _ = a.update(Message::SearchInput("one".into()));
        assert_eq!(
            (a.search_input.as_str(), a.search_query.as_str()),
            ("one", "one")
        );
        let _ = a.update(Message::SubmitSearch);
        assert_eq!(
            (a.search_input.as_str(), a.search_query.as_str()),
            ("", "one")
        );
        assert_eq!(a.view, View::Search);
        assert_eq!(State::load(&state).searches, ["one"]);
        let _ = a.view();
        // A click on the header puts it back to change it.
        let _ = a.update(Message::EditQuery);
        assert_eq!(a.search_input, "one");
        // Emptied, ↑ brings back the last search.
        let _ = a.update(Message::SearchInput(String::new()));
        let _ = a.view();
        let _ = a.update(key(keyboard::key::Named::ArrowUp));
        assert_eq!(
            (a.search_input.as_str(), a.search_query.as_str()),
            ("one", "one")
        );
        // An earlier search runs as if typed and entered.
        let _ = a.update(Message::RunSearch("t.garden".into()));
        assert_eq!(
            (a.search_input.as_str(), a.search_query.as_str()),
            ("", "t.garden")
        );
        assert_eq!(a.state.searches, ["t.garden", "one"]);
        let _ = a.update(Message::Setting(Setting::ClearSearches));
        assert_eq!(State::load(&state).searches, Vec::<String>::new());
    }

    #[test]
    fn the_heading_list_sorts_filters_and_remembers() {
        // S21 R1, R4, R5.
        use crate::headings::{Show, Sort};
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state.toml");
        let mut a = loaded("* TODO a\n* DONE b\n* c\n").with_state(Some(state.clone()));
        assert_eq!(a.heading_sort(), Sort::File);
        assert!(!a.headings_flat());
        let _ = a.update(Message::SortHeadings(Sort::Status));
        assert_eq!(
            State::load(&state).heading_sort(Path::new("/v/a.org")),
            Sort::Status
        );
        assert!(a.headings_flat());
        let _ = a.view();
        // Chips toggle; All clears them.
        let _ = a.update(Message::FilterHeadings(Some(Show::Done)));
        let _ = a.update(Message::FilterHeadings(Some(Show::Todo)));
        let _ = a.update(Message::FilterHeadings(Some(Show::Done)));
        assert_eq!(
            a.arranging.filter.iter().copied().collect::<Vec<_>>(),
            [Show::Todo]
        );
        let _ = a.view();
        let _ = a.update(Message::FilterHeadings(None));
        assert!(a.arranging.filter.is_empty());
        // No dragging to nest in a flat list.
        a.hover_heading = Some(0);
        let _ = a.update(Message::Pointer(Pointer::Pressed));
        assert!(a.drag.is_none());
        let _ = a.update(Message::SortHeadings(Sort::File));
        let _ = a.update(Message::Pointer(Pointer::Pressed));
        assert!(a.drag.is_some());
        assert!(State::load(&state).heading_sort.is_empty());
    }

    #[test]
    fn code_blocks_from_the_toolbar_remember_their_language() {
        // S23 R1, R2.
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state.toml");
        let mut a = loaded("* one\nx = 1\ny = 2\n").with_state(Some(state.clone()));
        let _ = a.update(Message::Select(Selected::Heading(0)));
        let _ = a.update(Message::StartEditing);
        let select = |a: &mut App, from: usize, to: usize| {
            let ed = a.file.as_mut().unwrap().editor.as_mut().unwrap();
            ed.content.move_to(text_editor::Cursor {
                position: text_editor::Position {
                    line: to,
                    column: 5,
                },
                selection: Some(text_editor::Position {
                    line: from,
                    column: 0,
                }),
            });
        };
        select(&mut a, 1, 2);
        let _ = a.update(Message::CodeBlock("python".into()));
        assert_eq!(
            text_of(&a),
            "* one\n#+begin_src python\nx = 1\ny = 2\n#+end_src\n"
        );
        assert_eq!(State::load(&state).code_language.as_deref(), Some("python"));
        let _ = a.view();
        // The Code button over the block takes it away, and again puts it
        // back in the remembered language.
        select(&mut a, 1, 4);
        let _ = a.update(Message::Format(crate::format::Format::Code));
        assert_eq!(text_of(&a), "* one\nx = 1\ny = 2\n");
        select(&mut a, 1, 2);
        let _ = a.update(Message::Format(crate::format::Format::Code));
        assert_eq!(
            text_of(&a),
            "* one\n#+begin_src python\nx = 1\ny = 2\n#+end_src\n"
        );
        let _ = a.update(Message::CopyText("x = 1".into()));
    }

    #[test]
    fn an_import_gets_its_summary_in_the_background() {
        // S20 R11: the entry can be edited meanwhile; the summary goes in
        // as one undoable step; a stale or failed job doesn't touch it.
        let dir = tempfile::tempdir().unwrap();
        let mut a = loaded("* one\n");
        a.template.data_dir = Some(dir.path().to_path_buf());
        a.config.import.summary = Some("server".into());
        a.config.import.server = Some("http://127.0.0.1:9/v1".into());
        a.tags = Arc::new(vec![("finance".into(), 3)]);
        let prepared = |text: &str| {
            Message::Worker(Event::Prepared {
                file: "inbox.org".into(),
                prepared: Arc::new(blossom_vault::Prepared {
                    entry: "* Invoice 7\n:PROPERTIES:\n:SHA256: x\n:END:\n".into(),
                    title: "Invoice 7".into(),
                    kind: blossom_vault::ImportKind::Pdf,
                    text: text.into(),
                    problem: None,
                    sha256: String::new(),
                    scan: None,
                    written: vec!["attachments/inbox/invoice-7.pdf".into()],
                    fields: Vec::new(),
                }),
            })
        };
        // No text: nothing to summarise.
        let _ = a.update(prepared(" "));
        assert!(a.capture.as_ref().is_some_and(|c| c.summary.is_none()));
        let _ = a.update(Message::CaptureCancel);
        let _ = a.update(prepared("Invoice for hosting, EUR 1,240."));
        let pending = |a: &App| {
            let s = a.capture.as_ref().and_then(|c| c.summary.as_ref()).unwrap();
            (s.id, s.status(Instant::now()))
        };
        let (id, status) = pending(&a);
        assert!(status.starts_with("Summarising… ("), "{status}");
        let _ = a.view();
        // Typing meanwhile; a stale answer is ignored.
        a.capture
            .as_mut()
            .unwrap()
            .content
            .move_to(iced::widget::text_editor::Cursor {
                position: iced::widget::text_editor::Position { line: 4, column: 0 },
                selection: None,
            });
        a.capture.as_mut().unwrap().edit(Group::Single, |c| {
            c.perform(Action::Edit(Edit::Paste(Arc::new("Paid.".into()))));
            true
        });
        let summary = blossom_semantic::Summary {
            text: "An invoice for hosting.".into(),
            tags: vec!["finance".into()],
            ..Default::default()
        };
        let done = |r| crate::summaries::Outcome {
            read: None,
            summary: Some(r),
        };
        let _ = a.update(Message::Summarised(id + 1, done(Ok(summary.clone()))));
        assert!(a.capture.as_ref().unwrap().summary.is_some());
        let _ = a.update(Message::Summarised(id, done(Ok(summary))));
        let c = a.capture.as_mut().unwrap();
        assert!(c.summary.is_none());
        assert_eq!(
            c.entry(),
            "* Invoice 7 :finance:\n:PROPERTIES:\n:SHA256: x\n:END:\n\
             *Summary:* An invoice for hosting.\n\n-----\n\nPaid.\n"
        );
        // One step: undo takes the summary out, the typing stays.
        assert!(c.undo(false));
        assert_eq!(
            c.entry(),
            "* Invoice 7\n:PROPERTIES:\n:SHA256: x\n:END:\nPaid."
        );
        // A failure says why; discarding stops the job.
        let _ = a.update(Message::CaptureCancel);
        let _ = a.update(prepared("Another invoice."));
        let (id, _) = pending(&a);
        let cancel = a
            .capture
            .as_ref()
            .unwrap()
            .summary
            .as_ref()
            .unwrap()
            .cancel
            .clone();
        let _ = a.update(Message::Summarised(
            id,
            done(Err("the server didn't answer".into())),
        ));
        assert_eq!(pending(&a).1, "No summary: the server didn't answer");
        a.capture = None;
        assert!(cancel.load(std::sync::atomic::Ordering::Relaxed));
    }

    #[test]
    fn a_scanned_import_is_read_before_its_summary() {
        // S20 R13: the scan is read on the summary thread; once its text
        // is in, the scan's note leaves the entry with the summary, as one
        // step. Finding nothing says how to read other languages.
        let dir = tempfile::tempdir().unwrap();
        let mut a = loaded("* one\n");
        a.template.data_dir = Some(dir.path().to_path_buf());
        a.template.index_dir = Some(dir.path().join("index"));
        a.config.import.summary = Some("server".into());
        a.config.import.server = Some("http://127.0.0.1:9/v1".into());
        a.config.import.ocr = Some("builtin".into());
        let note = blossom_vault::ImportProblem::Scanned.note();
        let prepared = || {
            Message::Worker(Event::Prepared {
                file: "inbox.org".into(),
                prepared: Arc::new(blossom_vault::Prepared {
                    entry: format!("* Scan 1\n:PROPERTIES:\n:SHA256: abc\n:END:\n{note}\n"),
                    title: "Scan 1".into(),
                    kind: blossom_vault::ImportKind::Pdf,
                    text: String::new(),
                    problem: Some(blossom_vault::ImportProblem::Scanned),
                    sha256: "abc".into(),
                    scan: Some(blossom_vault::ScanPages::Pdf(vec![1, 2])),
                    written: vec!["attachments/inbox/scan-1.pdf".into()],
                    fields: Vec::new(),
                }),
            })
        };
        let _ = a.update(prepared());
        let s = a.capture.as_ref().and_then(|c| c.summary.as_ref()).unwrap();
        let id = s.id;
        assert_eq!(s.status(Instant::now()), "Reading the scan…");
        let progress = s.reading.clone().unwrap();
        *progress.lock().unwrap() = Some(blossom_semantic::ocr::OcrProgress::Page(2, 2));
        assert_eq!(s.status(Instant::now()), "Reading the scan: page 2 of 2");
        *progress.lock().unwrap() = Some(blossom_semantic::ocr::OcrProgress::Downloading(
            3_000_000, 12_212_656,
        ));
        assert_eq!(
            s.status(Instant::now()),
            "Downloading the text-reading model: 3 of 13 MB"
        );
        let _ = a.update(Message::Summarised(
            id,
            crate::summaries::Outcome {
                read: Some(Ok("Invoice from ACME".into())),
                summary: Some(Ok(blossom_semantic::Summary {
                    text: "An invoice from ACME.".into(),
                    ..Default::default()
                })),
            },
        ));
        let c = a.capture.as_mut().unwrap();
        assert!(c.summary.is_none());
        assert_eq!(
            c.entry(),
            "* Scan 1\n:PROPERTIES:\n:SHA256: abc\n:END:\n*Summary:* An invoice from ACME.\n"
        );
        assert!(c.undo(false));
        assert!(c.entry().contains(note));
        // Nothing readable: the note stays and the line says what to do.
        let _ = a.update(Message::CaptureCancel);
        let _ = a.update(prepared());
        let id = a.capture.as_ref().unwrap().summary.as_ref().unwrap().id;
        let _ = a.update(Message::Summarised(
            id,
            crate::summaries::Outcome {
                read: Some(Ok(String::new())),
                summary: None,
            },
        ));
        let c = a.capture.as_ref().unwrap();
        assert!(c.entry().contains(note));
        let line = c.summary.as_ref().unwrap().status(Instant::now());
        assert!(
            line.starts_with(
                "No readable English text in the scan. For other languages, install Tesseract"
            ),
            "{line}"
        );
        // Off: no job at all.
        a.config.import.ocr = Some("off".into());
        let _ = a.update(Message::CaptureCancel);
        let _ = a.update(prepared());
        assert!(a.capture.as_ref().is_some_and(|c| c.summary.is_none()));
    }

    #[test]
    fn an_import_uses_the_import_template() {
        // S20 R10: the template's file and place, its placeholders, the
        // drawer always; the summary mark goes when saved without one.
        let (handle, sent) = crate::worker::Handle::recording();
        let mut a = loaded("* one\n");
        let _ = a.update(Message::Worker(Event::Ready(handle)));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "[import]\ntemplate = \"i\"\nsummary = \"off\"\n\
             [[capture]]\nkey = \"i\"\nname = \"Import\"\nfile = \"docs.org\"\n\
             target = \"heading\"\nheading = \"Imported\"\ntemplate = \"* %:subject\\n%(summary)\\nOriginal: %a%?\\n\"\n",
        )
        .unwrap();
        a.config = Config::load(&path).unwrap();
        a.template.templates = a.config.templates().unwrap();
        let _ = sent.take();
        let _ = a.update(Message::Dropped(PathBuf::from("/in/seeds.pdf")));
        let _ = a.update(Message::DropChoose(false));
        assert!(sent.take().iter().any(|r| matches!(
            r,
            Request::PrepareImport { file, .. } if file == "docs.org"
        )));
        let _ = a.update(Message::Worker(Event::Prepared {
            file: "docs.org".into(),
            prepared: Arc::new(blossom_vault::Prepared {
                entry: "* Seeds\n:PROPERTIES:\n:SHA256: x\n:END:\n".into(),
                title: "Seeds".into(),
                kind: blossom_vault::ImportKind::Pdf,
                text: String::new(),
                problem: None,
                sha256: String::new(),
                scan: None,
                written: vec!["attachments/docs/seeds.pdf".into()],
                fields: vec![
                    ("%:subject".into(), "Seeds".into()),
                    (
                        "%a".into(),
                        "[[file:attachments/docs/seeds.pdf][seeds.pdf]]".into(),
                    ),
                ],
            }),
        }));
        let c = a.capture.as_ref().unwrap();
        assert_eq!(
            c.entry(),
            "* Seeds\n:PROPERTIES:\n:SHA256: x\n:END:\n%(summary)\n\
             Original: [[file:attachments/docs/seeds.pdf][seeds.pdf]]\n"
        );
        assert_eq!(c.content.cursor().position.line, 5, "at %?");
        let _ = a.update(Message::CaptureSave);
        assert!(sent.take().iter().any(|r| matches!(
            r,
            Request::Run(Op::Capture {
                file,
                target: blossom_core::capture::Target::Heading { .. },
                entry,
            }) if file == "docs.org"
                && entry == "* Seeds\n:PROPERTIES:\n:SHA256: x\n:END:\n\
                             Original: [[file:attachments/docs/seeds.pdf][seeds.pdf]]\n"
        )));
    }

    #[cfg(feature = "builtin-model")]
    #[test]
    fn an_import_waits_for_the_summary_model() {
        // S20 R11: the first import downloads the model, then summarises.
        let dir = tempfile::tempdir().unwrap();
        let mut a = loaded("* one\n");
        a.template.data_dir = Some(dir.path().to_path_buf());
        let _ = a.update(Message::Worker(Event::Prepared {
            file: "inbox.org".into(),
            prepared: Arc::new(blossom_vault::Prepared {
                entry: "* Seeds\n".into(),
                title: "Seeds".into(),
                kind: blossom_vault::ImportKind::Document,
                text: "Beans and peas.".into(),
                problem: None,
                sha256: String::new(),
                scan: None,
                written: vec![],
                fields: Vec::new(),
            }),
        }));
        assert!(a.summary_download.is_some(), "the download started");
        let import = |m| Message::Setting(Setting::Import(m));
        let _ = a.update(import(settings_panel::ImportSetting::Progress(120, 3107)));
        let s = a.capture.as_ref().unwrap().summary.as_ref().unwrap();
        assert_eq!(
            s.status(Instant::now()),
            "Downloading the summary model: 120 of 3107 MB"
        );
        let _ = a.update(import(settings_panel::ImportSetting::Downloaded(Ok(
            "Gemma 4 E2B".into(),
        ))));
        let s = a.capture.as_ref().unwrap().summary.as_ref().unwrap();
        assert!(s.waiting.is_none());
        assert!(s.status(Instant::now()).starts_with("Summarising…"));
    }

    #[test]
    fn a_dropped_file_is_imported_through_capture() {
        // S20 R8: drop, choose Import, edit the entry; discarding removes
        // the copied file, saving files it at the bottom of the inbox.
        let (handle, sent) = crate::worker::Handle::recording();
        let mut a = loaded("* one\n");
        let _ = a.update(Message::Worker(Event::Ready(handle)));
        let _ = sent.take();
        let _ = a.update(Message::Dropped(PathBuf::from("/in/a.eml")));
        let _ = a.update(Message::Dropped(PathBuf::from("/in/b.pdf")));
        assert_eq!(a.imports.dropped.len(), 2);
        let _ = a.view();
        let _ = a.update(Message::DropChoose(false));
        assert_eq!(a.imports.dropped, Vec::<PathBuf>::new());
        let asked: Vec<PathBuf> = sent
            .take()
            .into_iter()
            .filter_map(|r| match r {
                Request::PrepareImport { file, source } if file == "inbox.org" => Some(source),
                _ => None,
            })
            .collect();
        assert_eq!(asked, [PathBuf::from("/in/a.eml")], "one at a time");
        let prepared = |name: &str| {
            Message::Worker(Event::Prepared {
                file: "inbox.org".into(),
                prepared: Arc::new(blossom_vault::Prepared {
                    entry: format!("* {name}\n"),
                    title: name.into(),
                    kind: blossom_vault::ImportKind::Email,
                    text: String::new(),
                    problem: None,
                    sha256: String::new(),
                    scan: None,
                    written: vec![format!("attachments/inbox/{name}")],
                    fields: Vec::new(),
                }),
            })
        };
        let _ = a.update(prepared("a"));
        assert!(a.capture.as_ref().is_some_and(|c| c.import.is_some()));
        let _ = a.view();
        // Discard removes the copy and starts the next.
        let _ = a.update(Message::CaptureCancel);
        assert!(a.capture.is_none());
        let reqs = sent.take();
        assert!(
            reqs.iter()
                .any(|r| matches!(r, Request::DiscardImport(w) if w == &["attachments/inbox/a"]))
        );
        assert!(reqs.iter().any(|r| matches!(r, Request::PrepareImport { source, .. } if source == Path::new("/in/b.pdf"))));
        // Saving files it at the bottom of the inbox.
        let _ = a.update(prepared("b"));
        let _ = a.update(Message::CaptureSave);
        assert!(sent.take().iter().any(|r| matches!(
            r,
            Request::Run(Op::Capture { file, target: blossom_core::capture::Target::Bottom, entry })
                if file == "inbox.org" && entry == "* b\n"
        )));
        // Already imported: its note opens instead.
        let _ = a.update(Message::Worker(Event::AlreadyImported {
            name: "c.eml".into(),
            path: "a.org".into(),
            heading: 0,
        }));
    }

    #[test]
    fn imports_wait_for_an_open_capture() {
        // S25 R2, R3: a capture being typed is never replaced, one file is
        // prepared at a time, and any capture closing starts the next.
        let (handle, sent) = crate::worker::Handle::recording();
        let mut a = loaded("* one\n");
        let _ = a.update(Message::Worker(Event::Ready(handle)));
        let _ = sent.take();
        let asked = |sent: &crate::worker::Recorder| -> Vec<PathBuf> {
            sent.take()
                .into_iter()
                .filter_map(|r| match r {
                    Request::PrepareImport { source, .. } => Some(source),
                    _ => None,
                })
                .collect()
        };
        let prepared = |name: &str| {
            Message::Worker(Event::Prepared {
                file: "inbox.org".into(),
                prepared: Arc::new(blossom_vault::Prepared {
                    entry: format!("* {name}\n"),
                    title: name.into(),
                    kind: blossom_vault::ImportKind::Email,
                    text: String::new(),
                    problem: None,
                    sha256: String::new(),
                    scan: None,
                    written: vec![format!("attachments/inbox/{name}")],
                    fields: Vec::new(),
                }),
            })
        };
        let entry = |a: &App| a.capture.as_ref().map(CaptureEditor::entry);
        // An import starts; capture opens and is typed in while it's read.
        let _ = a.update(Message::Import(vec![PathBuf::from("/in/a.pdf")]));
        assert_eq!(asked(&sent), [PathBuf::from("/in/a.pdf")]);
        let _ = a.update(Message::OpenCapture);
        let _ = a.update(Message::EditorAction(Action::Edit(Edit::Insert('x'))));
        let typed = entry(&a);
        // A second import isn't sent while the first is being read.
        let _ = a.update(Message::Import(vec![PathBuf::from("/in/b.pdf")]));
        assert_eq!(asked(&sent), Vec::<PathBuf>::new());
        // The first is ready: the typed entry stays, and a waits.
        let _ = a.update(prepared("a"));
        assert_eq!(entry(&a), typed);
        assert_eq!(asked(&sent), Vec::<PathBuf>::new());
        // Saving the typed entry opens a; closing a reads b and opens it.
        let _ = a.update(Message::CaptureSave);
        let out = blossom_vault::ops::Outcome {
            changes: Vec::new(),
            path: "inbox.org".into(),
            heading: Some(1),
            line: 1,
            message: "Captured".into(),
        };
        let _ = a.update(Message::Worker(Event::Done(Arc::new(out))));
        assert_eq!(entry(&a).as_deref(), Some("* a\n"));
        let _ = a.update(Message::CaptureCancel);
        assert_eq!(asked(&sent), [PathBuf::from("/in/b.pdf")]);
        let _ = a.update(prepared("b"));
        assert_eq!(entry(&a).as_deref(), Some("* b\n"));
        let _ = a.update(Message::CaptureCancel);
        // An import picked while a plain capture is open starts once that
        // capture is discarded; a failed one doesn't stop the next.
        let _ = a.update(Message::OpenCapture);
        let _ = a.update(Message::Import(vec![
            PathBuf::from("/in/c.pdf"),
            PathBuf::from("/in/d.pdf"),
        ]));
        assert_eq!(asked(&sent), Vec::<PathBuf>::new());
        let _ = a.update(Message::CaptureCancel);
        assert_eq!(asked(&sent), [PathBuf::from("/in/c.pdf")]);
        let _ = a.update(Message::Worker(Event::ImportFailed(
            "Couldn't import c.pdf".into(),
        )));
        assert_eq!(asked(&sent), [PathBuf::from("/in/d.pdf")]);
    }

    #[test]
    fn the_date_moves_on_overnight() {
        // S22 R1: an app left open past midnight shows the new day.
        let mut a = loaded("* one\n");
        let _ = a.update(Message::ShowAgenda);
        let day = a.today;
        let next = day.succ_opt().unwrap();
        a.new_day(day);
        assert_eq!(a.today, day);
        a.new_day(next);
        assert_eq!(a.today, next);
        assert_eq!(a.agenda_place.anchor, next, "an agenda on today follows it");
        // An agenda moved to another week stays where it was put.
        a.agenda_place.anchor = day.pred_opt().unwrap();
        let after = next.succ_opt().unwrap();
        a.new_day(after);
        assert_eq!(a.today, after);
        assert_eq!(a.agenda_place.anchor, day.pred_opt().unwrap());
        let _ = a.update(Message::Clock);
    }

    #[test]
    fn agenda_opens_headings_and_notices_offer_undo() {
        let mut a = loaded("* one\n* two\n");
        let _ = a.update(Message::ShowAgenda);
        assert_eq!(a.view, View::Agenda);
        // A heading in another file: selected once that file arrives.
        let _ = a.update(Message::OpenHeading("b.org".into(), 1));
        assert_eq!(a.view, View::Files);
        let _ = a.update(Message::Worker(Event::Document(
            "b.org".into(),
            doc("* x\n* y\n"),
            rev(2),
        )));
        assert_eq!(a.file.as_ref().unwrap().selected, Selected::Heading(1));
        // In the open file: selected at once.
        let _ = a.update(Message::OpenHeading("b.org".into(), 0));
        assert_eq!(a.file.as_ref().unwrap().selected, Selected::Heading(0));
        // A search hit on the text before the first heading.
        let _ = a.update(Message::OpenIntro("b.org".into()));
        assert_eq!(a.file.as_ref().unwrap().selected, Selected::Intro);
        let _ = a.update(Message::OpenIntro("c.org".into()));
        let _ = a.update(Message::Worker(Event::Document(
            "c.org".into(),
            doc("* x\n"),
            rev(3),
        )));
        assert_eq!(a.file.as_ref().unwrap().selected, Selected::Intro);
        let _ = a.update(Message::OpenHeading("b.org".into(), 0));
        let out = blossom_vault::ops::Outcome {
            changes: vec![Change {
                path: "b.org".into(),
                before: Some("* x\n* y\n".into()),
                after: "* y\n".into(),
                removed: false,
            }],
            path: "b.org".into(),
            heading: Some(0),
            line: 1,
            message: "Archived to b.org_archive".into(),
        };
        let _ = a.update(Message::Worker(Event::Done(Arc::new(out))));
        // S12 R2: the line offers Undo; Undo sends the changes back.
        assert!(a.log.last_text().unwrap().starts_with("Archived"));
        assert!(a.log.can_undo());
        let _ = a.view();
        let _ = a.update(Message::UndoOp);
        assert!(!a.log.can_undo());
    }

    #[test]
    fn capture_uses_the_editor_keys_and_asks_before_discarding() {
        let mut a = loaded("* one\n");
        let _ = a.update(Message::OpenCapture);
        let label = capture_editor::template_label;
        let todo = label(&a.template.templates[1]);
        let _ = a.update(Message::CaptureTemplate(todo));
        let entry = |a: &App| a.capture.as_ref().unwrap().entry();
        assert_eq!(entry(&a), "* TODO ");
        let _ = a.view();
        // The cursor is where `%?` was; the editor's messages reach capture,
        // not the open file.
        for c in "buy milk".chars() {
            let _ = a.update(Message::EditorAction(Action::Edit(Edit::Insert(c))));
        }
        assert_eq!(entry(&a), "* TODO buy milk");
        assert_eq!(text_of(&a), "* one\n");
        // M-DEL kills a word, C-y yanks it back, undo steps back.
        let _ = a.update(Message::EditorCommand(Command::Kill(
            editor::Kill::WordBackward,
        )));
        assert_eq!(entry(&a), "* TODO buy ");
        let _ = a.update(Message::EditorCommand(Command::Yank));
        assert_eq!(entry(&a), "* TODO buy milk");
        let _ = a.update(Message::EditorCommand(Command::Undo));
        assert_eq!(entry(&a), "* TODO buy ");
        let _ = a.update(Message::EditorCommand(Command::Redo));
        assert_eq!(entry(&a), "* TODO buy milk");
        // Esc once warns, typing clears the warning, Esc twice discards.
        let _ = a.update(Message::EditorCommand(Command::Done));
        assert!(a.capture.as_ref().unwrap().discard_warned);
        let _ = a.view();
        let _ = a.update(Message::EditorAction(Action::Edit(Edit::Insert('!'))));
        assert!(!a.capture.as_ref().unwrap().discard_warned);
        let _ = a.update(Message::EditorCommand(Command::Done));
        assert!(a.capture.is_some());
        // Capture again while open keeps the entry.
        let _ = a.update(Message::OpenCapture);
        assert!(a.capture.as_ref().unwrap().edited);
        let _ = a.update(Message::EditorCommand(Command::Done));
        assert!(a.capture.is_none());
        // An untouched entry goes at the first Esc.
        let _ = a.update(Message::OpenCapture);
        let _ = a.update(Message::EditorCommand(Command::Done));
        assert!(a.capture.is_none());
        // Ctrl+Enter saves; a failed save keeps the entry.
        let _ = a.update(Message::OpenCapture);
        let _ = a.update(Message::EditorAction(Action::Edit(Edit::Insert('x'))));
        let _ = a.update(Message::EditorCommand(Command::Save));
        assert_eq!(a.awaiting, Awaiting::Capture);
        // Esc while it saves does nothing.
        let _ = a.update(Message::EditorCommand(Command::Done));
        assert!(a.capture.is_some());
        let _ = a.update(Message::Worker(Event::Error("disk full".into())));
        assert!(a.capture.is_some() && a.awaiting == Awaiting::Nothing);
        let _ = a.update(Message::CaptureCancel);
        assert!(a.capture.is_none());
    }

    #[test]
    fn capture_files_into_the_open_file() {
        // S13 R1–R3.
        let (handle, sent) = crate::worker::Handle::recording();
        let mut a = loaded("* one\n");
        let _ = a.update(Message::Worker(Event::Ready(handle)));
        let label = capture_editor::template_label;
        let capture_file = |a: &mut App, sent: &crate::worker::Recorder| {
            let _ = a.update(Message::EditorAction(Action::Edit(Edit::Insert('x'))));
            let _ = a.update(Message::CaptureSave);
            let file = sent.take().into_iter().find_map(|r| match r {
                Request::Run(Op::Capture { file, .. }) => Some(file),
                _ => None,
            });
            let _ = a.update(Message::CaptureCancel);
            a.awaiting = Awaiting::Nothing;
            a.capture = None;
            file
        };
        // The TODO template follows the open file.
        let _ = a.update(Message::OpenCapture);
        let todo = label(&a.template.templates[1]);
        let _ = a.update(Message::CaptureTemplate(todo));
        let _ = a.view();
        assert_eq!(capture_file(&mut a, &sent).as_deref(), Some("a.org"));
        // The journal keeps its own file.
        let _ = a.update(Message::OpenCapture);
        let journal = label(&a.template.templates[2]);
        let _ = a.update(Message::CaptureTemplate(journal));
        assert_eq!(capture_file(&mut a, &sent).as_deref(), Some("journal.org"));
        // The picker changes it.
        let _ = a.update(Message::OpenCapture);
        let _ = a.update(Message::CaptureFile("inbox.org".into()));
        assert_eq!(capture_file(&mut a, &sent).as_deref(), Some("inbox.org"));
        // No file open: the inbox.
        a.file = None;
        let _ = a.update(Message::OpenCapture);
        assert_eq!(capture_file(&mut a, &sent).as_deref(), Some("inbox.org"));
    }

    #[test]
    fn dragging_a_heading_onto_a_file_moves_it() {
        // S13 R6–R9.
        let (handle, sent) = crate::worker::Handle::recording();
        let mut a = loaded("* one\n* two\n");
        let _ = a.update(Message::Worker(Event::Ready(handle)));
        let moves = |sent: &crate::worker::Recorder| -> Vec<(usize, String)> {
            sent.take()
                .into_iter()
                .filter_map(|r| match r {
                    Request::Run(Op::Refile {
                        heading,
                        file,
                        under: None,
                    }) => Some((heading.index, file)),
                    _ => None,
                })
                .collect()
        };
        let at = |x: f32| Message::Pointer(Pointer::Moved(iced::Point::new(x, 5.0)));
        // A click (no movement) moves nothing.
        let _ = a.update(Message::HoverHeading(1, true));
        let _ = a.update(Message::Pointer(Pointer::Pressed));
        let _ = a.update(at(0.0));
        let _ = a.update(Message::HoverFile("b.org".into(), true));
        let _ = a.update(Message::Pointer(Pointer::Released));
        assert_eq!(moves(&sent), Vec::new());
        // A drag onto b.org moves heading 1 there.
        let _ = a.update(Message::Pointer(Pointer::Pressed));
        let _ = a.update(at(0.0));
        let _ = a.update(at(20.0));
        assert!(a.drag.as_ref().unwrap().active);
        let _ = a.view();
        let _ = a.update(Message::Pointer(Pointer::Released));
        assert_eq!(moves(&sent), [(1, "b.org".to_string())]);
        assert!(a.drag.is_none());
        // Onto its own file: nothing.
        let _ = a.update(Message::HoverFile("b.org".into(), false));
        let _ = a.update(Message::HoverFile("a.org".into(), true));
        let _ = a.update(Message::Pointer(Pointer::Pressed));
        let _ = a.update(at(0.0));
        let _ = a.update(at(20.0));
        let _ = a.update(Message::Pointer(Pointer::Released));
        assert_eq!(moves(&sent), Vec::new());
        // Esc cancels a drag.
        let _ = a.update(Message::HoverFile("c.org".into(), true));
        let _ = a.update(Message::Pointer(Pointer::Pressed));
        let _ = a.update(at(0.0));
        let _ = a.update(at(20.0));
        let _ = a.update(Message::Key(keyboard::Event::KeyPressed {
            key: Key::Named(keyboard::key::Named::Escape),
            modified_key: Key::Named(keyboard::key::Named::Escape),
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            text: None,
            repeat: false,
        }));
        let _ = a.update(Message::Pointer(Pointer::Released));
        assert_eq!(moves(&sent), Vec::new());
        // Not while editing.
        let _ = a.update(Message::StartEditing);
        let _ = a.update(Message::Pointer(Pointer::Pressed));
        assert!(a.drag.is_none());
    }

    #[test]
    fn dragging_a_heading_onto_a_heading_nests_it() {
        // S13 R10.
        let (handle, sent) = crate::worker::Handle::recording();
        let mut a = loaded("* one\n** child\n* two\n* three\n");
        let _ = a.update(Message::Worker(Event::Ready(handle)));
        let moves = |sent: &crate::worker::Recorder| -> Vec<(usize, String, usize)> {
            sent.take()
                .into_iter()
                .filter_map(|r| match r {
                    Request::Run(Op::Refile {
                        heading,
                        file,
                        under: Some(u),
                    }) => Some((heading.index, file, u.index)),
                    _ => None,
                })
                .collect()
        };
        let at = |y: f32| Message::Pointer(Pointer::Moved(iced::Point::new(5.0, y)));
        let drag_from = |a: &mut App, i: usize| {
            let _ = a.update(Message::HoverHeading(i, true));
            let _ = a.update(Message::Pointer(Pointer::Pressed));
            let _ = a.update(at(0.0));
            let _ = a.update(at(20.0));
            let _ = a.update(Message::HoverHeading(i, false));
        };
        // "one" (with its child) onto "three": under it, in the same file.
        drag_from(&mut a, 0);
        let _ = a.update(Message::HoverHeading(3, true));
        let _ = a.view();
        let _ = a.update(Message::Pointer(Pointer::Released));
        assert_eq!(moves(&sent), [(0, "a.org".to_string(), 3)]);
        let _ = a.update(Message::HoverHeading(3, false));
        // Onto its own child, or itself: nothing.
        for own in [1, 0] {
            drag_from(&mut a, 0);
            let _ = a.update(Message::HoverHeading(own, true));
            let _ = a.update(Message::Pointer(Pointer::Released));
            let _ = a.update(Message::HoverHeading(own, false));
            assert_eq!(moves(&sent), Vec::new());
        }
        // A file under the pointer wins over a heading.
        drag_from(&mut a, 2);
        let _ = a.update(Message::HoverHeading(3, true));
        let _ = a.update(Message::HoverFile("b.org".into(), true));
        let _ = a.update(Message::Pointer(Pointer::Released));
        assert_eq!(moves(&sent), Vec::new());
    }

    #[test]
    fn the_log_panel_resizes_and_filters() {
        // S12 R5, R11.
        let mut a = loaded("* one\n");
        a.say("Saved a.org");
        a.say("Couldn't read b.org");
        let _ = a.update(Message::ToggleLog);
        assert!(a.log.open);
        assert_eq!(a.log_content.text().lines().count(), 2);
        let _ = a.update(Message::LogFilter("error".into()));
        assert_eq!(a.log_content.text().trim_end().lines().count(), 1);
        // Edits to the log are ignored.
        let _ = a.update(Message::LogAction(Action::Edit(Edit::Insert('x'))));
        assert!(!a.log_content.text().contains('x'));
        // Dragging the top edge up by 100 makes it 100 taller.
        let at = |y: f32| Message::Pointer(Pointer::Moved(iced::Point::new(5.0, y)));
        let _ = a.update(Message::LogResize);
        let _ = a.update(at(500.0));
        let _ = a.update(at(400.0));
        assert!((a.log.height - (log::HEIGHT + 100.0)).abs() < 0.1);
        let _ = a.update(Message::Pointer(Pointer::Released));
        let _ = a.update(at(100.0));
        assert!((a.log.height - (log::HEIGHT + 100.0)).abs() < 0.1, "ended");
        let _ = a.view();
        let _ = a.update(Message::ToggleLog);
        assert!(!a.log.open);
    }

    #[test]
    fn the_file_order_is_remembered_per_folder() {
        // S18 R1.
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state.toml");
        let mut a = loaded("* one\n").with_state(Some(state.clone()));
        a.root = Some(PathBuf::from("/v"));
        assert_eq!(a.file_sort(), tree::Sort::Name);
        let _ = a.update(Message::SortFiles(tree::Sort::Changed));
        assert_eq!(a.file_sort(), tree::Sort::Changed);
        assert!(std::fs::read_to_string(&state).unwrap().contains("changed"));
        let _ = a.update(Message::ExpandFiles(true));
        assert!(a.files_expanded);
        let _ = a.view();
        let _ = a.update(Message::SortFiles(tree::Sort::Name));
        assert!(!std::fs::read_to_string(&state).unwrap().contains("changed"));
    }

    #[test]
    fn long_work_goes_to_the_log() {
        // S12 R7, R9.
        let mut a = loaded("* one\n");
        let _ = a.update(Message::Worker(Event::Log(
            log::Kind::Info,
            "Connecting to huggingface.co…".into(),
        )));
        assert_eq!(a.log.last_text(), Some("Connecting to huggingface.co…"));
        let em = |done| meaning::Status::Embedding { done, total: 10 };
        let _ = a.update(Message::Worker(Event::Meaning(em(0))));
        let _ = a.update(Message::Worker(Event::Meaning(em(5))));
        assert!(
            a.log
                .last_text()
                .unwrap()
                .starts_with("Reading 10 headings")
        );
        let _ = a.view();
        let _ = a.update(Message::Worker(Event::Meaning(meaning::Status::Ready)));
        assert!(a.log.last_text().unwrap().contains("read every heading"));
        let failed = meaning::Status::Failed("Couldn't download the model".into());
        let _ = a.update(Message::Worker(Event::Meaning(failed.clone())));
        let _ = a.update(Message::Worker(Event::Meaning(failed)));
        assert!(
            a.log.text().ends_with("Couldn't download the model\n"),
            "said once"
        );
    }

    #[test]
    fn refile_picker_filters_and_skips_itself() {
        let mut a = loaded("* one\n* two\n");
        let _ = a.update(Message::Select(Selected::Heading(0)));
        let _ = a.update(Message::StartRefile);
        let t = |path: &str, index: Option<usize>, outline: &str| worker::RefileTarget {
            path: path.into(),
            heading: index.map(|i| HeadingRef {
                path: path.into(),
                index: i,
                title: outline.rsplit(" / ").next().unwrap_or("").into(),
            }),
            outline: outline.into(),
            level: index.map_or(0, |_| outline.split(" / ").count()),
        };
        let targets = vec![
            t("a.org", None, ""),
            t("a.org", Some(0), "one"),
            t("a.org", Some(1), "two"),
            t("work/b.org", Some(0), "Projects / Blossom"),
        ];
        let _ = a.update(Message::Worker(Event::Targets(Arc::new(targets))));
        let r = a.refile.as_ref().unwrap();
        assert_eq!(r.heading.title, "one");
        assert_eq!(r.matches(), [0, 2, 3]);
        let _ = a.update(Message::RefileFilter("work blos".into()));
        assert_eq!(a.refile.as_ref().unwrap().matches(), [3]);
        let _ = a.update(Message::RefilePick(3));
        assert!(a.refile.is_none());
    }

    #[test]
    fn emacs_kills_add_up_and_yank_back() {
        use crate::editor::Kill;
        let mut a = loaded("* one\nalpha beta\ngamma\n* two\n");
        let _ = a.update(Message::Select(Selected::Heading(0)));
        let _ = a.update(Message::StartEditing);
        let kill = |a: &mut App, k| {
            let _ = a.update(Message::EditorCommand(Command::Kill(k)));
        };
        let go = |a: &mut App, m| {
            let _ = a.update(Message::EditorAction(Action::Move(m)));
        };
        // To the start of "alpha beta".
        go(&mut a, Motion::DocumentStart);
        go(&mut a, Motion::Down);
        // C-k C-k C-k: the line, its break, the next line; one kill.
        kill(&mut a, Kill::Line);
        kill(&mut a, Kill::Line);
        kill(&mut a, Kill::Line);
        assert_eq!(text_of(&a), "* one\n\n* two\n");
        assert_eq!(a.kill_ring.text, "alpha beta\ngamma");
        // Moving ends the run: a new kill replaces it. M-d kills to the
        // end of the word.
        // C-y where it was killed puts it back.
        let _ = a.update(Message::EditorCommand(Command::Yank));
        assert_eq!(text_of(&a), "* one\nalpha beta\ngamma\n* two\n");
        go(&mut a, Motion::DocumentStart);
        go(&mut a, Motion::Down);
        kill(&mut a, Kill::WordForward);
        assert_eq!(text_of(&a), "* one\n beta\ngamma\n* two\n");
        assert_eq!(a.kill_ring.text, "alpha");
        // M-d again kills through the space to the next word's end.
        kill(&mut a, Kill::WordForward);
        assert_eq!(a.kill_ring.text, "alpha beta");
        let _ = a.update(Message::EditorCommand(Command::Yank));
        // M-DEL twice from the line's end: both words, in their order.
        go(&mut a, Motion::End);
        kill(&mut a, Kill::WordBackward);
        kill(&mut a, Kill::WordBackward);
        assert_eq!(a.kill_ring.text, "alpha beta");
        assert_eq!(text_of(&a), "* one\n\ngamma\n* two\n");
        // Undo brings the kill back.
        let _ = a.update(Message::EditorCommand(Command::Undo));
        assert!(text_of(&a).starts_with("* one\n"), "{}", text_of(&a));
    }

    /// Only the Linux key test uses it (macOS takes ⌘ instead).
    #[cfg(not(target_os = "macos"))]
    fn press(a: &mut App, c: &str, modifiers: keyboard::Modifiers) {
        let _ = a.update(Message::Key(keyboard::Event::KeyPressed {
            key: Key::Character(c.into()),
            modified_key: Key::Character(c.into()),
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        }));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn app_shortcuts_take_ctrl_shift_and_work_while_editing() {
        use keyboard::Modifiers;
        let both = Modifiers::CTRL | Modifiers::SHIFT;
        let mut a = loaded("* one\nbody\n");
        let _ = a.update(Message::Select(Selected::Heading(0)));
        // Plain Ctrl+E no longer edits; Ctrl+Shift+E does.
        press(&mut a, "e", Modifiers::CTRL);
        assert!(a.file.as_ref().unwrap().editor.is_none());
        press(&mut a, "E", both);
        assert!(a.file.as_ref().unwrap().editor.is_some());
        // While editing: the agenda, the sidebar and Settings still answer.
        press(&mut a, "A", both);
        assert_eq!(a.view, View::Agenda);
        press(&mut a, "\\", Modifiers::CTRL);
        assert!(!a.sidebar);
        press(&mut a, ",", Modifiers::CTRL);
        assert!(a.settings_panel.is_some());
    }

    #[test]
    fn formatting_buttons_edit_the_section_and_capture() {
        use crate::format::Format;
        let mut a = loaded("* one\nbuy milk\n");
        let _ = a.update(Message::Select(Selected::Heading(0)));
        let _ = a.update(Message::StartEditing);
        let _ = a.view();
        let go = |a: &mut App, m| {
            let _ = a.update(Message::EditorAction(Action::Move(m)));
        };
        go(&mut a, Motion::DocumentStart);
        go(&mut a, Motion::Down);
        let _ = a.update(Message::Format(Format::Checkbox));
        assert_eq!(text_of(&a), "* one\n- [ ] buy milk\n");
        // Select "milk" and make it bold; undo takes it back.
        go(&mut a, Motion::End);
        let _ = a.update(Message::EditorAction(Action::Select(Motion::WordLeft)));
        let _ = a.update(Message::Format(Format::Bold));
        assert_eq!(text_of(&a), "* one\n- [ ] buy *milk*\n");
        let _ = a.update(Message::EditorCommand(Command::Undo));
        assert_eq!(text_of(&a), "* one\n- [ ] buy milk\n");
        // In capture, the entry changes and the file doesn't.
        let _ = a.update(Message::EditorCommand(Command::Done));
        let _ = a.update(Message::OpenCapture);
        let _ = a.update(Message::Format(Format::Bold));
        let entry = a.capture.as_ref().unwrap().entry();
        assert!(entry.ends_with("**"), "{entry}");
        assert_eq!(text_of(&a), "* one\n- [ ] buy milk\n");
    }

    /// The size buttons change one file's text (S30 R1, R2).
    #[test]
    fn a_file_has_its_own_text_size() {
        let mut a = loaded("* a\ntext\n");
        a.root = Some(PathBuf::from("/v"));
        assert_eq!((a.read_size(), a.editor_size(None)), (15, 14));
        for _ in 0..3 {
            let _ = a.update(Message::TextSize(Some(1)));
        }
        assert_eq!((a.read_size(), a.editor_size(None)), (18, 17));
        assert_eq!(a.ink().size, 18);
        // Another file keeps the default; so does the setting.
        assert_eq!(a.editor_size(Some("other.org")), 14);
        assert_eq!(a.settings.read_size, 15);
        // Renaming takes the size along.
        let _ = a.update(Message::TextSize(None));
        assert_eq!(a.read_size(), 15);
    }

    /// Pictures of the note view and the editor, when asked for.
    #[test]
    fn snap_note_and_editor() {
        if crate::snap::wanted().is_none() {
            return;
        }
        let long = "Water them in the evening, not at noon.\n".repeat(30);
        let mut a = loaded(&format!(
            "* TODO 学习中文 Learn Chinese :study:\nSCHEDULED: <2026-12-30 Wed>\n\
             Today 我们学习二十个新的汉字，然后写一封信。 Then rest.\n\
             1. one\n   - nested 你好\n- [ ] *重要* bold\n{long}"
        ));
        let _ = a.update(Message::Mode(Mode::Light));
        let _ = a.update(Message::Select(Selected::Heading(0)));
        for (percent, name) in [(100, "100"), (150, "150")] {
            a.settings.cjk_size = percent;
            let _ = a.cjk_font();
            let base = Font::MONOSPACE;
            let family = crate::cjk::load(base, percent);
            if percent != 100 {
                a.cjk_loaded(percent, base, family);
            }
            let theme = a.theme().unwrap();
            crate::snap::save(&format!("note-{name}"), &theme, a.view(), (1200, 760));
            let _ = a.text_action(TextAction::All);
            a.text_menu(iced::Point::new(900.0, 420.0));
            crate::snap::save(&format!("selected-{name}"), &theme, a.view(), (1200, 760));
            a.menu = None;
            let _ = a.update(Message::StartEditing);
            crate::snap::save(&format!("edit-{name}"), &theme, a.view(), (1200, 760));
            let _ = a.update(Message::StopEditing);
        }
    }

    #[test]
    fn note_text_is_selected_and_copied() {
        // S27 R2, R3, R5.
        use crate::select::Pick;
        use blossom_core::share::Place;
        let mut a = loaded("* a\nRun *this*:\n\n- one\n- two\n* b\nother\n");
        let _ = a.update(Message::Select(Selected::Heading(0)));
        let labels = |a: &App| -> Vec<(&str, bool)> {
            let items = a.menu_items(&menu::Target::Text);
            items
                .iter()
                .map(|i| (i.label, i.message.is_some()))
                .collect()
        };
        assert_eq!(
            labels(&a),
            [
                ("Copy", false),
                ("Copy with formatting", false),
                ("Select all", true)
            ]
        );
        let ctrl = |c: &str| {
            Message::Key(keyboard::Event::KeyPressed {
                key: Key::Character(c.into()),
                modified_key: Key::Character(c.into()),
                physical_key: keyboard::key::Physical::Unidentified(
                    keyboard::key::NativeCode::Unidentified,
                ),
                location: keyboard::Location::Standard,
                modifiers: keyboard::Modifiers::COMMAND,
                text: None,
                repeat: false,
            })
        };
        let _ = a.update(ctrl("a"));
        assert!(labels(&a).iter().all(|(_, on)| *on));
        let f = a.file.as_ref().unwrap();
        let p = f.picked.unwrap();
        let cut = blossom_core::share::cut(&f.blocks, p.anchor, p.head);
        assert_eq!(
            blossom_core::share::plain(&cut),
            "Run this:\n\n- one\n- two"
        );
        let _ = a.view();
        let _ = a.update(ctrl("c"));
        // A right click keeps the selection and its menu stays open though
        // the window reports the same press.
        let _ = a.update(Message::TextMenu(iced::Point::new(500.0, 300.0)));
        let _ = a.update(Message::Pointer(Pointer::RightPressed));
        assert_eq!(a.menu.as_ref().unwrap().target, menu::Target::Text);
        let _ = a.update(key(keyboard::key::Named::Escape));
        assert!(a.menu.is_none() && a.file.as_ref().unwrap().picked.is_some());
        // Esc, or another heading, clears it.
        let _ = a.update(key(keyboard::key::Named::Escape));
        assert!(a.file.as_ref().unwrap().picked.is_none());
        let _ = a.update(Message::Pick(Pick::Start(Place { piece: 0, at: 0 })));
        let _ = a.update(Message::Pick(Pick::To(Place { piece: 0, at: 3 })));
        let _ = a.update(Message::Pointer(Pointer::Released));
        assert!(!a.file.as_ref().unwrap().picked.unwrap().held);
        let _ = a.update(Message::Select(Selected::Heading(1)));
        assert!(a.file.as_ref().unwrap().picked.is_none());
    }

    #[test]
    fn a_subheading_is_added_and_typed_in() {
        // S28 R1.
        let mut a = loaded("* a\n** b\n* c\n");
        a.file.as_mut().unwrap().folded = [0, 2].into();
        let _ = a.update(Message::HeadingAction(0, menu::HeadingAction::AddInside));
        let f = a.file.as_ref().unwrap();
        assert_eq!(f.doc.as_ref().unwrap().text(), "* a\n** b\n** \n* c\n");
        assert_eq!(f.selected, Selected::Heading(2));
        // Its parent opens; the other fold stays with its heading.
        assert_eq!(f.folded, [3].into());
        let cursor = f.editor.as_ref().unwrap().content.cursor().position;
        assert_eq!((cursor.line, cursor.column), (0, 3));
        let _ = a.update(Message::StopEditing);
        a.undo(false);
        assert_eq!(
            a.file.as_ref().unwrap().doc.as_ref().unwrap().text(),
            "* a\n** b\n* c\n"
        );
    }

    #[test]
    fn headings_drop_before_inside_and_after_others() {
        // S28 R3, R4.
        let (handle, sent) = crate::worker::Handle::recording();
        let mut a = loaded("* a\n** a1\n* b\n* c\n");
        let _ = a.update(Message::Worker(Event::Ready(handle)));
        let drop_on = |a: &mut App, from: usize, to: usize, part| {
            let _ = a.update(Message::HoverHeading(from, true));
            let _ = a.update(Message::Pointer(Pointer::Pressed));
            for x in [10.0, 30.0] {
                let at = iced::Point::new(x, 50.0);
                let _ = a.update(Message::Pointer(Pointer::Moved(at)));
            }
            let _ = a.update(Message::HoverHeading(from, false));
            let _ = a.update(Message::HoverPart(to, part));
            let _ = a.view();
            let _ = a.update(Message::Pointer(Pointer::Released));
            sent.take().into_iter().find_map(|r| match r {
                Request::Run(op) => Some(op),
                _ => None,
            })
        };
        let next_to = |op| match op {
            Some(Op::Reorder { heading, to, after }) => Some((heading.title, to.title, after)),
            _ => None,
        };
        let is = |f: &str, t: &str, after| Some((f.to_string(), t.to_string(), after));
        let op = drop_on(&mut a, 3, 0, drag::Part::Before);
        assert_eq!(next_to(op), is("c", "a", false));
        let op = drop_on(&mut a, 0, 2, drag::Part::After);
        assert_eq!(next_to(op), is("a", "b", true));
        let op = drop_on(&mut a, 3, 2, drag::Part::Inside);
        assert!(matches!(op, Some(Op::Refile { under: Some(u), .. }) if u.title == "b"));
        // Not into its own subtree, or onto itself.
        assert_eq!(drop_on(&mut a, 0, 1, drag::Part::After), None);
        assert_eq!(drop_on(&mut a, 0, 0, drag::Part::Before), None);
    }

    #[test]
    fn capture_goes_under_a_chosen_heading() {
        // S28 R2.
        let (handle, sent) = crate::worker::Handle::recording();
        let mut a = loaded("* a\n** a1\n* b\n");
        let _ = a.update(Message::Worker(Event::Ready(handle)));
        let _ = a.update(Message::OpenCapture);
        assert!(sent.take().contains(&Request::Targets));
        let t = |path: &str, title: &str, level: usize| worker::RefileTarget {
            path: path.into(),
            heading: Some(HeadingRef {
                path: path.into(),
                index: 0,
                title: title.into(),
            }),
            outline: title.into(),
            level,
        };
        let file = a.capture.as_ref().unwrap().file.clone();
        let all = vec![
            t(&file, "Plants", 1),
            t(&file, "Roses", 2),
            t(&file, "Tools", 1),
            t("other.org", "Books", 1),
        ];
        let _ = a.update(Message::Worker(Event::Targets(Arc::new(all))));
        let places = |a: &App| -> Vec<String> {
            let c = a.capture.as_ref().unwrap();
            c.places.options().iter().map(|p| p.0.clone()).collect()
        };
        assert_eq!(places(&a), ["Plants", "Tools"]);
        let tools = capture_editor::Place("Tools".into());
        let _ = a.update(Message::CaptureUnder(tools.clone()));
        let _ = a.view();
        // Another file has other headings; the choice is gone.
        let _ = a.update(Message::CaptureFile("other.org".into()));
        assert_eq!(places(&a), ["Books"]);
        assert_eq!(a.capture.as_ref().unwrap().under, None);
        let _ = a.update(Message::CaptureFile(file));
        let _ = a.update(Message::CaptureUnder(tools));
        a.edit_text(Group::Typing, |c, _| {
            c.perform(Action::Edit(iced::widget::text_editor::Edit::Insert('x')));
            true
        });
        let _ = a.update(Message::CaptureSave);
        let target = sent.take().into_iter().find_map(|r| match r {
            Request::Run(Op::Capture { target, .. }) => Some(target),
            _ => None,
        });
        assert_eq!(
            target,
            Some(blossom_core::capture::Target::Heading {
                id: None,
                path: vec!["Tools".into()],
                first: false,
            })
        );
    }

    #[test]
    fn recently_edited_headings_come_first() {
        // S28 R5, R6.
        use crate::headings::Sort;
        use std::collections::BTreeSet;
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state.toml");
        let mut a = loaded("* a\n* b\n* c\n").with_state(Some(state.clone()));
        a.root = Some(PathBuf::from("/v"));
        let doc = |t: &str| Arc::new(Document::parse(t, Keywords::default()));
        let at = |s: u64| Revision {
            mtime_ns: s * 1_000_000_000,
            size: 1,
        };
        let path = a.file.as_ref().unwrap().path.clone();
        let mut disk = |t: &str, s| {
            let _ = a.update(Message::Worker(Event::Document(
                path.clone(),
                doc(t),
                at(s),
            )));
            let _ = a.update(Message::SortHeadings(Sort::Edited));
            let d = a.file.as_ref().unwrap().doc.clone().unwrap();
            let times = a.edit_times(&d);
            crate::headings::list(&d, Sort::Edited, &BTreeSet::new(), &[], &times)
        };
        assert_eq!(disk("* a\n* b\n* c\n", 10), [0, 1, 2], "nothing edited yet");
        assert_eq!(disk("* a\n* b\nmore\n* c\n", 20), [1, 0, 2]);
        assert_eq!(disk("* a\n* b\nmore\n* c\nmore\n", 30), [2, 1, 0]);
        // Known again after a restart.
        let kept = crate::edited::Edited::load(&state.with_file_name("edited.toml"));
        let last = doc("* a\n* b\nmore\n* c\nmore\n");
        let file = PathBuf::from("/v").join(&path);
        assert_eq!(
            kept.times(&file.to_string_lossy(), &last),
            [None, Some(20), Some(30)]
        );
    }

    /// Pictures of a week with many ongoing items.
    #[test]
    fn snap_agenda() {
        use crate::agenda::{AgendaMsg, Scope};
        use std::fmt::Write as _;
        if crate::snap::wanted().is_none() {
            return;
        }
        let mut a = loaded("* one\n");
        let _ = a.update(Message::Mode(Mode::Light));
        let _ = a.update(Message::ShowAgenda);
        let _ = a.update(Message::Agenda(AgendaMsg::Scope(Scope::Week)));
        let _ = a.update(Message::Agenda(AgendaMsg::ToggleMonths));
        let day = |n: i64| (a.today + chrono::Duration::days(n)).format("%Y-%m-%d %a");
        let mut text = format!(
            "* Meet Anna\n<{} 10:00-11:30>\n* Call\n<{} 15:00>\n* TODO Pay\nDEADLINE: <{}>\n",
            day(0),
            day(1),
            day(1)
        );
        for n in 0..9 {
            let _ = write!(
                text,
                "* TODO Project {n}\nSCHEDULED: <{}> DEADLINE: <{}>\n",
                day(-3 - n),
                day(4 + n)
            );
        }
        let keywords = Keywords::default();
        let doc = Document::parse(text, keywords.clone());
        let notes: Vec<_> = blossom_index::records("a.org", &doc, &keywords, 0)
            .into_iter()
            .map(blossom_index::Note::from)
            .collect();
        let (from, to) = a.agenda_place.fetch(&a.settings.agenda);
        let cal = blossom_index::calendar::build(&notes, from, to, a.today);
        let _ = a.update(Message::Worker(Event::Agenda(Arc::new(cal))));
        let theme = a.theme().unwrap();
        for h in [720, 1000] {
            crate::snap::save(&format!("week-{h}"), &theme, a.view(), (1200, h));
        }
        let _ = a.update(Message::Agenda(AgendaMsg::Bars(Some(70.0))));
        crate::snap::save("week-dragged", &theme, a.view(), (1200, 1000));
    }

    #[test]
    fn an_attached_file_has_its_menu() {
        // S31 R4, R5.
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("p.png"), b"x").unwrap();
        let mut a = loaded("* a\n[[file:p.png]]\n[[file:gone.pdf][the plan]]\n");
        a.root = Some(dir.path().to_path_buf());
        let _ = a.update(Message::Select(Selected::Heading(0)));
        let at = iced::Point::new(500.0, 300.0);
        let open = |a: &mut App, target: &str| -> Vec<(&str, bool)> {
            let _ = a.update(Message::LinkMenu(target.into()));
            let _ = a.update(Message::TextMenu(at));
            let target = a.menu.as_ref().unwrap().target.clone();
            let items = a.menu_items(&target);
            items
                .iter()
                .map(|i| (i.label, i.message.is_some()))
                .collect()
        };
        assert_eq!(
            open(&mut a, "file:p.png"),
            [
                ("Open", true),
                ("Show in folder", true),
                ("Copy path", true),
                ("Copy picture", true),
                ("Read text", true)
            ]
        );
        assert_eq!(
            open(&mut a, "file:gone.pdf"),
            [
                ("Open", false),
                ("Show in folder", false),
                ("Copy path", false)
            ]
        );
        // A web link has the text's menu.
        assert_eq!(open(&mut a, "https://x.org")[0].0, "Copy");
        a.config.import.ocr = Some("off".into());
        let _ = a.update(Message::Attachment(
            "p.png".into(),
            AttachmentAction::ReadText,
        ));
        assert!(a.log.last_text().unwrap().contains("switched off"));
    }

    #[test]
    fn text_read_from_a_picture_goes_where_it_is_wanted() {
        // S31 R2, R3.
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("p.png"), b"x").unwrap();
        let mut a = loaded("* a\n[[file:p.png]]\n* b\n");
        a.root = Some(dir.path().to_path_buf());
        // Whatever this machine has: the answer is given by hand below.
        a.config.import.ocr = Some("builtin".into());
        a.template.data_dir = Some(dir.path().to_path_buf());
        let read = |a: &mut App, r: Result<&str, &str>| {
            a.pictures
                .pretend_reading("a.org", Selected::Heading(0), "p.png");
            let _ = a.update(Message::TextRead(r.map(String::from).map_err(String::from)));
        };
        read(&mut a, Ok("  \n"));
        assert!(a.log.last_text().unwrap().contains("No text found"));
        assert!(a.panel().is_none());
        read(&mut a, Err("no model"));
        assert!(a.log.last_text().unwrap().contains("no model"));
        read(&mut a, Ok("Concert\n5 March 2099, 19:30\n"));
        assert!(a.panel().is_some());
        // Reading set nothing by itself.
        assert_eq!(text_of(&a), "* a\n[[file:p.png]]\n* b\n");
        // Another heading is chosen meanwhile: the picture's gets it.
        let _ = a.update(Message::Select(Selected::Heading(1)));
        let deadline = TextFound::Date(PlanningKind::Deadline, 0);
        let _ = a.update(Message::TextFound(deadline));
        let _ = a.update(Message::TextFound(TextFound::Insert));
        assert!(a.panel().is_none());
        assert_eq!(
            text_of(&a),
            "* a\nDEADLINE: <2099-03-05 Thu 19:30>\n[[file:p.png]]\n\nConcert\n\
             5 March 2099, 19:30\n* b\n"
        );
        read(&mut a, Ok("x"));
        let _ = a.update(key(keyboard::key::Named::Escape));
        assert!(a.panel().is_none());
    }

    #[test]
    fn a_heading_is_exported() {
        // S32 R1, R5, R6.
        let dir = tempfile::tempdir().unwrap();
        let text = "* one\n** two\nx\n* three\n";
        let mut a = loaded(text);
        let _ = a.update(Message::Pointer(Pointer::Moved(iced::Point::new(
            40.0, 80.0,
        ))));
        let _ = a.update(Message::MenuChoose(Box::new(Message::HeadingAction(
            0,
            menu::HeadingAction::Export,
        ))));
        let target = a.menu.as_ref().unwrap().target.clone();
        assert_eq!(target, menu::Target::Export(0));
        let labels: Vec<&str> = a.menu_items(&target).iter().map(|i| i.label).collect();
        assert_eq!(labels, ["PDF file", "Markdown file"]);
        // The toolbar's button offers the same.
        a.menu = None;
        let _ = a.update(Message::Select(Selected::Heading(1)));
        let _ = a.update(Message::OfferExport);
        assert_eq!(a.menu.as_ref().unwrap().target, menu::Target::Export(1));
        // No file picked: nothing is said.
        let said = a.log.last_text().map(String::from);
        let _ = a.update(Message::Exported(None));
        assert_eq!(a.log.last_text().map(String::from), said);
        let to = dir.path().join("one.pdf");
        let _ = a.update(Message::Exported(Some(Ok((to.clone(), 1)))));
        assert_eq!(
            a.log.last_text().unwrap(),
            format!("Exported to {}; 1 picture couldn't be read", to.display())
        );
        assert_eq!(a.log.made(), Some(to.as_path()));
        // The next message takes the button away.
        let _ = a.update(Message::Exported(Some(Err("disk full".into()))));
        assert_eq!(a.log.last_text(), Some("Couldn't export: disk full"));
        assert_eq!(a.log.made(), None);
        assert_eq!(text_of(&a), text);
    }

    /// The app editing `text`, with a program to check it with, and the
    /// findings of one check.
    fn checked(text: &str, dir: &Path, findings: Vec<Finding>) -> App {
        let program = dir.join("offlinegloss");
        std::fs::write(&program, "").unwrap();
        let mut a = loaded(text);
        a.config.writing.program = Some(program.display().to_string());
        let _ = a.update(Message::Select(Selected::Heading(0)));
        let _ = a.update(Message::StartEditing);
        let _ = a.update(Message::Check(Check::Start));
        let id = writing_of(&a).job().unwrap();
        let _ = a.update(Message::Check(Check::Found(id, findings)));
        let _ = a.update(Message::Check(Check::Ended(
            id,
            Ok(blossom_semantic::writing::Report {
                findings: Vec::new(),
                missing: vec!["Grammar not checked: no model".into()],
            }),
        )));
        a
    }

    use blossom_semantic::writing::{Finding, Place};

    fn writing_of(a: &App) -> &crate::writing::Writing {
        &a.file.as_ref().unwrap().editor.as_ref().unwrap().writing
    }

    fn a_finding(category: &str, (start, end): (usize, usize), new: &str) -> Finding {
        Finding {
            category: category.into(),
            place: Some(Place { start, end }),
            reason: "Because of this and that.".into(),
            suggestions: vec![new.into()],
        }
    }

    #[test]
    fn a_checked_note_is_corrected() {
        // S33 R3–R5, R7.
        let dir = tempfile::tempdir().unwrap();
        let text = "* a\nTeh cat. She have it. We utilize it, teh end.\n";
        let mut a = checked(
            text,
            dir.path(),
            vec![
                a_finding("spelling", (4, 7), "The"),
                a_finding("grammar", (13, 25), "She has it."),
                a_finding("simpler_word", (29, 36), "use"),
            ],
        );
        let ids: Vec<u64> = writing_of(&a).items.iter().map(|i| i.id).collect();
        assert_eq!(writing_of(&a).missing.len(), 1);
        // Choosing one selects its words.
        let _ = a.update(Message::Check(Check::Choose(ids[2])));
        let ed = |a: &App| {
            a.file
                .as_ref()
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .content
                .selection()
        };
        assert_eq!(ed(&a).as_deref(), Some("utilize"));
        let _ = a.view();
        // Correct two of them, one undo step each.
        let _ = a.update(Message::Check(Check::Use(ids[1], 0)));
        let _ = a.update(Message::Check(Check::Use(ids[2], 0)));
        let new = "* a\nTeh cat. She has it. We use it, teh end.\n";
        assert_eq!(text_of(&a), new);
        assert_eq!(writing_of(&a).items.len(), 1);
        let _ = a.update(Message::Undo);
        assert!(text_of(&a).contains("She has it. We utilize"));
        // Typing in the word takes its mark away; nothing else is changed.
        let _ = a.update(Message::Check(Check::Choose(ids[0])));
        let _ = a.update(Message::EditorAction(Action::Edit(Edit::Insert('x'))));
        assert!(writing_of(&a).items.is_empty());
        let before = text_of(&a);
        let _ = a.update(Message::Check(Check::Use(ids[0], 0)));
        assert_eq!(text_of(&a), before);
    }

    #[test]
    fn checking_stays_out_of_the_way() {
        // S33 R1, R2, R5, R7.
        let dir = tempfile::tempdir().unwrap();
        let spelling = |at| a_finding("spelling", at, "the");
        let text = "* a\nteh teh odd\n";
        let mut a = checked(text, dir.path(), vec![spelling((4, 7)), spelling((8, 11))]);
        // Its own words: both places go.
        let id = writing_of(&a).items[0].id;
        let _ = a.update(Message::Check(Check::AddWord(id)));
        assert!(writing_of(&a).items.is_empty());
        let _ = a.update(Message::Check(Check::Added("teh".into(), Err("no".into()))));
        assert!(a.log.last_text().unwrap().contains("Couldn't add “teh”"));
        // Grammar can be stopped; what comes later is dropped.
        let _ = a.update(Message::Check(Check::Grammar));
        let job = writing_of(&a).job().unwrap();
        let _ = a.update(Message::Check(Check::Cancel));
        let _ = a.update(Message::Check(Check::Found(job, vec![spelling((4, 7))])));
        assert!(writing_of(&a).items.is_empty());
        // No program: it is said, and nothing breaks.
        a.config.writing.program = Some("/nowhere/offlinegloss".into());
        let _ = a.update(Message::Check(Check::Start));
        assert!(writing_of(&a).missing[0].contains("/nowhere/offlinegloss"));
        let _ = a.view();
        let _ = a.update(Message::Check(Check::Close));
        assert!(!writing_of(&a).open);
        assert_eq!(text_of(&a), text);
    }

    #[test]
    fn the_writing_settings_are_kept() {
        // S33 R6, R9.
        use settings_panel::WritingSetting;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut a = app();
        a.config_path = Some(path.clone());
        let _ = a.update(Message::Check(Check::Settings));
        let set = |m| Message::Setting(Setting::Writing(m));
        let _ = a.update(set(WritingSetting::Server("http://h:7737".into())));
        let token = blossom_vault::config::Secret("s3cret".into());
        let _ = a.update(set(WritingSetting::Token(token.clone())));
        let _ = a.update(set(WritingSetting::Apply));
        assert_eq!(a.config.writing.server.as_deref(), Some("http://h:7737"));
        assert_eq!(a.config.writing.token, Some(token));
        assert!(!format!("{:?}", a.settings_panel).contains("s3cret"));
        assert!(!a.log.text().contains("s3cret"));
        let _ = a.update(set(WritingSetting::Ready(vec![(true, "ok".into())])));
        let _ = a.view();
    }

    /// The findings list beside and under the text, and its settings.
    #[test]
    fn snap_check() {
        if crate::snap::wanted().is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let mut a = checked(
            "* Trip\nI has went to teh shop. She have waited in order to utilize it. 我们去了。\n",
            dir.path(),
            vec![
                a_finding("spelling", (21, 24), "the"),
                a_finding("grammar", (7, 30), "I went to teh shop."),
                a_finding("simpler_word", (47, 58), "to"),
            ],
        );
        let id = writing_of(&a).items[2].id;
        let _ = a.update(Message::Check(Check::Choose(id)));
        for (mode, name) in [(Mode::Light, "light"), (Mode::Dark, "dark")] {
            let _ = a.update(Message::Mode(mode));
            let theme = a.theme().unwrap();
            for size in [(1200, 800), (1800, 800)] {
                crate::snap::save(&format!("check-{name}-{}", size.0), &theme, a.view(), size);
            }
        }
        let _ = a.update(Message::Mode(Mode::Light));
        let _ = a.update(Message::Check(Check::Settings));
        let ready = blossom_semantic::writing::Checker::Program("/nowhere".into());
        let lines = blossom_semantic::writing::ready(&ready);
        let _ = a.update(Message::Setting(Setting::Writing(
            settings_panel::WritingSetting::Ready(lines),
        )));
        crate::snap::save("check-settings", &a.theme().unwrap(), a.view(), (1200, 800));
    }

    /// Results by meaning with a word no note has, and the button that
    /// reads the notes again (S34 R1, R4).
    #[test]
    fn snap_meaning() {
        let mut a = loaded("* Mapping\nThe columns we agreed on.\n* Tea\n");
        let _ = a.update(Message::Mode(Mode::Light));
        a.config.semantic.model = Some("server".into());
        let query = "what is left for crosswalk task";
        let _ = a.update(Message::SearchInput(query.into()));
        let _ = a.update(Message::SearchMeaning(true));
        for (notes, name) in [(1, "found"), (0, "nothing")] {
            let doc = Document::parse("* Mapping\nColumns.\n", Keywords::default());
            let _ = a.update(Message::Worker(Event::Search(Arc::new(SearchResults {
                query: query.into(),
                meaning: true,
                notes: blossom_index::records("a.org", &doc, &Keywords::default(), 0)
                    .into_iter()
                    .take(notes)
                    .map(blossom_index::Note::from)
                    .collect(),
                scores: vec![0.8; notes],
                lines: vec!["Columns: source, target, valid from".into(); notes],
                absent: vec!["crosswalk".into()],
                ground: crate::answers::Ground::default(),
            }))));
            let theme = a.theme().unwrap();
            crate::snap::save(&format!("meaning-{name}"), &theme, a.view(), (1200, 400));
        }
        let _ = a.update(Message::Setting(Setting::Open));
        let _ = a.update(Message::Setting(Setting::Section(
            crate::settings_panel::Section::Search,
        )));
        crate::snap::save(
            "meaning-settings",
            &a.theme().unwrap(),
            a.view(),
            (1200, 1000),
        );
        // Pressing it is safe with no notes folder's worker running.
        let _ = a.update(Message::Setting(Setting::Refresh));
    }

    /// The answer above the results: the button, writing, the answer, none,
    /// and what is left to do (S35 R2 to R5).
    #[test]
    fn snap_answers() {
        use crate::answers::{Ground, State};
        let mut a = loaded("* Mapping\nThe columns we agreed on.\n* Tea\n");
        let _ = a.update(Message::Mode(Mode::Light));
        a.template.data_dir = Some(PathBuf::from("/nowhere"));
        let query = "which columns did we agree on";
        let _ = a.update(Message::SearchInput(query.into()));
        let _ = a.update(Message::SearchMeaning(true));
        let doc = Document::parse("* Mapping\nColumns.\n", Keywords::default());
        let notes: Vec<blossom_index::Note> =
            blossom_index::records("a.org", &doc, &Keywords::default(), 0)
                .into_iter()
                .map(blossom_index::Note::from)
                .collect();
        let passage = blossom_semantic::Passage {
            hit: blossom_semantic::Hit {
                index: 0,
                score: 0.9,
                part: 0,
            },
            text: "Mapping\nColumns: source, target, valid from".into(),
        };
        let mut found = SearchResults {
            query: query.into(),
            meaning: true,
            scores: vec![0.8; notes.len()],
            lines: vec!["Columns: source, target, valid from".into(); notes.len()],
            ground: Ground::new(query, &notes, vec![passage], None),
            notes: notes.clone(),
            ..Default::default()
        };
        let snap = |a: &App, name: &str| {
            let theme = a.theme().unwrap();
            crate::snap::save(&format!("answer-{name}"), &theme, a.view(), (1200, 420));
        };
        let _ = a.update(Message::Worker(Event::Search(Arc::new(found.clone()))));
        snap(&a, "button");
        // The model isn't there: it says what it would download.
        let _ = a.update(Message::Answer);
        assert!(matches!(a.asked.as_ref().unwrap().state, State::NeedsModel));
        snap(&a, "model");
        let id = a.asked.as_ref().unwrap().id;
        a.asked.as_mut().unwrap().state = State::Writing;
        *a.asked.as_ref().unwrap().written.lock().unwrap() = "The columns are source".into();
        snap(&a, "writing");
        // Another search's answer isn't taken for this one's.
        let _ = a.update(Message::Answered(id + 7, Err("late".into())));
        assert!(matches!(a.asked.as_ref().unwrap().state, State::Writing));
        let _ = a.update(Message::Answered(
            id,
            Ok(blossom_semantic::Answer {
                text: "The columns are source, target and valid from.".into(),
                quote: Some("Columns: source, target, valid from".into()),
                source: Some(0),
            }),
        ));
        snap(&a, "done");
        let _ = a.update(Message::Answered(
            id,
            Ok(blossom_semantic::Answer {
                text: String::new(),
                quote: Some("Columns: source, target, valid from".into()),
                source: Some(0),
            }),
        ));
        snap(&a, "none");
        // Stop throws it away and stops the job.
        let cancel = a.asked.as_ref().unwrap().cancel.clone();
        let _ = a.update(Message::AnswerStop);
        assert!(a.asked.is_none() && cancel.load(std::sync::atomic::Ordering::Relaxed));
        let open = |item: Option<&str>| blossom_semantic::Open {
            index: 0,
            item: item.map(Into::into),
        };
        let left = vec![open(None), open(Some("ask Tom for the 2025 file"))];
        found.ground = Ground::new(query, &notes, Vec::new(), Some(left));
        let _ = a.update(Message::Worker(Event::Search(Arc::new(found))));
        snap(&a, "left");
        // Where the model is chosen (S36 R3, R5).
        let _ = a.update(Message::Setting(Setting::Open));
        let _ = a.update(Message::Setting(Setting::Section(
            settings_panel::Section::Import,
        )));
        crate::snap::save(
            "import-settings",
            &a.theme().unwrap(),
            a.view(),
            (1200, 1100),
        );
    }

    /// An imported email with its summary, apart from the letter (S36 R7,
    /// R8).
    #[test]
    fn snap_imported_email() {
        if crate::snap::wanted().is_none() {
            return;
        }
        let summary = blossom_semantic::Summary {
            text: "Anna sums up Monday's meeting on the crosswalk table. The team settled on \
                   four columns and moves the load to January."
                .into(),
            points: vec![
                "Columns: source code, target code, valid from, owner".into(),
                "The 2025 file is loaded first".into(),
            ],
            actions: vec!["Sergey: send the mapping rules by 8 January".into()],
            tags: Vec::new(),
        };
        let note = format!(
            "* Crosswalk file for 2027 :work:\n:PROPERTIES:\n:FROM: Anna Berg <anna@example.com>\n\
             :END:\n{}\n\n-----\n\nHi Sergey,\n\nto sum up Monday's meeting: four columns.\n",
            summary.org()
        );
        let mut a = loaded(&note);
        let _ = a.update(Message::Mode(Mode::Light));
        let _ = a.update(Message::Select(Selected::Heading(0)));
        crate::snap::save("imported", &a.theme().unwrap(), a.view(), (1200, 700));
    }

    /// The panel with a picture's text, and the note's toolbar.
    #[test]
    fn snap_pictures() {
        if crate::snap::wanted().is_none() {
            return;
        }
        let mut a = loaded("* Concert\nCome along.\n");
        let _ = a.update(Message::Mode(Mode::Light));
        let _ = a.update(Message::Select(Selected::Heading(0)));
        let theme = a.theme().unwrap();
        a.log.push(
            log::Kind::Done,
            "Exported to /home/me/Concert.pdf",
            Instant::now(),
        );
        a.log.offer_folder(PathBuf::from("/home/me/Concert.pdf"));
        for width in [1200, 1000, 800] {
            crate::snap::save(&format!("toolbar-{width}"), &theme, a.view(), (width, 400));
        }
        let _ = a.update(Message::StartEditing);
        crate::snap::save("toolbar-edit", &theme, a.view(), (1200, 500));
        let _ = a.update(Message::StopEditing);
        a.pictures
            .pretend_reading("a.org", Selected::Heading(0), "attachments/a/poster.jpg");
        let _ = a.update(Message::TextRead(Ok(
            "City Choir\nWinter concert\n5 March 2099, 19:30\nMain Hall, tickets until 3/4/2099"
                .into(),
        )));
        crate::snap::save("read-text", &theme, a.view(), (1200, 700));
    }

    /// Pictures of the outline while dragging, and of capture.
    #[test]
    fn snap_placing() {
        if crate::snap::wanted().is_none() {
            return;
        }
        let mut a = loaded("* Garden\n** TODO Dig\n** Water\n* Ideas\n* Books\n");
        let _ = a.update(Message::Mode(Mode::Light));
        let theme = a.theme().unwrap();
        let _ = a.update(Message::HoverHeading(4, true));
        let _ = a.update(Message::Pointer(Pointer::Pressed));
        for y in [300.0, 215.0] {
            let at = iced::Point::new(330.0, y);
            let _ = a.update(Message::Pointer(Pointer::Moved(at)));
        }
        let _ = a.update(Message::HoverPart(2, drag::Part::Before));
        crate::snap::save("drag", &theme, a.view(), (1200, 500));
        a.drag = None;
        let _ = a.update(Message::OpenCapture);
        crate::snap::save("capture", &theme, a.view(), (1200, 500));
    }

    #[test]
    fn images_load_once_and_attachments_are_linked() {
        let mut a = loaded("* one\n[[file:pic.png]]\n* two\n");
        let _ = a.update(Message::Select(Selected::Heading(0)));
        // Without a worker nothing is requested, so mark it as a worker would.
        let f = a.file.as_mut().unwrap();
        assert_eq!(read::image_paths(&f.blocks), ["pic.png"]);
        let _ = a.update(Message::Worker(Event::Image {
            file: "a.org".into(),
            path: "pic.png".into(),
            data: None,
        }));
        assert!(matches!(
            a.file.as_ref().unwrap().pictures.get("pic.png"),
            Some(Picture::Missing)
        ));
        // Attached while reading: linked at the end of the selected heading.
        let _ = a.update(Message::Worker(Event::Attached {
            file: "a.org".into(),
            link: "attachments/a/x.png".into(),
        }));
        assert_eq!(
            text_of(&a),
            "* one\n[[file:pic.png]]\n[[file:attachments/a/x.png]]\n* two\n"
        );
        // While editing: at the cursor.
        let _ = a.update(Message::Select(Selected::Heading(1)));
        let _ = a.update(Message::StartEditing);
        let _ = a.update(Message::EditorAction(Action::Move(Motion::DocumentEnd)));
        let _ = a.update(Message::Worker(Event::Attached {
            file: "a.org".into(),
            link: "y.png".into(),
        }));
        assert!(
            text_of(&a).ends_with("* two\n[[file:y.png]]"),
            "{}",
            text_of(&a)
        );
        // Another file: not linked, reported.
        let _ = a.update(Message::Worker(Event::Attached {
            file: "b.org".into(),
            link: "z.png".into(),
        }));
        assert!(a.log.last_text().unwrap().contains("isn't linked"));
    }

    #[test]
    fn diagram_editor_opens_saves_and_closes() {
        let mut a = loaded("* one\n");
        let _ = a.update(Message::NewDiagram);
        assert!(a.diagram.as_ref().is_some_and(|d| d.link.is_none()));
        let rect = crate::excalidraw::Element::new(
            crate::excalidraw::Kind::Rectangle,
            0.0,
            0.0,
            "#000000",
        );
        let _ = a.update(Message::Diagram(draw::Edit::Add(Box::new(rect))));
        // Cancel with changes asks once.
        let _ = a.update(Message::DiagramCancel);
        assert!(a.diagram.is_some());
        let _ = a.update(Message::DiagramSave);
        // No worker in this test: pretend it answered.
        a.awaiting = Awaiting::Diagram;
        let _ = a.update(Message::Worker(Event::Attached {
            file: "a.org".into(),
            link: "attachments/a/d.svg".into(),
        }));
        assert!(a.diagram.is_none());
        assert!(text_of(&a).contains("[[file:attachments/a/d.svg]]"));
        let _ = a.update(Message::Worker(Event::Diagram {
            file: "a.org".into(),
            path: "attachments/a/d.svg".into(),
            scene: Box::default(),
            base: None,
        }));
        assert!(a.diagram.as_ref().is_some_and(|d| d.link.is_some()));
        let _ = a.update(Message::DiagramCancel);
        assert!(a.diagram.is_none());
    }

    #[test]
    fn opening_a_file_selects_intro_then_follows_clicks() {
        let mut a = app();
        let _ = a.update(Message::Worker(Event::Opened(PathBuf::from("/v"))));
        assert_eq!(a.title(), "v — Blossom");
        let _ = a.update(Message::SelectFile("a.org".into()));
        let _ = a.update(Message::Worker(Event::Document(
            "a.org".into(),
            doc("Intro *text*\n* TODO one\nbody of one\n* two\n"),
            rev(1),
        )));
        let f = a.file.as_ref().unwrap();
        assert_eq!(f.selected, Selected::Intro);
        assert!(matches!(&f.blocks[..], [Block::Paragraph(_)]));
        let _ = a.update(Message::Select(Selected::Heading(0)));
        let f = a.file.as_ref().unwrap();
        assert_eq!(f.blocks.len(), 1);
        assert_eq!(a.title(), "a.org — v — Blossom");
        // A document for another file is ignored.
        let _ = a.update(Message::Worker(Event::Document(
            "b.org".into(),
            doc("* x\n"),
            rev(1),
        )));
        assert_eq!(a.file.as_ref().unwrap().titles.len(), 2);
    }

    #[test]
    fn outside_edit_keeps_selection_when_possible() {
        let mut a = loaded("* one\n* two\nold\n");
        let _ = a.update(Message::Select(Selected::Heading(1)));
        let _ = a.update(Message::ToggleFold(1));
        let _ = a.update(Message::Worker(Event::Document(
            "a.org".into(),
            doc("* one\n* two\nnew body\n"),
            rev(2),
        )));
        let f = a.file.as_ref().unwrap();
        assert_eq!(f.selected, Selected::Heading(1));
        assert!(matches!(&f.blocks[..], [Block::Paragraph(s)] if s[0].text == "new body"));
        let _ = a.update(Message::Worker(Event::Document(
            "a.org".into(),
            doc("* only\n"),
            rev(3),
        )));
        assert_eq!(a.file.as_ref().unwrap().selected, Selected::Heading(0));
        assert!(a.file.as_ref().unwrap().folded.is_empty());
        let _ = a.update(Message::Worker(Event::Missing("a.org".into())));
        assert!(a.file.as_ref().unwrap().missing);
    }

    #[test]
    fn section_editing_splices_and_keeps_the_next_heading() {
        let mut a = loaded("* one\nbody\n* two\n");
        let _ = a.update(Message::Select(Selected::Heading(0)));
        let _ = a.update(Message::StartEditing);
        let ed = a.file.as_ref().unwrap().editor.as_ref().unwrap();
        assert_eq!(ed.content.text(), "* one\nbody\n");
        let _ = a.update(Message::EditorAction(Action::Move(Motion::DocumentEnd)));
        type_text(&mut a, "more");
        // Typing at the empty last line would join "* two"; a line break is kept.
        assert_eq!(text_of(&a), "* one\nbody\nmore\n* two\n");
        // Deleting the final line break keeps it in the file too.
        for _ in 0..5 {
            let _ = a.update(Message::EditorAction(Action::Edit(Edit::Backspace)));
        }
        assert_eq!(text_of(&a), "* one\nbody\n* two\n");
        // Typing a new heading in the editor shows up in the outline.
        let _ = a.update(Message::EditorAction(Action::Move(Motion::DocumentStart)));
        type_text(&mut a, "* zero\n");
        let f = a.file.as_ref().unwrap();
        assert_eq!(f.doc.as_ref().unwrap().headings().len(), 3);
        assert_eq!(f.selected, Selected::Heading(0));
        assert_eq!(a.save_state(f), "Saving…");
    }

    #[test]
    fn enter_continues_and_ends_lists() {
        let mut a = loaded("* h\n- [X] milk");
        let _ = a.update(Message::Select(Selected::Heading(0)));
        let _ = a.update(Message::StartEditing);
        let _ = a.update(Message::EditorAction(Action::Move(Motion::DocumentEnd)));
        let _ = a.update(Message::EditorCommand(Command::Enter));
        type_text(&mut a, "eggs");
        assert_eq!(text_of(&a), "* h\n- [X] milk\n- [ ] eggs");
        let _ = a.update(Message::EditorCommand(Command::Enter));
        let _ = a.update(Message::EditorCommand(Command::Enter));
        assert_eq!(text_of(&a), "* h\n- [X] milk\n- [ ] eggs\n");
        // Undo steps back over the list edits.
        let _ = a.update(Message::Undo);
        assert_eq!(text_of(&a), "* h\n- [X] milk\n- [ ] eggs\n- [ ] ");
    }

    #[test]
    fn metadata_panel_edits_the_heading() {
        let mut a = loaded("* buy milk\n");
        let _ = a.update(Message::Select(Selected::Heading(0)));
        let _ = a.update(Message::SetKeyword("TODO".into()));
        let _ = a.update(Message::SetPriority("A".into()));
        let _ = a.update(Message::Input(Field::Tags, "home, errand".into()));
        let _ = a.update(Message::Apply(Field::Tags));
        let _ = a.update(Message::Input(Field::Deadline, "tomorrow 09:30".into()));
        let _ = a.update(Message::Apply(Field::Deadline));
        assert_eq!(
            text_of(&a),
            "* TODO [#A] buy milk  :home:errand:\nDEADLINE: <2026-11-24 Tue 09:30>\n"
        );
        // Shown in words (S14 R13); Enter on it unchanged writes nothing.
        assert_eq!(
            a.file.as_ref().unwrap().inputs.deadline,
            "Tue 24 Nov 2026 09:30"
        );
        let before = text_of(&a);
        let _ = a.update(Message::Apply(Field::Deadline));
        assert_eq!(text_of(&a), before);
        // An empty field clears the date (S14 R8).
        let _ = a.update(Message::Input(Field::Deadline, String::new()));
        let _ = a.update(Message::Apply(Field::Deadline));
        let _ = a.update(Message::SetKeyword(NONE.into()));
        assert_eq!(text_of(&a), "* [#A] buy milk  :home:errand:\n");
        let _ = a.update(Message::Input(Field::Scheduled, "next week".into()));
        let _ = a.update(Message::Apply(Field::Scheduled));
        assert!(a.log.last_text().unwrap().contains("Couldn't read"));
        // Each change is its own undo step.
        let _ = a.update(Message::Undo);
        let _ = a.update(Message::Undo);
        assert!(text_of(&a).contains("DEADLINE"));
    }

    fn key(named: keyboard::key::Named) -> Message {
        Message::Key(keyboard::Event::KeyPressed {
            key: Key::Named(named),
            modified_key: Key::Named(named),
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            text: None,
            repeat: false,
        })
    }

    #[test]
    fn a_tag_change_keeps_the_editor_cursor_inside_the_text() {
        // S24 R1: the editor's cursor at the end of a heading line that a
        // removed tag shortens was put back past the end, and cosmic-text
        // panicked ("shape_until_cursor invalid cursor") on the next layout.
        let mut a = loaded("* buy milk  :home:errand:\nnote\n");
        let _ = a.update(Message::Select(Selected::Heading(0)));
        let _ = a.update(Message::StartEditing);
        let end = "* buy milk  :home:errand:".len();
        let at = |a: &App| {
            a.file
                .as_ref()
                .unwrap()
                .editor
                .as_ref()
                .unwrap()
                .content
                .cursor()
        };
        let place = |a: &mut App, line, column| {
            let ed = a.file.as_mut().unwrap().editor.as_mut().unwrap();
            ed.content.move_to(text_editor::Cursor {
                position: text_editor::Position { line, column },
                selection: Some(text_editor::Position { line: 1, column: 4 }),
            });
        };
        place(&mut a, 0, end);
        assert_eq!(at(&a).position.column, end);
        let _ = a.update(Message::TagRemove("errand".into()));
        let _ = a.update(Message::TagRemove("home".into()));
        assert_eq!(text_of(&a), "* buy milk\nnote\n");
        let fits = |a: &App, p: text_editor::Position| {
            let c = &a.file.as_ref().unwrap().editor.as_ref().unwrap().content;
            c.line(p.line).is_some_and(|l| p.column <= l.text.len())
        };
        let c = at(&a);
        assert!(fits(&a, c.position), "{c:?}");
        assert!(c.selection.is_none_or(|p| fits(&a, p)), "{c:?}");
    }

    #[test]
    fn tags_are_chips_with_suggestions() {
        // S14 R10–R12.
        let mut a = loaded("* buy milk\n");
        let _ = a.update(Message::Select(Selected::Heading(0)));
        a.tags = Arc::new(vec![("errand".into(), 4), ("home".into(), 2)]);
        // A space ends a tag; the rest stays in the field.
        let _ = a.update(Message::Input(Field::Tags, "home e".into()));
        assert_eq!(text_of(&a), "* buy milk  :home:\n");
        assert_eq!(a.file.as_ref().unwrap().inputs.tag_draft, "e");
        // ↓ highlights "errand", Enter takes it.
        let _ = a.update(key(keyboard::key::Named::ArrowDown));
        assert_eq!(a.file.as_ref().unwrap().inputs.tag_pick, Some(0));
        let _ = a.view();
        let _ = a.update(Message::Apply(Field::Tags));
        assert_eq!(text_of(&a), "* buy milk  :home:errand:\n");
        assert_eq!(a.file.as_ref().unwrap().inputs.tag_draft, "");
        // A refused character changes nothing and says why.
        let _ = a.update(Message::Input(Field::Tags, "a-b".into()));
        assert!(a.file.as_ref().unwrap().inputs.tag_hint.is_some());
        assert_eq!(a.file.as_ref().unwrap().inputs.tag_draft, "");
        // × removes a chip.
        let _ = a.update(Message::TagRemove("home".into()));
        assert_eq!(text_of(&a), "* buy milk  :errand:\n");
    }

    #[test]
    fn the_date_picker_sets_and_clears_dates() {
        // S14 R7–R9.
        use meta::PickerMsg;
        let mut a = loaded("* call\nSCHEDULED: <2026-11-20 Fri +1w>\n");
        let _ = a.update(Message::Select(Selected::Heading(0)));
        let _ = a.update(Message::Picker(PickerMsg::Toggle(Field::Scheduled)));
        let day = |a: &App| {
            a.file
                .as_ref()
                .unwrap()
                .inputs
                .picker
                .as_ref()
                .map(|p| p.day)
        };
        assert_eq!(day(&a), NaiveDate::from_ymd_opt(2026, 11, 20));
        let _ = a.view();
        // → and ↓ move by a day and a week; Enter picks; the repeater stays.
        let _ = a.update(key(keyboard::key::Named::ArrowRight));
        let _ = a.update(key(keyboard::key::Named::ArrowDown));
        let _ = a.update(key(keyboard::key::Named::Enter));
        assert_eq!(text_of(&a), "* call\nSCHEDULED: <2026-11-28 Sat +1w>\n");
        assert!(day(&a).is_none(), "closed");
        // A deadline with a time.
        let _ = a.update(Message::Picker(PickerMsg::Toggle(Field::Deadline)));
        let _ = a.update(Message::Picker(PickerMsg::Time("17:00".into())));
        let d = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let _ = a.update(Message::Picker(PickerMsg::Day(d)));
        assert!(text_of(&a).contains("DEADLINE: <2026-12-01 Tue 17:00>"));
        // No date clears; Esc closes without a change.
        let _ = a.update(Message::Picker(PickerMsg::Toggle(Field::Deadline)));
        let _ = a.update(Message::Picker(PickerMsg::NoDate));
        assert!(!text_of(&a).contains("DEADLINE"));
        let _ = a.update(Message::Picker(PickerMsg::Toggle(Field::Scheduled)));
        let _ = a.update(key(keyboard::key::Named::Escape));
        assert!(day(&a).is_none());
        assert!(text_of(&a).contains("<2026-11-28 Sat +1w>"));
    }

    #[test]
    fn capture_has_the_metadata_panel() {
        // S14 R5.
        let mut a = loaded("* one\n");
        let _ = a.update(Message::OpenCapture);
        let label = capture_editor::template_label;
        let todo = label(&a.template.templates[1]);
        let _ = a.update(Message::CaptureTemplate(todo));
        for c in "pay rent".chars() {
            let _ = a.update(Message::EditorAction(Action::Edit(Edit::Insert(c))));
        }
        let _ = a.update(Message::SetPriority("A".into()));
        let _ = a.update(Message::Input(Field::Tags, "home ".into()));
        let _ = a.update(Message::Input(Field::Deadline, "2026-12-01".into()));
        let _ = a.update(Message::Apply(Field::Deadline));
        let _ = a.view();
        let entry = a.capture.as_ref().unwrap().entry();
        assert_eq!(
            entry,
            "* TODO [#A] pay rent  :home:\nDEADLINE: <2026-12-01 Tue>"
        );
        // The open file is untouched; one Undo takes back the last change.
        assert_eq!(text_of(&a), "* one\n");
        let _ = a.update(Message::EditorCommand(Command::Undo));
        assert!(!a.capture.as_ref().unwrap().entry().contains("DEADLINE"));
    }

    #[test]
    fn right_click_menus_on_headings() {
        // S19 R1, R5.
        let mut a = loaded("* TODO one\n* two\n");
        let at = iced::Point::new(40.0, 80.0);
        let _ = a.update(Message::HoverHeading(0, true));
        let _ = a.update(Message::Pointer(Pointer::Moved(at)));
        let _ = a.update(Message::Pointer(Pointer::RightPressed));
        let m = a.menu.as_ref().unwrap();
        assert_eq!((m.target.clone(), m.at), (menu::Target::Heading(0), at));
        assert_eq!(a.file.as_ref().unwrap().selected, Selected::Heading(0));
        let labels: Vec<&str> = a
            .menu_items(&menu::Target::Heading(0))
            .iter()
            .map(|i| i.label)
            .collect();
        assert_eq!(
            labels,
            [
                "Edit",
                "Add subheading",
                "Move to…",
                "Mark done",
                "Export…",
                "Archive",
                "Delete"
            ]
        );
        // No keyword: no Mark done.
        assert_eq!(a.menu_items(&menu::Target::Heading(1)).len(), 6);
        let _ = a.view();
        // ↓ four times, Enter: Mark done.
        for _ in 0..4 {
            let _ = a.update(key(keyboard::key::Named::ArrowDown));
        }
        let _ = a.update(key(keyboard::key::Named::Enter));
        assert!(a.menu.is_none());
        assert!(text_of(&a).starts_with("* DONE one\nCLOSED:"));
        // Delete, then Undo brings it back.
        let _ = a.update(Message::MenuChoose(Box::new(Message::HeadingAction(
            1,
            menu::HeadingAction::Delete,
        ))));
        assert!(!text_of(&a).contains("two"));
        let _ = a.update(Message::Undo);
        assert!(text_of(&a).contains("* two"));
        // A press outside closes the menu; inside it doesn't.
        let _ = a.update(Message::Pointer(Pointer::RightPressed));
        let _ = a.update(Message::MenuHover(true));
        let _ = a.update(Message::Pointer(Pointer::Pressed));
        assert!(a.menu.is_some());
        let _ = a.update(Message::MenuHover(false));
        let _ = a.update(Message::Pointer(Pointer::Pressed));
        assert!(a.menu.is_none());
    }

    #[test]
    fn right_click_menus_on_files() {
        // S19 R2–R4, R6.
        let (handle, sent) = crate::worker::Handle::recording();
        let mut a = loaded("* one\n");
        let _ = a.update(Message::Worker(Event::Ready(handle)));
        let info = |p: &str| FileInfo {
            path: p.into(),
            headings: 0,
            open_tasks: 0,
            conflict: false,
            modified_ns: 0,
        };
        a.files = Arc::new(vec![
            info("a.org"),
            info("work/b.org"),
            info("work/Old.org"),
            info("C.org"),
        ]);
        let _ = a.update(Message::HoverFile("work/b.org".into(), true));
        let _ = a.update(Message::Pointer(Pointer::RightPressed));
        assert_eq!(
            a.menu.as_ref().unwrap().target,
            menu::Target::File("work/b.org".into())
        );
        let _ = a.view();
        // Rename keeps the folder; the field says what it will be.
        let _ = a.update(Message::MenuChoose(Box::new(Message::FileAction(
            "work/b.org".into(),
            menu::FileAction::Rename,
        ))));
        assert_eq!(a.renaming.as_ref().unwrap().input, "b");
        let _ = a.update(Message::RenameInput("old".into()));
        assert!(
            a.renaming
                .as_ref()
                .unwrap()
                .target(&a.files)
                .unwrap_err()
                .contains("exists")
        );
        let _ = a.view();
        let _ = a.update(Message::RenameInput("garden".into()));
        let _ = a.update(Message::RenameSubmit);
        let ops: Vec<Op> = sent
            .take()
            .into_iter()
            .filter_map(|r| match r {
                Request::Run(op) => Some(op),
                _ => None,
            })
            .collect();
        assert_eq!(
            ops,
            [Op::RenameFile {
                from: "work/b.org".into(),
                to: "work/garden.org".into()
            }]
        );
        // Move to folder types the whole path; Esc closes it.
        let _ = a.update(Message::FileAction(
            "a.org".into(),
            menu::FileAction::MoveToFolder,
        ));
        assert_eq!(a.renaming.as_ref().unwrap().input, "a");
        let _ = a.update(key(keyboard::key::Named::Escape));
        assert!(a.renaming.is_none());
        // Delete goes to the trash.
        let _ = a.update(Message::FileAction("a.org".into(), menu::FileAction::Trash));
        assert!(
            sent.take()
                .iter()
                .any(|r| matches!(r, Request::Run(Op::TrashFile(p)) if p == "a.org"))
        );
        // A file with unsaved edits can't be renamed or deleted yet.
        let _ = a.update(Message::Select(Selected::Heading(0)));
        let _ = a.update(Message::StartEditing);
        let _ = a.update(Message::EditorAction(Action::Edit(Edit::Insert('x'))));
        let items = a.menu_items(&menu::Target::File("a.org".into()));
        assert!(items[0].message.is_none() && items[0].hint.contains("being saved"));
        assert!(
            items[2].message.is_some(),
            "Show in file manager still works"
        );
    }

    #[test]
    fn checkboxes_toggle_from_the_read_view() {
        let mut a = loaded("* list\n- [ ] one\n- [ ] two\n");
        let _ = a.update(Message::Select(Selected::Heading(0)));
        let Block::ListItem { offset, .. } = a.file.as_ref().unwrap().blocks[0].clone() else {
            panic!("a list item");
        };
        let _ = a.update(Message::ToggleCheckbox(offset));
        assert_eq!(text_of(&a), "* list\n- [X] one\n- [ ] two\n");
    }

    #[test]
    fn outside_change_merges_with_unsaved_edits() {
        let mut a = loaded("* one\n* two\n* three\n");
        let _ = a.update(Message::Select(Selected::Heading(2)));
        let _ = a.update(Message::StartEditing);
        let _ = a.update(Message::EditorAction(Action::Move(Motion::End)));
        type_text(&mut a, "!");
        // Emacs edits heading one meanwhile.
        let _ = a.update(Message::Worker(Event::Document(
            "a.org".into(),
            doc("* one (emacs)\n* two\n* three\n"),
            rev(2),
        )));
        assert_eq!(text_of(&a), "* one (emacs)\n* two\n* three!\n");
        let ed = a.file.as_ref().unwrap().editor.as_ref().unwrap();
        assert_eq!(ed.content.text(), "* three!\n");
        let ds = &a.disk["a.org"];
        assert_eq!(ds.base, Some(rev(2)));
        assert!(ds.dirty());
        // The save lands.
        let _ = a.update(Message::Worker(Event::Saved {
            path: "a.org".into(),
            text: Arc::new("* one (emacs)\n* two\n* three!\n".into()),
            revision: rev(3),
        }));
        assert!(!a.disk["a.org"].dirty());
        assert_eq!(a.save_state(a.file.as_ref().unwrap()), "");
    }

    fn flushes(requests: &[Request]) -> usize {
        requests
            .iter()
            .filter(|r| matches!(r, Request::Flush))
            .count()
    }

    fn saves(requests: &[Request]) -> Vec<String> {
        requests
            .iter()
            .filter_map(|r| match r {
                Request::Save { text, .. } => Some(text.to_string()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn closing_waits_for_a_save_merged_during_the_flush() {
        let (handle, sent) = crate::worker::Handle::recording();
        let mut a = loaded("* one\n* two\n");
        let _ = a.update(Message::Worker(Event::Ready(handle)));
        let _ = a.update(Message::Select(Selected::Heading(1)));
        let _ = a.update(Message::StartEditing);
        let _ = a.update(Message::EditorAction(Action::Move(Motion::End)));
        type_text(&mut a, "!");
        let _ = a.update(Message::CloseRequested);
        assert_eq!(flushes(&sent.take()), 1);
        // The flush's write was refused: Emacs changed heading one. The merge
        // is saved and flushed again before the app may exit.
        let _ = a.update(Message::Worker(Event::Stale {
            path: "a.org".into(),
            disk: Some((doc("* one (emacs)\n* two\n"), rev(2))),
        }));
        let sent_now = sent.take();
        assert_eq!(saves(&sent_now), ["* one (emacs)\n* two!\n"]);
        assert_eq!(flushes(&sent_now), 1);
        let _ = a.update(Message::Worker(Event::Flushed));
        assert!(a.closing && a.flushes == 1, "still waiting for the merge");
        let _ = a.update(Message::Worker(Event::Flushed));
        assert_eq!(a.flushes, 0);
    }

    #[test]
    fn a_stopped_worker_never_loses_edits() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        std::fs::write(root.join("a.org"), "* one\n").unwrap();
        let vault = blossom_vault::Vault::open(&root, Keywords::default(), &[]).unwrap();
        let read = || std::fs::read_to_string(root.join("a.org")).unwrap();
        let mut a = app();
        let (handle, _sent) = crate::worker::Handle::recording();
        let _ = a.update(Message::Worker(Event::Ready(handle)));
        let _ = a.update(Message::Worker(Event::Opened(root.clone())));
        let _ = a.update(Message::SelectFile("a.org".into()));
        let rev = vault.revision("a.org").unwrap();
        let _ = a.update(Message::Worker(Event::Document(
            "a.org".into(),
            doc("* one\n"),
            rev.unwrap(),
        )));
        let _ = a.update(Message::Select(Selected::Heading(0)));
        let _ = a.update(Message::SetKeyword("TODO".into()));
        // The worker dies with the save still waiting: the app writes it and
        // starts a new worker, which reopens the vault and the file.
        let _ = a.update(Message::Worker(Event::Stopped("boom".into())));
        assert_eq!(read(), "* TODO one\n");
        assert!(a.worker.is_none());
        assert_eq!(a.worker_runs, 1);
        assert_eq!(a.pending.as_ref().map(|o| &o.root), Some(&root));
        assert!(a.log.last_text().unwrap().contains("restarted"));
        let _ = a.update(Message::Worker(Event::Opened(root.clone())));
        assert_eq!(a.file.as_ref().map(|f| f.path.as_str()), Some("a.org"));
        assert!(a.log.last_text().unwrap().contains("restarted"));
        let rev = vault.revision("a.org").unwrap();
        let _ = a.update(Message::Worker(Event::Document(
            "a.org".into(),
            doc("* TODO one\n"),
            rev.unwrap(),
        )));
        // It keeps stopping: no more restarts, edits are written at once.
        for _ in 0..WORKER_RESTARTS {
            let _ = a.update(Message::Worker(Event::Stopped("boom".into())));
        }
        assert!(a.worker_failed);
        assert_eq!(a.worker_runs, WORKER_RESTARTS);
        let _ = a.update(Message::Select(Selected::Heading(0)));
        let _ = a.update(Message::SetKeyword(NONE.into()));
        assert_eq!(read(), "* one\n");
        // Another program changed the file: the text is kept beside it.
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(root.join("a.org"), "* emacs\n").unwrap();
        let _ = a.update(Message::SetKeyword("TODO".into()));
        assert_eq!(read(), "* emacs\n");
        assert!(a.log.last_text().unwrap().contains("a.org.unsaved-"));
    }

    #[test]
    fn switching_vaults_writes_unsaved_edits_first() {
        let (handle, sent) = crate::worker::Handle::recording();
        let mut a = loaded("* one\n");
        let _ = a.update(Message::Worker(Event::Ready(handle)));
        let _ = a.update(Message::SetKeyword("TODO".into()));
        let _ = sent.take();
        a.open_folder(PathBuf::from("/other"));
        let first = sent.take();
        assert_eq!(flushes(&first), 1);
        assert!(!first.iter().any(|r| matches!(r, Request::Open(_))));
        let _ = a.update(Message::Worker(Event::Flushed));
        let opened = sent.take();
        assert!(
            opened
                .iter()
                .any(|r| matches!(r, Request::Open(o) if o.root == std::path::Path::new("/other")))
        );
    }

    #[test]
    fn conflicting_change_asks_and_keeps_both_reachable() {
        let mut a = loaded("* one\n");
        let _ = a.update(Message::Select(Selected::Heading(0)));
        let _ = a.update(Message::StartEditing);
        let _ = a.update(Message::EditorAction(Action::Move(Motion::End)));
        type_text(&mut a, " mine");
        let _ = a.update(Message::Worker(Event::Stale {
            path: "a.org".into(),
            disk: Some((doc("* one theirs\n"), rev(2))),
        }));
        assert!(a.disk["a.org"].conflict.is_some());
        assert_eq!(text_of(&a), "* one mine\n");
        assert_eq!(a.save_state(a.file.as_ref().unwrap()), "Not saved");
        // Closing is refused once.
        let _ = a.update(Message::CloseRequested);
        assert!(a.log.last_text().unwrap().contains("close again"));
        let _ = a.update(Message::UseDisk);
        assert_eq!(text_of(&a), "* one theirs\n");
        assert!(!a.disk["a.org"].dirty());
        let _ = a.update(Message::Undo);
        assert_eq!(text_of(&a), "* one mine\n");
    }

    #[test]
    fn unsaved_text_survives_leaving_and_reopening_a_file() {
        let mut a = loaded("* one\n");
        let _ = a.update(Message::Select(Selected::Heading(0)));
        let _ = a.update(Message::SetKeyword("TODO".into()));
        let _ = a.update(Message::SelectFile("b.org".into()));
        let _ = a.update(Message::SelectFile("a.org".into()));
        // The disk still has the old text (the save is waiting).
        let _ = a.update(Message::Worker(Event::Document(
            "a.org".into(),
            doc("* one\n"),
            rev(1),
        )));
        assert_eq!(text_of(&a), "* TODO one\n");
    }

    #[test]
    fn file_links_open_files_in_the_vault() {
        let mut a = app();
        a.files = Arc::new(vec![
            FileInfo {
                path: "notes/a.org".into(),
                headings: 1,
                open_tasks: 0,
                conflict: false,
                modified_ns: 0,
            },
            FileInfo {
                path: "b.org".into(),
                headings: 1,
                open_tasks: 0,
                conflict: false,
                modified_ns: 0,
            },
        ]);
        let _ = a.update(Message::SelectFile("notes/a.org".into()));
        let _ = a.update(Message::Link("file:../b.org".into()));
        assert_eq!(a.file.as_ref().unwrap().path, "b.org");
        let _ = a.update(Message::Link("id:123".into()));
        assert!(a.log.last_text().unwrap().contains("not supported"));
        // S31 R5: a link to an attached file that is gone says so.
        a.root = Some(PathBuf::from("/nowhere"));
        let _ = a.update(Message::Link("file:plan.pdf".into()));
        assert!(a.log.last_text().unwrap().ends_with("plan.pdf isn't there"));
        assert_eq!(normalize("a/./b/../c.org"), "a/c.org");
    }

    #[test]
    fn dates_and_folders() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 23).unwrap();
        let ts = |s: &str| Timestamp::parse(s).unwrap();
        assert_eq!(
            short_date(&ts("<2026-11-23 Mon 09:00>"), today),
            "Nov 23 09:00"
        );
        assert_eq!(
            short_date(&ts("<2027-01-02 Sat +1w>"), today),
            "Jan 2, 2027 ↻"
        );
        let when = |s: &str| parse_when(s, today).map(|t| t.map(|t| t.format()));
        assert_eq!(when("").unwrap(), None);
        assert_eq!(when("+3d").unwrap().unwrap(), "<2026-11-26 Thu>");
        assert_eq!(when("+2w").unwrap().unwrap(), "<2026-12-07 Mon>");
        assert_eq!(when("2026-12-01").unwrap().unwrap(), "<2026-12-01 Tue>");
        assert_eq!(
            when("[2026-12-01 Tue +1w]").unwrap().unwrap(),
            "<2026-12-01 Tue +1w>"
        );
        assert!(when("soon").is_err() && when("today 25:00").is_err());
        let mut a = app();
        let _ = a.update(Message::ToggleFolder("x".into()));
        assert!(a.collapsed_folders.contains("x"));
        let _ = a.update(Message::ToggleFolder("x".into()));
        assert!(a.collapsed_folders.is_empty());
    }
}

//! The Settings panel: a list of sections on the left (Appearance, Editor,
//! Agenda, Notes folder, Search by meaning, Import), the chosen one on the right. A choice applies
//! at once and is written to `config.toml`; typed values (a server address)
//! apply with Enter or the Apply button, so the vault isn't reopened at every
//! key.

use std::sync::Arc;

use iced::widget::{
    Column, button, column, combo_box, container, pick_list, radio, row, rule, scrollable, text,
    text_input, toggler,
};
use iced::{Element, Fill};

use crate::agenda::prefs::{self, MAX_ZONES, WeekStart};
use crate::app::{Message, bold, dim};
use crate::fonts::{Choice, Installed};
use crate::meaning::Status;
use crate::search;
use crate::settings::{self, Settings};
use crate::style::{self, Colours, ModeChoice};
use crate::topbar::Labels;

/// A section of the panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    /// Colours, light/dark and fonts.
    #[default]
    Appearance,
    /// The note editor's keys.
    Editor,
    /// Week start, working hours, time zones.
    Agenda,
    /// Which folder of notes to open.
    Notes,
    /// The model for search by meaning.
    Search,
    /// How imported files get their summaries (S20).
    Import,
    /// What checks spelling, grammar and style (S33).
    Writing,
}

impl Section {
    /// Where the section's settings live in `config.toml`, to put them
    /// back to their defaults; `None` for Notes folder (no default).
    #[must_use]
    pub fn keys(self) -> Option<(&'static str, &'static [&'static str])> {
        match self {
            Section::Appearance => Some((
                "appearance",
                &[
                    "colours",
                    "mode",
                    "read_font",
                    "read_size",
                    "editor_font",
                    "editor_size",
                    "cjk_size",
                    "top_bar_labels",
                ],
            )),
            Section::Editor => Some(("editor", &["emacs_keys"])),
            Section::Agenda => Some(("agenda", &["week_start", "working_hours", "time_zones"])),
            Section::Search => Some((
                "semantic",
                &[
                    "model",
                    "server",
                    "server_model",
                    "api_key_env",
                    "custom_path",
                    "query_prefix",
                    "passage_prefix",
                ],
            )),
            Section::Import => Some((
                "import",
                &[
                    "summary",
                    "template",
                    "server",
                    "server_model",
                    "api_key_env",
                    "ocr",
                    "graphics",
                    "languages",
                ],
            )),
            Section::Writing => Some(("writing", &["program", "server", "token"])),
            Section::Notes => None,
        }
    }

    /// Every section, in the order the panel lists them.
    pub const ALL: [Section; 7] = [
        Section::Appearance,
        Section::Editor,
        Section::Agenda,
        Section::Notes,
        Section::Search,
        Section::Import,
        Section::Writing,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Section::Appearance => "Appearance",
            Section::Editor => "Editor",
            Section::Agenda => "Agenda",
            Section::Notes => "Notes folder",
            Section::Search => "Search by meaning",
            Section::Import => "Import",
            Section::Writing => "Writing",
        }
    }
}

/// How search by meaning works: `[semantic] model`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelChoice {
    /// A built-in model.
    Builtin(blossom_semantic::Model),
    /// A model folder of the user's own (spec S16 R10).
    Custom,
    /// An OpenAI-compatible server.
    Server,
}

impl ModelChoice {
    /// The choices this build offers: without built-in models, only a server.
    #[must_use]
    pub fn offered() -> Vec<ModelChoice> {
        if cfg!(feature = "builtin-model") {
            blossom_semantic::Model::ALL
                .into_iter()
                .map(ModelChoice::Builtin)
                .chain([ModelChoice::Custom, ModelChoice::Server])
                .collect()
        } else {
            vec![ModelChoice::Server]
        }
    }

    /// The choice `[semantic] model` names; an unknown name is `None`.
    #[must_use]
    pub fn from_config(model: Option<&str>) -> Option<ModelChoice> {
        let Some(name) = model.map(|m| m.trim().to_ascii_lowercase()) else {
            return Some(ModelChoice::Builtin(blossom_semantic::Model::English));
        };
        match name.as_str() {
            "custom" => Some(ModelChoice::Custom),
            "server" => Some(ModelChoice::Server),
            n => blossom_semantic::Model::from_name(n).map(ModelChoice::Builtin),
        }
    }

    /// Its name in the config.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            ModelChoice::Builtin(m) => m.name(),
            ModelChoice::Custom => "custom",
            ModelChoice::Server => "server",
        }
    }

    /// The built-in model it is, if one.
    #[must_use]
    pub fn builtin(self) -> Option<blossom_semantic::Model> {
        match self {
            ModelChoice::Builtin(m) => Some(m),
            _ => None,
        }
    }

    fn label(self) -> String {
        match self {
            ModelChoice::Builtin(m) => {
                let name = m.display_name();
                let mut chars = name.chars();
                let first = chars.next().map(|c| c.to_uppercase().to_string());
                format!(
                    "{}{}: built in, a one-time download of {} MB",
                    first.unwrap_or_default(),
                    chars.as_str(),
                    m.download_mb()
                )
            }
            ModelChoice::Custom => "A model folder of your own (BERT, safetensors)".to_string(),
            ModelChoice::Server => {
                "A server: Ollama, or any OpenAI-compatible one. For other models, run them in Ollama and choose this."
                    .to_string()
            }
        }
    }
}

/// What makes an import's summary: `[import] summary` (S20 R15).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SummaryChoice {
    /// A built-in model.
    Builtin(blossom_semantic::SummaryModel),
    /// An OpenAI-compatible server.
    Server,
    /// No summaries.
    Off,
}

impl SummaryChoice {
    /// The choices this build offers: without built-in models, a server
    /// or none.
    pub fn offered() -> Vec<SummaryChoice> {
        let builtin: &[blossom_semantic::SummaryModel] = if cfg!(feature = "builtin-model") {
            &blossom_semantic::SummaryModel::ALL
        } else {
            &[]
        };
        builtin
            .iter()
            .map(|m| SummaryChoice::Builtin(*m))
            .chain([SummaryChoice::Server, SummaryChoice::Off])
            .collect()
    }

    /// The choice `[import] summary` names, or the default (which depends
    /// on the models in `data_dir`); an unknown name is `None`.
    pub fn from_config(
        summary: Option<&str>,
        data_dir: Option<&std::path::Path>,
    ) -> Option<SummaryChoice> {
        let Some(name) = summary.map(|m| m.trim().to_ascii_lowercase()) else {
            return Some(SummaryChoice::Builtin(
                blossom_semantic::SummaryModel::unchosen(data_dir),
            ));
        };
        match name.as_str() {
            "server" => Some(SummaryChoice::Server),
            "off" => Some(SummaryChoice::Off),
            n => blossom_semantic::SummaryModel::from_name(n).map(SummaryChoice::Builtin),
        }
    }

    /// Its name in the config.
    pub fn name(self) -> &'static str {
        match self {
            SummaryChoice::Builtin(m) => m.name(),
            SummaryChoice::Server => "server",
            SummaryChoice::Off => "off",
        }
    }

    /// The built-in model it is, if one.
    pub fn builtin(self) -> Option<blossom_semantic::SummaryModel> {
        match self {
            SummaryChoice::Builtin(m) => Some(m),
            _ => None,
        }
    }

    fn label(self) -> String {
        match self {
            SummaryChoice::Builtin(m) => format!(
                "{}: {}. Built in, a one-time download of {} MB",
                m.display_name(),
                m.about(),
                m.download_mb()
            ),
            SummaryChoice::Server => {
                "A server: Ollama, or any OpenAI-compatible one. For bigger models, run them in Ollama and choose this."
                    .to_string()
            }
            SummaryChoice::Off => "Off: imports get their link and title only".to_string(),
        }
    }
}

/// What the Import section does.
#[derive(Clone, Debug)]
pub enum ImportSetting {
    /// What makes import summaries (S20 R15).
    Summary(SummaryChoice),
    /// The summary server's address field.
    Server(String),
    /// The summary server's model field.
    ServerModel(String),
    /// Write the two summary server fields.
    ApplyServer,
    /// Download the chosen summary model now.
    Download,
    /// Stop the summary model's download.
    Cancel,
    /// The summary model's download got this far (MB done, MB in all).
    #[cfg_attr(not(feature = "builtin-model"), allow(dead_code))] // no downloads
    Progress(u64, u64),
    /// The summary model's download ended: its name, or why not.
    #[cfg_attr(not(feature = "builtin-model"), allow(dead_code))] // no downloads
    Downloaded(Result<String, String>),
    /// Install the summary model from a folder (S26 R2).
    Install,
    /// The folder to install it from was chosen.
    InstallFrom(Option<std::path::PathBuf>),
    /// Installing it finished: its name, or why not.
    #[cfg_attr(not(feature = "builtin-model"), allow(dead_code))] // nothing to install
    Installed(Result<String, String>),
    /// Open a web page (a model's licence, or a file of it).
    OpenLink(String),
    /// How scans are read (S20 R13).
    Ocr(blossom_semantic::ocr::OcrChoice),
    /// Whether the built-in models use a graphics card (S36 R3).
    Graphics(blossom_semantic::Graphics),
}

/// What the Writing section does (S33 R6).
#[derive(Clone, Debug)]
pub enum WritingSetting {
    /// The program's field.
    Program(String),
    /// Choose the program with the system's picker.
    Pick,
    /// The program chosen.
    Picked(Option<std::path::PathBuf>),
    /// The server's address field.
    Server(String),
    /// The server's token field.
    Token(blossom_vault::config::Secret),
    /// Write the fields.
    Apply,
    /// What is ready: each line, and whether it is good.
    Ready(Vec<(bool, String)>),
}

/// The Writing section's fields as typed.
#[derive(Clone, Default)]
pub struct WritingFields {
    /// The program.
    pub program: String,
    /// The server's address.
    pub server: String,
    /// The server's token.
    pub token: String,
    /// What is ready; `None` while that is looked up.
    pub ready: Option<Vec<(bool, String)>>,
}

impl WritingFields {
    /// As saved in `[writing]`.
    #[must_use]
    pub fn new(c: &blossom_vault::config::WritingConfig) -> WritingFields {
        WritingFields {
            program: c.program.clone().unwrap_or_default(),
            server: c.server.clone().unwrap_or_default(),
            token: c.token.clone().unwrap_or_default().0,
            ready: None,
        }
    }

    fn typed(&self) -> [&str; 3] {
        [&self.program, &self.server, &self.token].map(|s| s.trim())
    }
}

impl std::fmt::Debug for WritingFields {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Without the token (S33 R9).
        f.debug_struct("WritingFields")
            .field("program", &self.program)
            .field("server", &self.server)
            .finish_non_exhaustive()
    }
}

/// What the Settings panel does.
#[derive(Clone, Debug)]
pub enum Setting {
    /// Open the panel.
    Open,
    /// Close it.
    Close,
    /// Show a section.
    Section(Section),
    /// The installed fonts were read.
    FontsListed(Arc<Installed>),
    /// Which colours.
    Colours(Colours),
    /// Light, dark or follow the system.
    Mode(ModeChoice),
    /// The note text's font.
    ReadFont(Choice),
    /// The note text's size.
    ReadSize(u32),
    /// The editor's font.
    EditorFont(Choice),
    /// The editor's size.
    EditorSize(u32),
    /// How large Chinese characters are, in percent (S30 R3).
    CjkSize(u32),
    /// Where the top bar's labels go.
    Labels(Labels),
    /// Emacs keys in the editor on or off.
    EmacsKeys(bool),
    /// The first day of the week.
    WeekStart(WeekStart),
    /// Working hours start.
    WorkStart(Hour),
    /// Working hours end.
    WorkEnd(Hour),
    /// Add a time zone, by name.
    AddZone(String),
    /// Remove the Nth time zone.
    RemoveZone(usize),
    /// How search by meaning works.
    Model(ModelChoice),
    /// The server address field.
    Server(String),
    /// The server's model field.
    ServerModel(String),
    /// Write the two server fields.
    ApplyServer,
    /// Download the chosen built-in model now.
    Download,
    /// The custom model's folder field.
    CustomPath(String),
    /// The custom model's query prefix field.
    QueryPrefix(String),
    /// The custom model's passage prefix field.
    PassagePrefix(String),
    /// Write the custom model's fields.
    ApplyCustom,
    /// Choose the custom model's folder with the system's picker.
    PickCustom,
    /// The folder chosen for the custom model.
    CustomPicked(Option<std::path::PathBuf>),
    /// Install the chosen built-in model from a folder (S16 R8).
    Install,
    /// The folder to install from was chosen.
    InstallFrom(Option<std::path::PathBuf>),
    /// Installing finished: the model's name, or why not.
    #[cfg_attr(not(feature = "builtin-model"), allow(dead_code))] // nothing to install
    Installed(Result<String, String>),
    /// Open the model's folder in the file manager.
    ShowModelFolder,
    /// Read every note again for search by meaning (S34 R1).
    Refresh,
    /// Put the shown section back to its defaults (S10 R9).
    Reset(Section),
    /// The Import section (S20).
    Import(ImportSetting),
    /// The Writing section (S33).
    Writing(WritingSetting),
    /// Forget the earlier searches (S24 R7).
    ClearSearches,
    /// Add or take away the `AppImage`'s applications-menu entry (S24 R3).
    DesktopEntry(bool),
}

/// "Reset to defaults" for the shown section; nothing for Notes folder
/// (S10 R9, UX review F16).
fn reset<'a>(section: Section) -> Element<'a, Message> {
    if section.keys().is_none() {
        return iced::widget::space::horizontal().width(0).into();
    }
    crate::app::with_hint(
        button(text("Reset to defaults").size(13))
            .on_press(send(Setting::Reset(section)))
            .padding([3, 10])
            .style(crate::style::outline),
        "Put this section's settings back as they were at first (the settings file keeps them as comments)",
    )
}

/// An hour of the day for the working hours, shown as `08:00`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hour(pub u32);

impl std::fmt::Display for Hour {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:02}:00", self.0)
    }
}

/// The open panel.
#[derive(Clone, Debug, Default)]
pub struct Panel {
    /// The section shown.
    pub section: Section,
    /// The server address being typed.
    pub server: String,
    /// The server's model being typed.
    pub server_model: String,
    /// The custom model's folder being typed.
    pub custom_path: String,
    /// The custom model's query prefix being typed.
    pub query_prefix: String,
    /// The custom model's passage prefix being typed.
    pub passage_prefix: String,
    /// A model is being installed from a folder.
    pub installing: bool,
    /// A summary model is being installed from a folder (S26 R2).
    pub installing_summary: bool,
    /// The summary server address being typed.
    pub summary_server: String,
    /// The summary server's model being typed.
    pub summary_server_model: String,
    /// The Writing section's fields (S33 R6).
    pub writing: WritingFields,
    /// The time zone picker: every zone, filtered as you type.
    pub zones: combo_box::State<String>,
    /// Tesseract's languages when it is installed (S20 R13), looked up
    /// when the panel opens.
    pub tesseract: Option<Vec<String>>,
}

/// What the Search section shows besides the panel's own fields.
pub struct SearchState<'a> {
    /// The config's `[semantic] model`: a choice, or `None` for a name the
    /// app doesn't know (shown as no choice).
    pub model: Option<ModelChoice>,
    /// `server` and `server_model` as written in the config.
    pub saved_server: (&'a str, &'a str),
    /// `custom_path`, `query_prefix` and `passage_prefix` as written.
    pub saved_custom: (&'a str, &'a str, &'a str),
    /// Where the chosen built-in model's files go.
    pub model_dir: Option<std::path::PathBuf>,
    /// Whether the chosen built-in model is downloaded.
    pub downloaded: bool,
    /// How search by meaning is getting on, once started.
    pub status: Option<&'a Status>,
    /// A notes folder is open (the download runs in its worker).
    pub vault_open: bool,
    /// How many earlier searches are remembered (S24 R7).
    pub searches: usize,
}

/// What the Import section shows besides the panel's own fields.
pub struct ImportState<'a> {
    /// The config's `[import] summary`, or `None` for a name the app
    /// doesn't know.
    pub summary: Option<SummaryChoice>,
    /// `server` and `server_model` as written in `[import]`.
    pub saved_server: (&'a str, &'a str),
    /// Whether the chosen built-in model is downloaded.
    pub downloaded: bool,
    /// A download under way: MB done and in all.
    pub downloading: Option<(u64, u64)>,
    /// Whether the built-in models use a graphics card.
    pub graphics: blossom_semantic::Graphics,
    /// The config's `[import] ocr`, or `None` for a name the app doesn't
    /// know.
    pub ocr: Option<blossom_semantic::ocr::OcrChoice>,
    /// `[import] languages`, when set.
    pub languages: Option<&'a [String]>,
}

/// Everything the panel shows.
pub struct View<'a> {
    /// The body's height: most of the window, so a section rarely
    /// scrolls (S10 R8, UX review F15).
    pub body_height: f32,
    /// The open panel.
    pub panel: &'a Panel,
    /// The appearance choices.
    pub settings: &'a Settings,
    /// The installed fonts, `None` while being read.
    pub installed: Option<&'a Installed>,
    /// Running as an `AppImage`: whether it is in the applications menu
    /// (S24 R3). `None` otherwise.
    pub desktop_entry: Option<bool>,
    /// The notes folder: the one open, else the config's.
    pub folder: Option<String>,
    /// The config file, to point at.
    pub config_path: Option<String>,
    /// The Search section.
    pub search: SearchState<'a>,
    /// The Import section.
    pub import: ImportState<'a>,
    /// `[writing]` as saved.
    pub writing: WritingFields,
}

fn send(s: Setting) -> Message {
    Message::Setting(s)
}

fn send_import(s: ImportSetting) -> Message {
    Message::Setting(Setting::Import(s))
}

/// The Settings panel.
pub fn view(v: View<'_>) -> Element<'_, Message> {
    let nav = Column::from_iter(Section::ALL.map(|s| {
        button(text(s.label()).size(14))
            .on_press(send(Setting::Section(s)))
            .width(Fill)
            .padding([5, 10])
            .style(style::row(s == v.panel.section))
            .into()
    }))
    .spacing(2)
    .width(170);
    let body = match v.panel.section {
        Section::Appearance => appearance(v.settings, v.installed, v.desktop_entry),
        Section::Editor => editor(v.settings),
        Section::Agenda => agenda(v.settings, &v.panel.zones),
        Section::Notes => notes(v.folder, v.config_path),
        Section::Search => search_section(v.panel, &v.search),
        Section::Import => import_section(v.panel, &v.import),
        Section::Writing => writing_section(&v.panel.writing, &v.writing),
    };
    container(
        column![
            text("Settings").size(18).font(bold()),
            row![
                nav,
                rule::vertical(1),
                scrollable(container(body).padding([0, 12])).height(Fill),
            ]
            .spacing(12)
            .height(v.body_height),
            // Reset at the left, away from Close (S24 R8).
            row![
                reset(v.panel.section),
                iced::widget::space::horizontal().width(Fill),
                text("Esc closes").size(12).style(dim),
                button(text("Close").size(13))
                    .on_press(send(Setting::Close))
                    .padding([3, 10]),
            ]
            .spacing(12)
            .align_y(iced::Center),
        ]
        .spacing(12),
    )
    .padding(18)
    .width(680)
    .style(style::modal)
    .into()
}

fn heading(label: &str) -> Element<'_, Message> {
    text(label).size(13).style(dim).into()
}

/// Colours, light/dark and fonts.
/// The colour choices, each with a swatch of its light and dark look
/// (S10 R10, UX review F17).
fn colour_choices<'a>(s: &Settings) -> [Element<'a, Message>; 3] {
    // Each with a swatch of its light and dark look: background, text and
    // accent (S10 R10, UX review F17).
    Colours::ALL.map(|c| {
        let swatch = |mode: iced::theme::Mode| {
            let p = crate::style::theme(c, mode).palette();
            container(
                row![
                    container(iced::widget::space::horizontal().width(8).height(12)).style(
                        move |_: &iced::Theme| container::Style {
                            background: Some(p.text.into()),
                            ..container::Style::default()
                        }
                    ),
                    container(iced::widget::space::horizontal().width(8).height(12)).style(
                        move |_: &iced::Theme| container::Style {
                            background: Some(p.primary.into()),
                            ..container::Style::default()
                        }
                    ),
                ]
                .spacing(3),
            )
            .padding([3, 5])
            .style(move |_: &iced::Theme| container::Style {
                background: Some(p.background.into()),
                border: iced::Border {
                    radius: 3.0.into(),
                    width: 1.0,
                    color: p.text.scale_alpha(0.25),
                },
                ..container::Style::default()
            })
        };
        row![
            radio(c.label(), c, Some(s.colours), |c| send(Setting::Colours(c)))
                .size(16)
                .text_size(14)
                .width(170),
            swatch(iced::theme::Mode::Light),
            swatch(iced::theme::Mode::Dark),
        ]
        .spacing(6)
        .align_y(iced::Center)
        .into()
    })
}

fn appearance<'a>(
    s: &'a Settings,
    installed: Option<&Installed>,
    desktop_entry: Option<bool>,
) -> Element<'a, Message> {
    let read = Choice(s.read_font.clone());
    let edit = Choice(s.editor_font.clone());
    let (read_list, edit_list) = installed.map_or_else(
        || (vec![read.clone()], vec![edit.clone()]),
        |i| (i.for_reading(), i.for_editing()),
    );
    let sizes: Vec<u32> = settings::SIZES.collect();
    let font_row = |label,
                    list,
                    current,
                    on_font: fn(Choice) -> Setting,
                    size,
                    on_size: fn(u32) -> Setting| {
        row![
            text(label).size(13).width(60),
            pick_list(list, Some(current), move |c| send(on_font(c)))
                .text_size(13)
                .padding([3, 8])
                .width(Fill),
            pick_list(sizes.clone(), Some(size), move |n| send(on_size(n)))
                .text_size(13)
                .padding([3, 8])
                .width(64),
        ]
        .spacing(8)
        .align_y(iced::Center)
    };
    let colours = colour_choices(s);
    let modes = ModeChoice::ALL.map(|m| {
        radio(m.label(), m, Some(s.mode), |m| send(Setting::Mode(m)))
            .size(16)
            .text_size(14)
            .into()
    });
    let labels = Labels::ALL.map(|l| {
        radio(l.label(), l, Some(s.top_bar_labels), |l| {
            send(Setting::Labels(l))
        })
        .size(16)
        .text_size(14)
        .into()
    });
    let parts = column![
        heading("Colours"),
        Column::from_iter(colours).spacing(8),
        heading("Mode"),
        Column::from_iter(modes).spacing(8),
        heading(if installed.is_some() {
            "Fonts"
        } else {
            "Fonts (reading the installed fonts…)"
        }),
        font_row(
            "Notes",
            read_list,
            read,
            Setting::ReadFont,
            s.read_size,
            Setting::ReadSize
        ),
        font_row(
            "Editor",
            edit_list,
            edit,
            Setting::EditorFont,
            s.editor_size,
            Setting::EditorSize
        ),
        cjk_size(s.cjk_size),
        heading("Top bar"),
        Column::from_iter(labels).spacing(8),
    ]
    .spacing(10);
    let Some(on) = desktop_entry else {
        return parts.into();
    };
    parts
        .push(heading("Applications menu"))
        .push(
            toggler(on)
                .label("Show Blossom in the applications menu, with its icon in the dock and task switcher")
                .on_toggle(|on| send(Setting::DesktopEntry(on)))
                .text_size(14)
                .size(18),
        )
        .into()
}

/// How large Chinese characters are (S30 R3).
fn cjk_size<'a>(percent: u32) -> Element<'a, Message> {
    use crate::cjk::Percent;
    column![
        row![
            text("Chinese, Japanese and Korean characters")
                .size(13)
                .width(Fill),
            pick_list(Percent::ALL, Some(Percent(percent)), |p| {
                send(Setting::CjkSize(p.0))
            })
            .text_size(13)
            .padding([3, 8])
            .width(80),
        ]
        .spacing(8)
        .align_y(iced::Center),
        text("Larger than the letters beside them, in notes and in the editor.")
            .size(12)
            .style(dim),
    ]
    .spacing(4)
    .into()
}

/// The Emacs keys switch, and what the keys do.
fn editor(s: &Settings) -> Element<'_, Message> {
    let keys = [
        ("C-f  C-b", "forward, back a character"),
        ("C-n  C-p", "next, previous line"),
        ("C-a  C-e", "start, end of the line"),
        ("M-f  M-b", "forward, back a word"),
        ("M-<  M->", "start, end of the text"),
        ("C-d", "delete the next character"),
        ("M-d  M-DEL", "kill the next, previous word"),
        (
            "C-k",
            "kill to the end of the line (again: add the line break)",
        ),
        ("C-y", "yank: insert what was killed last"),
    ];
    let rows = keys.map(|(k, what)| {
        row![
            text(k).size(13).font(iced::Font::MONOSPACE).width(110),
            text(what).size(13),
        ]
        .into()
    });
    let mut parts: Vec<Element<'_, Message>> = vec![
        toggler(s.emacs_keys)
            .label("Emacs keys")
            .on_toggle(|on| send(Setting::EmacsKeys(on)))
            .text_size(14)
            .size(18)
            .into(),
        text(
            "C is Ctrl (Control on macOS) and M is Alt (Option on macOS). Kills in a row \
             add up, and C-y inserts them.",
        )
        .size(12)
        .style(dim)
        .into(),
    ];
    if s.emacs_keys {
        parts.push(Column::from_iter(rows).spacing(4).into());
        parts.push(
            text(format!(
                "Redo is {} while these are on, since C-y yanks.",
                crate::keys::AppKey::Redo.hint()
            ))
            .size(12)
            .style(dim)
            .into(),
        );
    }
    Column::with_children(parts).spacing(10).into()
}

/// Week start, working hours and extra time zones.
fn agenda<'a>(s: &'a Settings, zones: &'a combo_box::State<String>) -> Element<'a, Message> {
    let a = &s.agenda;
    let starts: Vec<Hour> = (0..24).map(Hour).collect();
    let ends: Vec<Hour> = (1..=24).map(Hour).collect();
    let mut parts: Vec<Element<'a, Message>> = vec![
        heading("Week starts on"),
        pick_list(WeekStart::ALL, Some(a.week_start), |w| {
            send(Setting::WeekStart(w))
        })
        .text_size(13)
        .into(),
        heading("Working hours"),
        row![
            pick_list(starts, Some(Hour(a.work.0)), |h| send(Setting::WorkStart(
                h
            )))
            .text_size(13),
            text("to").size(13),
            pick_list(ends, Some(Hour(a.work.1)), |h| send(Setting::WorkEnd(h))).text_size(13),
        ]
        .spacing(8)
        .align_y(iced::Center)
        .into(),
        text("The week view opens on them and shades the other hours.")
            .size(12)
            .style(dim)
            .into(),
        heading("Other time zones"),
    ];
    for (i, z) in a.zones.iter().enumerate() {
        parts.push(
            row![
                text(format!("{} ({})", prefs::city(*z), z.name()))
                    .size(13)
                    .width(Fill),
                button(text("Remove").size(12))
                    .on_press(send(Setting::RemoveZone(i)))
                    .padding([2, 8])
                    .style(crate::style::outline),
            ]
            .align_y(iced::Center)
            .into(),
        );
    }
    if a.zones.len() < MAX_ZONES {
        parts.push(
            combo_box(zones, "Add a time zone, e.g. Tokyo", None, |z| {
                send(Setting::AddZone(z))
            })
            .size(13)
            .into(),
        );
    }
    parts.push(
        text("Each shows as an hour column beside yours in the week view, and an item's card gives its time there too. Up to two.")
            .size(12)
            .style(dim)
            .into(),
    );
    Column::with_children(parts).spacing(8).into()
}

/// The notes folder, and where the settings live.
fn notes<'a>(folder: Option<String>, config_path: Option<String>) -> Element<'a, Message> {
    let mut parts: Vec<Element<'a, Message>> = vec![
        text(folder.unwrap_or_else(|| "None chosen yet".to_string()))
            .size(14)
            .into(),
        button(text("Choose another folder…").size(13))
            .on_press(Message::PickFolder)
            .padding([4, 12])
            .style(crate::style::outline)
            .into(),
        text("Blossom opens the folder you choose here every time it starts.")
            .size(12)
            .style(dim)
            .into(),
    ];
    if let Some(path) = config_path {
        parts.push(heading("Settings file"));
        parts.push(text(path).size(13).into());
        parts.push(
            text(
                "Every setting, these and more, with a line on what each does. \
                 Changes made there apply at once.",
            )
            .size(12)
            .style(dim)
            .into(),
        );
    }
    Column::with_children(parts).spacing(10).into()
}

/// The model for search by meaning, and its download or server.
fn search_section<'a>(p: &'a Panel, s: &SearchState<'a>) -> Element<'a, Message> {
    let choices = ModelChoice::offered().into_iter().map(|m| {
        radio(m.label(), m, s.model, |m| send(Setting::Model(m)))
            .size(16)
            .text_size(14)
            .into()
    });
    let mut parts: Vec<Element<'a, Message>> = vec![
        text(
            "Search by meaning finds notes about the same thing even when they use \
             other words. Turn it on with \"By meaning\" on the search screen.",
        )
        .size(13)
        .into(),
        heading("Model"),
        Column::from_iter(choices).spacing(8).into(),
    ];
    if s.model.is_none() {
        parts.push(
            text("The settings file names a model this build doesn't offer; choose one above.")
                .size(12)
                .style(dim)
                .into(),
        );
    }
    match s.model {
        Some(ModelChoice::Server) => parts.push(server_fields(p, s.saved_server)),
        Some(ModelChoice::Custom) => parts.push(custom_fields(p, s.saved_custom)),
        Some(m) => {
            parts.push(model_state(m, s));
            if !s.downloaded {
                parts.push(by_hand(m, p, s));
            }
        }
        None => {}
    }
    if s.vault_open && (s.downloaded || needs_no_download(s.model)) {
        parts.push(heading("Your notes"));
        parts.push(refresh(s));
    }
    parts.push(heading("Search history"));
    parts.push(
        row![
            text(match s.searches {
                0 => "No earlier searches are remembered.".to_string(),
                1 => "1 earlier search is remembered, for suggestions.".to_string(),
                n => format!("{n} earlier searches are remembered, for suggestions."),
            })
            .size(13)
            .width(Fill),
            button(text("Clear").size(13))
                .on_press_maybe((s.searches > 0).then(|| send(Setting::ClearSearches)))
                .padding([3, 10])
                .style(crate::style::outline),
        ]
        .spacing(12)
        .align_y(iced::Center)
        .into(),
    );
    Column::with_children(parts).spacing(10).into()
}

/// Whether the chosen model needs no download from Blossom.
fn needs_no_download(m: Option<ModelChoice>) -> bool {
    matches!(m, Some(ModelChoice::Server | ModelChoice::Custom))
}

/// Reading every note again (S34 R1), and how far that is.
fn refresh<'a>(s: &SearchState<'a>) -> Element<'a, Message> {
    let busy = matches!(
        s.status,
        Some(Status::Downloading { .. } | Status::Loading | Status::Embedding { .. })
    );
    let mut parts: Vec<Element<'a, Message>> = Vec::new();
    // A built-in model's progress already shows under the models.
    if needs_no_download(s.model)
        && let Some(e) = s.status.and_then(search::status_view)
    {
        parts.push(e);
    }
    parts.push(
        button(text("Read all notes again").size(13))
            .on_press_maybe((!busy).then(|| send(Setting::Refresh)))
            .padding([4, 12])
            .style(crate::style::outline)
            .into(),
    );
    parts.push(
        text(
            "New and changed notes are read by themselves. This starts over, in case \
             something is missing from the results; with many notes it takes a while.",
        )
        .size(12)
        .style(dim)
        .into(),
    );
    Column::with_children(parts).spacing(8).into()
}

/// How imported files get their summaries (S20 R15).
fn import_section<'a>(p: &'a Panel, s: &ImportState<'a>) -> Element<'a, Message> {
    let choices = SummaryChoice::offered().into_iter().map(|c| {
        let pick: Element<'a, Message> = radio(c.label(), c, s.summary, |c| {
            send_import(ImportSetting::Summary(c))
        })
        .size(16)
        .text_size(14)
        .into();
        let Some(m) = c.builtin() else {
            return pick;
        };
        let (licence, url) = m.licence();
        column![
            pick,
            row![
                text("Licence:").size(12).style(dim),
                crate::app::with_hint(
                    button(text(licence).size(12).style(|t: &iced::Theme| text::Style {
                        color: Some(style::link(t))
                    }))
                    .on_press(send_import(ImportSetting::OpenLink(url.into())))
                    .padding(0)
                    .style(button::text),
                    "Downloading the model means accepting its licence",
                ),
            ]
            .spacing(4)
            .padding(iced::Padding::ZERO.left(26))
            .align_y(iced::Center),
        ]
        .spacing(2)
        .into()
    });
    let mut parts: Vec<Element<'a, Message>> = vec![
        text(
            "An imported document or email gets a summary with key points, action items and \
             tags, written on this computer by a small language model. Scanned pages and \
             pictures are read first, so their words can be searched. The original file is \
             kept beside the note.",
        )
        .size(13)
        .into(),
        heading("Summaries and answers"),
        Column::from_iter(choices).spacing(8).into(),
    ];
    if s.summary.is_none() {
        parts.push(
            text("The settings file names a summary model this build doesn't offer; choose one above.")
                .size(12)
                .style(dim)
                .into(),
        );
    }
    match s.summary {
        Some(SummaryChoice::Server) => parts.push(summary_server_fields(p, s.saved_server)),
        Some(SummaryChoice::Builtin(m)) => {
            parts.push(summary_model_state(m, p.installing_summary, s));
            parts.push(heading("Graphics card"));
            parts.push(graphics_choices(s.graphics));
        }
        Some(SummaryChoice::Off) | None => {}
    }
    parts.push(heading("Reading scans"));
    parts.push(ocr_choices(p, s));
    Column::with_children(parts).spacing(10).into()
}

/// Where `OfflineGloss` is, and what is ready (S33 R6, R7).
fn writing_section<'a>(p: &'a WritingFields, saved: &WritingFields) -> Element<'a, Message> {
    let send = |m| Message::Setting(Setting::Writing(m));
    let field = |label, placeholder, value: &'a str, hidden, on: fn(String) -> WritingSetting| {
        row![
            text(label).size(13).width(70),
            text_input(placeholder, value)
                .on_input(move |s| send(on(s)))
                .on_submit(send(WritingSetting::Apply))
                .secure(hidden)
                .size(13)
                .padding([4, 8]),
        ]
        .spacing(8)
        .align_y(iced::Center)
    };
    let changed = p.typed() != saved.typed();
    let mut parts = column![
        text(
            "Check, in the editor, finds spelling and style mistakes. OfflineGloss does the \
             checking: a separate program that works offline. Install it, its dictionaries and \
             a language model yourself; Blossom uses what is there."
        )
        .size(13),
        heading("Program on this computer"),
        field(
            "Program",
            "offlinegloss, when it is installed",
            &p.program,
            false,
            WritingSetting::Program
        )
        .push(
            button(text("Choose…").size(13))
                .on_press(send(WritingSetting::Pick))
                .padding([4, 10])
                .style(style::outline)
        ),
        heading("Or its server, used instead when an address is given"),
        field(
            "Address",
            "http://192.168.1.5:7737",
            &p.server,
            false,
            WritingSetting::Server
        ),
        field("Token", "", &p.token, true, |s| {
            WritingSetting::Token(blossom_vault::config::Secret(s))
        }),
        row![
            text("The text checked goes only to this program or server.")
                .size(12)
                .style(dim)
                .width(Fill),
            button(text("Apply").size(13))
                .on_press_maybe(changed.then(|| send(WritingSetting::Apply)))
                .padding([4, 12])
                .style(button::primary),
        ]
        .spacing(8)
        .align_y(iced::Center),
        heading("What is ready"),
    ]
    .spacing(10);
    match &p.ready {
        None => parts = parts.push(text("Looking…").size(13).style(dim)),
        Some(lines) => {
            for (good, line) in lines {
                let mark = if *good { "✓" } else { "–" };
                parts = parts.push(
                    row![
                        text(mark).size(13).width(14),
                        text(line).size(13).width(Fill)
                    ]
                    .spacing(4),
                );
            }
        }
    }
    parts.into()
}

/// The OCR engines, and which one Automatic uses (S20 R13).
fn ocr_choices<'a>(p: &'a Panel, s: &ImportState<'a>) -> Element<'a, Message> {
    use blossom_semantic::ocr::{OCR_LICENCE, OcrChoice, TESSERACT_HINT, ocr_download_mb};
    let label = |c: OcrChoice| match c {
        OcrChoice::Auto => "Automatic".to_string(),
        OcrChoice::Builtin => format!(
            "Built-in, English ({} MB, downloaded on first use)",
            ocr_download_mb()
        ),
        OcrChoice::Tesseract => "Tesseract, for other languages".to_string(),
        OcrChoice::Off => "Off".to_string(),
    };
    let offered = OcrChoice::ALL
        .into_iter()
        .filter(|c| cfg!(feature = "builtin-model") || *c != OcrChoice::Builtin);
    let choices = offered.map(|c| {
        radio(label(c), c, s.ocr, |c| send_import(ImportSetting::Ocr(c)))
            .size(16)
            .text_size(14)
            .into()
    });
    let note = |t: String| -> Element<'a, Message> { text(t).size(12).style(dim).into() };
    let tesseract = match (&p.tesseract, s.languages) {
        (Some(_), Some(chosen)) if !chosen.is_empty() => {
            format!(
                "Tesseract reads {} (set by `languages` in the settings file).",
                chosen.join(", ")
            )
        }
        (Some(langs), _) if langs.is_empty() => {
            "Tesseract is installed, with no languages.".to_string()
        }
        (Some(langs), _) => format!("Tesseract is installed and reads {}.", langs.join(", ")),
        (None, _) => {
            format!("Tesseract isn't installed. To read other languages, {TESSERACT_HINT}.")
        }
    };
    let about = match s.ocr {
        Some(OcrChoice::Auto) if p.tesseract.is_some() => {
            format!("Scanned pages and pictures are read with Tesseract. {tesseract}")
        }
        Some(OcrChoice::Auto) if cfg!(feature = "builtin-model") => format!(
            "Scanned pages and pictures are read by the built-in engine, in English. {tesseract}"
        ),
        Some(OcrChoice::Off) => "Scans are imported with their link and title only.".to_string(),
        Some(OcrChoice::Builtin) => "Scanned pages and pictures are read in English.".to_string(),
        Some(OcrChoice::Auto | OcrChoice::Tesseract) => tesseract,
        None => "The settings file names an OCR engine this build doesn't know; choose one above."
            .to_string(),
    };
    let mut parts: Vec<Element<'a, Message>> =
        vec![Column::from_iter(choices).spacing(8).into(), note(about)];
    if cfg!(feature = "builtin-model")
        && matches!(s.ocr, Some(OcrChoice::Builtin))
            | (s.ocr == Some(OcrChoice::Auto) && p.tesseract.is_none())
    {
        let (licence, url) = OCR_LICENCE;
        parts.push(
            row![
                text("Built-in engine's licence:").size(12).style(dim),
                button(text(licence).size(12).style(|t: &iced::Theme| text::Style {
                    color: Some(style::link(t))
                }))
                .on_press(send_import(ImportSetting::OpenLink(url.into())))
                .padding(0)
                .style(button::text),
            ]
            .spacing(4)
            .align_y(iced::Center)
            .into(),
        );
    }
    Column::with_children(parts).spacing(6).into()
}

/// Whether the summary model is there, with its download and progress.
fn summary_model_state<'a>(
    m: blossom_semantic::SummaryModel,
    installing: bool,
    s: &ImportState<'a>,
) -> Element<'a, Message> {
    let note = |t: String| -> Element<'a, Message> { text(t).size(13).style(dim).into() };
    if let Some((done, total)) = s.downloading {
        return column![
            row![
                note(format!(
                    "Downloading {}: {done} of {total} MB",
                    m.display_name()
                )),
                button(text("Cancel").size(12))
                    .on_press(send_import(ImportSetting::Cancel))
                    .padding([2, 8])
                    .style(crate::style::outline),
            ]
            .spacing(10)
            .align_y(iced::Center),
            search::bar(done, total),
        ]
        .spacing(6)
        .into();
    }
    if s.downloaded {
        return note(format!(
            "{} is downloaded; it runs on this computer only.",
            m.display_name()
        ));
    }
    column![
        note(
            "Not downloaded yet. It downloads by itself the first time an import needs a \
             summary, or now:"
                .to_string()
        ),
        row![
            button(text(format!("Download now ({} MB)", m.download_mb())).size(13))
                .on_press_maybe((!installing).then(|| send_import(ImportSetting::Download)))
                .padding([4, 12])
                .style(button::primary),
            button(
                text(if installing {
                    "Installing…"
                } else {
                    "Install from folder…"
                })
                .size(13)
            )
            .on_press_maybe((!installing).then(|| send_import(ImportSetting::Install)))
            .padding([4, 12])
            .style(crate::style::outline),
        ]
        .spacing(8),
        text(
            "Without internet here, or from a backup: choose the folder this file is in with \
             “Install from folder…”. Blossom checks it. Click it to download it:",
        )
        .size(12)
        .style(dim),
        summary_file_link(m.file()),
    ]
    .spacing(8)
    .into()
}

/// A summary model's file as a link that downloads it, and the repository
/// it comes from (S26 R2a).
fn summary_file_link<'a>(f: blossom_semantic::SummaryFile) -> Element<'a, Message> {
    row![
        button(
            text(f.file.name)
                .size(12)
                .style(|t: &iced::Theme| text::Style {
                    color: Some(style::link(t))
                })
        )
        .on_press(send_import(ImportSetting::OpenLink(format!(
            "{}?download=true",
            f.url()
        ))))
        .padding(0)
        .style(button::text),
        text(format!(
            "from huggingface.co/{} (revision {})",
            f.repo,
            &f.revision[..7]
        ))
        .size(12)
        .style(dim),
    ]
    .spacing(4)
    .align_y(iced::Center)
    .into()
}

/// Whether the built-in models run on a graphics card (S36 R3).
fn graphics_choices<'a>(now: blossom_semantic::Graphics) -> Element<'a, Message> {
    use blossom_semantic::Graphics;
    let label = |g: Graphics| match g {
        Graphics::Auto => "Automatic",
        Graphics::Always => "Always",
        Graphics::Never => "Never",
    };
    let choices = Graphics::ALL.map(|g| {
        radio(label(g), g, Some(now), |g| {
            send_import(ImportSetting::Graphics(g))
        })
        .size(16)
        .text_size(14)
        .into()
    });
    let about = match now {
        Graphics::Auto if !blossom_semantic::fast_card() => {
            "No separate graphics card found: the processor does the work. Graphics built into a \
             processor are usually slower than the processor itself."
        }
        Graphics::Auto if cfg!(target_os = "macos") => "This Mac's graphics (Metal) does the work.",
        Graphics::Auto => "This computer's graphics card does the work, through Vulkan.",
        Graphics::Always => {
            "Any graphics Vulkan or Metal finds. If answers get slower or wrong, go back to \
             Automatic."
        }
        Graphics::Never => "The processor does the work.",
    };
    column![row(choices).spacing(16), text(about).size(12).style(dim)]
        .spacing(6)
        .into()
}

/// The summary server's address and model, applied together.
fn summary_server_fields<'a>(p: &'a Panel, saved: (&str, &str)) -> Element<'a, Message> {
    let field = |label, placeholder, value: &'a str, on: fn(String) -> ImportSetting| {
        row![
            text(label).size(13).width(70),
            text_input(placeholder, value)
                .on_input(move |s| send_import(on(s)))
                .on_submit(send_import(ImportSetting::ApplyServer))
                .size(13)
                .padding([4, 8]),
        ]
        .spacing(8)
        .align_y(iced::Center)
    };
    let changed = (p.summary_server.trim(), p.summary_server_model.trim())
        != (saved.0.trim(), saved.1.trim());
    let mut apply = button(text("Apply").size(13))
        .padding([4, 12])
        .style(button::primary);
    if changed {
        apply = apply.on_press(send_import(ImportSetting::ApplyServer));
    }
    column![
        field(
            "Address",
            blossom_semantic::DEFAULT_URL,
            &p.summary_server,
            ImportSetting::Server
        ),
        field(
            "Model",
            blossom_semantic::DEFAULT_CHAT_MODEL,
            &p.summary_server_model,
            ImportSetting::ServerModel
        ),
        row![
            text("Empty fields use the defaults shown (Ollama on this computer).")
                .size(12)
                .style(dim)
                .width(Fill),
            apply,
        ]
        .spacing(8)
        .align_y(iced::Center),
        text(
            "A server that needs an API key: set api_key_env under [import] in the settings file."
        )
        .size(12)
        .style(dim),
    ]
    .spacing(8)
    .into()
}

/// Whether the built-in model is there, with its download and progress.
fn model_state<'a>(m: ModelChoice, s: &SearchState<'a>) -> Element<'a, Message> {
    let note = |t: String| -> Element<'a, Message> { text(t).size(13).style(dim).into() };
    // Downloading, loading, reading the notes or failed: the search
    // screen's own status says it best.
    if let Some(status) = s.status
        && !matches!(status, Status::Ready | Status::NeedsDownload { .. })
        && let Some(e) = search::status_view(status)
    {
        return e;
    }
    let Some(model) = m.builtin() else {
        return column![].into();
    };
    if s.downloaded {
        return note(format!(
            "The {} model is downloaded; everything runs on this computer.",
            model.display_name()
        ));
    }
    let mut download = button(text(format!("Download now ({} MB)", model.download_mb())).size(13))
        .padding([4, 12])
        .style(button::primary);
    if s.vault_open {
        download = download.on_press(send(Setting::Download));
    }
    column![
        note(if s.vault_open {
            "Not downloaded yet. It downloads by itself the first time you search by meaning, or now:"
                .to_string()
        } else {
            "Not downloaded yet. Open a notes folder first to download it.".to_string()
        }),
        download,
    ]
    .spacing(8)
    .into()
}

/// Installing the chosen built-in model by hand (S16 R8): where its
/// files go, where to get them, and a button to copy them in from a
/// folder after checking them.
fn by_hand<'a>(m: ModelChoice, p: &Panel, s: &SearchState<'a>) -> Element<'a, Message> {
    let Some(model) = m.builtin() else {
        return column![].into();
    };
    let folder = s
        .model_dir
        .as_ref()
        .map_or_else(String::new, |d| d.display().to_string());
    let files: Vec<&str> = model.files().iter().map(|f| f.name).collect();
    let mut install = button(
        text(if p.installing {
            "Installing…"
        } else {
            "Install from folder…"
        })
        .size(13),
    )
    .padding([4, 12])
    .style(crate::style::outline);
    if !p.installing {
        install = install.on_press(send(Setting::Install));
    }
    column![
        heading("Or install it by hand"),
        text(format!(
            "Download {} from huggingface.co/{} (revision {}) into a folder, then choose it \
             here; Blossom checks each file and copies them to {folder}. Copying the files \
             there yourself works too.",
            files.join(", "),
            model.repo(),
            &model.revision()[..7],
        ))
        .size(12)
        .style(dim),
        row![
            install,
            button(text("Show folder").size(13))
                .on_press(send(Setting::ShowModelFolder))
                .padding([4, 12])
                .style(button::text),
        ]
        .spacing(8),
    ]
    .spacing(6)
    .into()
}

/// A custom model's folder and prefixes, applied together (S16 R10).
fn custom_fields<'a>(p: &'a Panel, saved: (&str, &str, &str)) -> Element<'a, Message> {
    let field = |label, placeholder, value: &'a str, on: fn(String) -> Setting| {
        row![
            text(label).size(13).width(110),
            text_input(placeholder, value)
                .on_input(move |s| send(on(s)))
                .on_submit(send(Setting::ApplyCustom))
                .size(13)
                .padding([4, 8]),
        ]
        .spacing(8)
        .align_y(iced::Center)
    };
    let changed = (
        p.custom_path.trim(),
        p.query_prefix.as_str(),
        p.passage_prefix.as_str(),
    ) != (saved.0.trim(), saved.1, saved.2);
    let mut apply = button(text("Apply").size(13))
        .padding([4, 12])
        .style(button::primary);
    if changed {
        apply = apply.on_press(send(Setting::ApplyCustom));
    }
    column![
        row![
            field(
                "Folder",
                "~/models/my-model",
                &p.custom_path,
                Setting::CustomPath
            ),
            button(text("Choose…").size(13))
                .on_press(send(Setting::PickCustom))
                .padding([4, 10])
                .style(crate::style::outline),
        ]
        .spacing(8)
        .align_y(iced::Center),
        field(
            "Search prefix",
            "e.g. query: ",
            &p.query_prefix,
            Setting::QueryPrefix
        ),
        field(
            "Note prefix",
            "e.g. passage: ",
            &p.passage_prefix,
            Setting::PassagePrefix
        ),
        row![
            text(
                "The folder needs config.json, tokenizer.json and model.safetensors of a BERT \
                 or XLM-RoBERTa sentence model. The prefixes are what its model card asks for; \
                 leave them empty if it asks for none."
            )
            .size(12)
            .style(dim)
            .width(Fill),
            apply,
        ]
        .spacing(8)
        .align_y(iced::Center),
    ]
    .spacing(8)
    .into()
}

/// The server's address and model, applied together.
fn server_fields<'a>(p: &'a Panel, saved: (&str, &str)) -> Element<'a, Message> {
    let field = |label, placeholder, value: &'a str, on: fn(String) -> Setting| {
        row![
            text(label).size(13).width(70),
            text_input(placeholder, value)
                .on_input(move |s| send(on(s)))
                .on_submit(send(Setting::ApplyServer))
                .size(13)
                .padding([4, 8]),
        ]
        .spacing(8)
        .align_y(iced::Center)
    };
    let changed = (p.server.trim(), p.server_model.trim()) != (saved.0.trim(), saved.1.trim());
    let mut apply = button(text("Apply").size(13))
        .padding([4, 12])
        .style(button::primary);
    if changed {
        apply = apply.on_press(send(Setting::ApplyServer));
    }
    column![
        field(
            "Address",
            blossom_semantic::DEFAULT_URL,
            &p.server,
            Setting::Server
        ),
        field(
            "Model",
            blossom_semantic::DEFAULT_MODEL,
            &p.server_model,
            Setting::ServerModel
        ),
        row![
            text("Empty fields use the defaults shown (Ollama on this computer).")
                .size(12)
                .style(dim)
                .width(Fill),
            apply,
        ]
        .spacing(8)
        .align_y(iced::Center),
        text("A server that needs an API key: set api_key_env in the settings file.")
            .size(12)
            .style(dim),
    ]
    .spacing(8)
    .into()
}

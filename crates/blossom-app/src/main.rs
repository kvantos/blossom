//! Blossom: a desktop org-mode notes app.
//!
//! `blossom [VAULT]` opens `VAULT`, or the `vault` from
//! `~/.config/blossom/config.toml`, or a welcome screen to choose one. The
//! config file is made on first launch, and the app writes the choices made
//! in it back there (see `blossom_vault::config::edit`).

mod agenda;
mod answers;
mod app;
mod capture_editor;
mod cjk;
mod code;
mod crash;
mod desktop;
mod diagram;
mod drag;
mod draw;
mod edited;
mod editor;
mod excalidraw;
mod file;
mod fonts;
mod format;
mod headings;
mod icons;
mod keys;
mod log;
mod md;
mod meaning;
mod menu;
mod meta;
mod newfile;
mod outline;
mod panels;
mod pdf;
mod quit;
mod read;
mod script;
mod search;
mod select;
mod settings;
mod settings_panel;
mod shot;
#[cfg(test)]
mod snap;
mod state;
mod style;
mod summaries;
mod topbar;
mod tree;
mod watch;
mod worker;
mod writing;

use std::path::PathBuf;

use blossom_vault::config::{self, Config};

use crate::app::App;
use crate::worker::OpenVault;

/// The app id: the name of the desktop entry and of the `AppStream` file,
/// and the Wayland app id, so the desktop matches the window to its icon.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const APP_ID: &str = "io.github.kvantos.Blossom";

/// The window: size, icon (for X11 and taskbars that read it) and app id.
fn window_settings() -> iced::window::Settings {
    let icon =
        iced::window::icon::from_file_data(include_bytes!("../../../assets/icons/256.png"), None);
    #[cfg(target_os = "linux")]
    let platform_specific = iced::window::settings::PlatformSpecific {
        application_id: APP_ID.to_string(),
        ..Default::default()
    };
    #[cfg(not(target_os = "linux"))]
    let platform_specific = iced::window::settings::PlatformSpecific::default();
    iced::window::Settings {
        size: iced::Size::new(1200.0, 760.0),
        icon: icon.ok(),
        platform_specific,
        ..Default::default()
    }
}

/// The config at `path`: made with every option commented out on first
/// launch, with the old `settings.toml` moved into it. Problems go to stderr
/// and give the defaults.
fn load_config(path: Option<&std::path::Path>) -> Config {
    let Some(path) = path else {
        return Config::default();
    };
    if let Err(e) = config::edit::create(path) {
        eprintln!("blossom: {e}");
    }
    let load = || {
        Config::load(path).unwrap_or_else(|e| {
            eprintln!("blossom: {e}");
            Config::default()
        })
    };
    let config = load();
    match settings::old_path().map(|old| settings::migrate(&old, path, &config.appearance)) {
        Some(Some(message)) => {
            eprintln!("blossom: {message}");
            load()
        }
        Some(None) => load(),
        None => config,
    }
}

fn main() -> iced::Result {
    let arg = std::env::args_os().nth(1).map(PathBuf::from);
    if arg.as_deref().is_some_and(|a| a == "--help" || a == "-h") {
        println!(
            "usage: blossom [VAULT]\n\nOpens the folder VAULT, or `vault` from ~/.config/blossom/config.toml."
        );
        return Ok(());
    }
    // ⌘Q on macOS ends the process without asking the app: save first.
    quit::install();
    // Older versions kept models and indexes elsewhere on macOS (S24 R4).
    let mut told = config::move_old_folders();
    // A panic leaves a report; the next start says where (S24 R2).
    let crashes = config::data_dir().map(|d| d.join("crashes"));
    if let Some(report) = crashes.as_deref().and_then(crash::take_unseen) {
        told.push(crash::message(&report));
    }
    if let Some(dir) = crashes {
        crash::install(dir);
    }
    let config_path = config::default_path();
    let config = load_config(config_path.as_deref());
    let template = OpenVault::new(PathBuf::new(), &config);
    let root = arg.or_else(|| config.vault.as_deref().map(config::expand));
    let open = root.map(|root| OpenVault {
        root,
        ..template.clone()
    });
    let today = chrono::Local::now().date_naive();
    let shot = shot::Plan::from_env();
    // A walkthrough (debug builds): a script that doesn't parse stops here.
    let walkthrough = match script::Script::from_env() {
        None => None,
        Some(Ok(s)) => Some(s),
        Some(Err(e)) => {
            eprintln!("blossom: walkthrough: {e}");
            std::process::exit(2);
        }
    };
    iced::application(
        move || {
            let (app, task) = App::new(
                open.clone(),
                template.clone(),
                today,
                shot.clone(),
                (config.clone(), config_path.clone()),
            );
            (
                app.with_state(state::default_path())
                    .with_script(walkthrough.clone())
                    .with_messages(&told)
                    .with_desktop_entry(desktop::appimage()),
                task,
            )
        },
        App::update,
        App::view,
    )
    .title(App::title)
    .theme(App::theme)
    .subscription(App::subscription)
    .window(window_settings())
    // Closing first writes pending saves (see `App::close`).
    .exit_on_close_request(false)
    .run()
}

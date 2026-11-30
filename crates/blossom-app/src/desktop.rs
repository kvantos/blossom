//! The `AppImage`'s place in the applications menu (S24 R3). On Wayland a
//! window's icon comes from the desktop entry named after its app id, and
//! an `AppImage` installs none, so the dock and task switcher showed a
//! generic icon. The `AppImage` writes its own entry and icons to
//! `~/.local/share` on first run; Settings → Appearance takes them away.

use std::path::{Path, PathBuf};

use crate::APP_ID;

/// The packaged desktop entry; `Exec=` is pointed at the `AppImage`.
const ENTRY: &str = include_str!("../../../packaging/linux/io.github.kvantos.Blossom.desktop");
const SVG: &[u8] = include_bytes!("../../../assets/blossom.svg");
const PNG: &[u8] = include_bytes!("../../../assets/icons/256.png");

/// The `AppImage` this runs from (`$APPIMAGE`, set by its runtime).
pub fn appimage() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_file())
}

/// The files, under the data home (`~/.local/share`).
fn files(home: &Path) -> [PathBuf; 3] {
    [
        home.join("applications").join(format!("{APP_ID}.desktop")),
        home.join("icons/hicolor/scalable/apps")
            .join(format!("{APP_ID}.svg")),
        home.join("icons/hicolor/256x256/apps")
            .join(format!("{APP_ID}.png")),
    ]
}

/// The entry for the `AppImage` at `appimage`.
fn entry(appimage: &Path) -> String {
    let exec = format!(
        "\"{}\"",
        appimage.display().to_string().replace('"', "\\\"")
    );
    ENTRY
        .lines()
        .map(|l| match l.strip_prefix("Exec=") {
            Some(rest) => format!("Exec={exec}{}", rest.strip_prefix("blossom").unwrap_or("")),
            None => l.to_string(),
        })
        .chain(std::iter::once(format!("TryExec={}", appimage.display())))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

/// Writes the entry and icons for `appimage`, unless they are there
/// already for it. Whether anything was written.
///
/// # Errors
/// When a file can't be written.
pub fn install(home: &Path, appimage: &Path) -> std::io::Result<bool> {
    let [desktop, svg, png] = files(home);
    let text = entry(appimage);
    if std::fs::read_to_string(&desktop).is_ok_and(|t| t == text) && svg.is_file() && png.is_file()
    {
        return Ok(false);
    }
    for (path, bytes) in [(&desktop, text.as_bytes()), (&svg, SVG), (&png, PNG)] {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, bytes)?;
    }
    Ok(true)
}

/// Removes the entry and icons (only ours: an entry not pointing at an
/// `AppImage`, from a package, is left alone).
///
/// # Errors
/// When a file can't be removed.
pub fn remove(home: &Path) -> std::io::Result<()> {
    let [desktop, svg, png] = files(home);
    if !is_ours(home) {
        return Ok(());
    }
    for path in [desktop, svg, png] {
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// Whether the entry there is one an `AppImage` wrote.
pub fn is_ours(home: &Path) -> bool {
    let [desktop, ..] = files(home);
    std::fs::read_to_string(desktop).is_ok_and(|t| t.lines().any(|l| l.starts_with("TryExec=")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_points_at_the_appimage_and_goes_again() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let image = Path::new("/home/me/Apps/Blossom 0.4.0.AppImage");
        assert!(install(home, image).unwrap());
        let [desktop, svg, png] = files(home);
        let text = std::fs::read_to_string(&desktop).unwrap();
        assert!(
            text.contains("Exec=\"/home/me/Apps/Blossom 0.4.0.AppImage\" %f\n"),
            "{text}"
        );
        assert!(text.contains(&format!("Icon={APP_ID}\n")));
        assert!(text.contains(&format!("StartupWMClass={APP_ID}\n")));
        assert!(svg.is_file() && png.is_file() && is_ours(home));
        // Nothing to do the second time; a moved AppImage rewrites it.
        assert!(!install(home, image).unwrap());
        assert!(install(home, Path::new("/opt/Blossom.AppImage")).unwrap());
        remove(home).unwrap();
        assert!(!desktop.exists() && !svg.exists() && !png.exists());
        // A package's entry isn't ours to remove.
        std::fs::create_dir_all(desktop.parent().unwrap()).unwrap();
        std::fs::write(&desktop, ENTRY).unwrap();
        remove(home).unwrap();
        assert!(desktop.exists());
    }
}

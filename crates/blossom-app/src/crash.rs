//! Crash reports (S24 R2): a panic writes what happened, where, and a
//! backtrace to `crashes/crash-YYYYMMDD-HHMMSS.txt` in the data folder,
//! and the next start says where it is.

use std::path::{Path, PathBuf};

/// The file naming the newest report nobody was told about yet.
const UNSEEN: &str = "unseen";

/// Writes a report for every panic in `dir`, then runs the default hook
/// (which prints the message as before).
pub fn install(dir: PathBuf) {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_string();
        let text = report(&info.to_string(), &thread, &backtrace.to_string());
        let _ = write(&dir, chrono::Local::now().naive_local(), &text);
        default(info);
    }));
}

/// The report's text.
fn report(panic: &str, thread: &str, backtrace: &str) -> String {
    format!(
        "Blossom {} crashed.\nThread: {thread}\n{panic}\n\nBacktrace:\n{backtrace}",
        env!("CARGO_PKG_VERSION")
    )
}

/// Writes `text` as a new report in `dir` and marks it unseen.
fn write(dir: &Path, now: chrono::NaiveDateTime, text: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("crash-{}.txt", now.format("%Y%m%d-%H%M%S")));
    std::fs::write(&path, text)?;
    std::fs::write(dir.join(UNSEEN), path.to_string_lossy().as_bytes())?;
    Ok(path)
}

/// The report written since the last start, if any; it is then seen.
pub fn take_unseen(dir: &Path) -> Option<PathBuf> {
    let marker = dir.join(UNSEEN);
    let path = PathBuf::from(std::fs::read_to_string(&marker).ok()?.trim());
    let _ = std::fs::remove_file(&marker);
    path.is_file().then_some(path)
}

/// The message for a report at `path`.
pub fn message(path: &Path) -> String {
    format!(
        "Blossom stopped unexpectedly last time. The details are in {}; please attach it to a bug report.",
        path.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_is_told_once() {
        let dir = tempfile::tempdir().unwrap();
        let crashes = dir.path().join("crashes");
        assert_eq!(take_unseen(&crashes), None);
        let now = chrono::NaiveDate::from_ymd_opt(2026, 11, 30)
            .unwrap()
            .and_hms_opt(9, 5, 0)
            .unwrap();
        let text = report(
            "panicked at buffer.rs:326:14:\ninvalid cursor",
            "main",
            "0: x",
        );
        let path = write(&crashes, now, &text).unwrap();
        assert!(path.ends_with("crash-20261130-090500.txt"));
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("Thread: main") && saved.contains("invalid cursor"));
        assert_eq!(take_unseen(&crashes), Some(path.clone()));
        assert_eq!(take_unseen(&crashes), None);
        assert!(message(&path).contains("crash-20261130-090500.txt"));
    }
}

//! Reading scans (S20 R13): the built-in engine (`ocrs`, English, with
//! models downloaded on first use) or Tesseract on PATH, chosen by
//! `[import] ocr`.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use blossom_import::scan::{self, Picture, Scan};
use blossom_vault::ScanPages;
use blossom_vault::config::ImportConfig;
use blossom_vault::convert::Tesseract;

use crate::ModelFile;

/// Where the built-in models come from: the `ocrs` author's model
/// bucket, which `ocrs-cli` uses too. It isn't versioned, so the files are
/// pinned by size and SHA-256: a changed file fails to download rather
/// than being used.
pub const OCR_BASE: &str = "https://ocrs-models.s3-accelerate.amazonaws.com";
/// The text detection (first) and recognition models.
pub const OCR_FILES: [ModelFile; 2] = [
    ModelFile {
        name: "text-detection.onnx",
        size: 2_499_479,
        sha256: "a917b23dbd9524b465df7e922641b3ff2981623df4ded5a0234004ef2fee7cfe",
    },
    ModelFile {
        name: "text-recognition.onnx",
        size: 9_713_177,
        sha256: "86c145c2edb96c8caed5b1ebb8f44d706408922211451c309c625157dd6061c5",
    },
];
/// The built-in models' licence: whoever downloads them accepts it.
pub const OCR_LICENCE: (&str, &str) = (
    "CC BY-SA 4.0",
    "https://github.com/robertknight/ocrs-models",
);
/// The longest side the built-in engine reads, in pixels: an A4 page at
/// 300 dpi.
#[cfg(feature = "builtin-model")]
const BUILTIN_MAX_SIDE: u32 = 3_500;

/// How to get Tesseract, for notes and Settings.
pub const TESSERACT_HINT: &str = "install Tesseract and its language packs \
     (brew install tesseract tesseract-lang; pacman -S tesseract tesseract-data-rus; \
     apt install tesseract-ocr tesseract-ocr-rus)";

/// Where the built-in models live under the data folder.
#[must_use]
pub fn ocr_dir(data_dir: &Path) -> PathBuf {
    data_dir
        .join("models")
        .join(format!("ocr-ocrs-{}", &OCR_FILES[0].sha256[..7]))
}

/// Whether the built-in models are there with their pinned sizes.
#[must_use]
pub fn ocr_downloaded(data_dir: &Path) -> bool {
    let dir = ocr_dir(data_dir);
    OCR_FILES.iter().all(|f| {
        std::fs::metadata(dir.join(f.name)).is_ok_and(|m| m.is_file() && m.len() == f.size)
    })
}

/// The built-in models' download size in MB, rounded.
#[must_use]
pub fn ocr_download_mb() -> u64 {
    (OCR_FILES.iter().map(|f| f.size).sum::<u64>() + 500_000) / 1_000_000
}

/// `[import] ocr`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OcrChoice {
    /// Tesseract when it is on PATH, else the built-in engine (default).
    Auto,
    /// The built-in engine.
    Builtin,
    /// Tesseract.
    Tesseract,
    /// Scans aren't read.
    Off,
}

impl OcrChoice {
    /// Every choice, in Settings' order.
    pub const ALL: [OcrChoice; 4] = [
        OcrChoice::Auto,
        OcrChoice::Builtin,
        OcrChoice::Tesseract,
        OcrChoice::Off,
    ];

    /// The config name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            OcrChoice::Auto => "auto",
            OcrChoice::Builtin => "builtin",
            OcrChoice::Tesseract => "tesseract",
            OcrChoice::Off => "off",
        }
    }

    /// The choice in `config`.
    ///
    /// # Errors
    ///
    /// An unknown name.
    pub fn from_config(config: &ImportConfig) -> Result<OcrChoice, String> {
        let Some(name) = config.ocr.as_deref().map(str::trim) else {
            return Ok(OcrChoice::Auto);
        };
        OcrChoice::ALL
            .into_iter()
            .find(|c| c.name().eq_ignore_ascii_case(name))
            .ok_or_else(|| {
                format!("[import] ocr: unknown \"{name}\"; use auto, builtin, tesseract or off")
            })
    }

    /// The engine this choice uses here: `Ok(None)` for Off.
    ///
    /// # Errors
    ///
    /// Tesseract chosen but not installed, or the built-in engine chosen in
    /// a build without it.
    pub fn engine(self, config: &ImportConfig) -> Result<Option<OcrEngine>, String> {
        let tesseract = || {
            Tesseract::find()
                .map(|t| OcrEngine::Tesseract(t, config.languages.clone().unwrap_or_default()))
        };
        match self {
            OcrChoice::Off => Ok(None),
            OcrChoice::Tesseract => tesseract()
                .map(Some)
                .ok_or_else(|| format!("Tesseract isn't installed: {TESSERACT_HINT}")),
            OcrChoice::Auto if cfg!(not(feature = "builtin-model")) => tesseract()
                .map(Some)
                .ok_or_else(|| format!("this build can't read scans by itself: {TESSERACT_HINT}")),
            OcrChoice::Auto => Ok(Some(tesseract().unwrap_or(OcrEngine::Builtin))),
            OcrChoice::Builtin if cfg!(feature = "builtin-model") => Ok(Some(OcrEngine::Builtin)),
            OcrChoice::Builtin => {
                Err("this build has no built-in OCR; set [import] ocr = \"tesseract\"".into())
            }
        }
    }
}

/// An engine that reads scans.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OcrEngine {
    /// `ocrs`, English.
    Builtin,
    /// Tesseract, in these languages (all it has when empty).
    Tesseract(Tesseract, Vec<String>),
}

/// How far reading a scan has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OcrProgress {
    /// Downloading the built-in models: bytes so far and in all.
    Downloading(u64, u64),
    /// About to read page `.0` of `.1` (counting only pages to read).
    Page(usize, usize),
}

/// Reads the text in a scan: `pages` of the file `bytes`. Pages are read
/// in order and joined by blank lines; one that can't be read is
/// skipped. `progress` hears before each page; `Break` stops.
///
/// # Errors
///
/// Why nothing could be read: the models didn't download or load, or the
/// reading was stopped.
pub fn read_scan(
    engine: &OcrEngine,
    data_dir: &Path,
    bytes: &[u8],
    pages: &ScanPages,
    progress: &mut dyn FnMut(OcrProgress) -> ControlFlow<()>,
) -> Result<String, String> {
    let mut reader = Reader::new(engine, data_dir, progress)?;
    let mut text = String::new();
    let mut add = |t: Option<String>| {
        if let Some(t) = t.filter(|t| t.chars().any(char::is_alphanumeric)) {
            text.push_str(&t);
            text.push_str("\n\n");
        }
    };
    match pages {
        ScanPages::Picture => {
            if progress(OcrProgress::Page(1, 1)).is_break() {
                return Err("stopped".into());
            }
            add(scan::picture(bytes).and_then(|p| reader.read(&p)));
        }
        ScanPages::Pdf(pages) => {
            let Some(scan) = Scan::open(bytes) else {
                return Ok(String::new());
            };
            let total = pages.len().min(blossom_import::document::MAX_PAGES);
            for (i, &n) in pages.iter().take(total).enumerate() {
                if progress(OcrProgress::Page(i + 1, total)).is_break() {
                    return Err("stopped".into());
                }
                add(scan.page(n).and_then(|p| reader.read(&p)));
            }
        }
    }
    Ok(blossom_import::document::tidy(&text))
}

/// An engine ready to read.
enum Reader<'a> {
    #[cfg(feature = "builtin-model")]
    Builtin(Box<ocrs::OcrEngine>),
    Tesseract(&'a Tesseract, &'a [String]),
}

impl<'a> Reader<'a> {
    fn new(
        engine: &'a OcrEngine,
        data_dir: &Path,
        progress: &mut dyn FnMut(OcrProgress) -> ControlFlow<()>,
    ) -> Result<Reader<'a>, String> {
        match engine {
            OcrEngine::Tesseract(t, langs) => Ok(Reader::Tesseract(t, langs)),
            #[cfg(feature = "builtin-model")]
            OcrEngine::Builtin => builtin(data_dir, progress).map(|e| Reader::Builtin(Box::new(e))),
            #[cfg(not(feature = "builtin-model"))]
            OcrEngine::Builtin => {
                let _ = (data_dir, progress);
                Err("this build has no built-in OCR".into())
            }
        }
    }

    fn read(&mut self, picture: &Picture) -> Option<String> {
        match self {
            Reader::Tesseract(t, langs) => t.read(picture, langs),
            #[cfg(feature = "builtin-model")]
            Reader::Builtin(engine) => {
                // It can't be stopped mid-page: a smaller page keeps it short
                // (S20 R16).
                let small = picture.at_most(BUILTIN_MAX_SIDE);
                let picture = small.as_ref().unwrap_or(picture);
                let source =
                    ocrs::ImageSource::from_bytes(&picture.grey, (picture.width, picture.height))
                        .ok()?;
                let input = engine.prepare_input(source).ok()?;
                engine.get_text(&input).ok()
            }
        }
    }
}

/// The built-in engine, downloading its models first when they aren't
/// there.
#[cfg(feature = "builtin-model")]
fn builtin(
    data_dir: &Path,
    progress: &mut dyn FnMut(OcrProgress) -> ControlFlow<()>,
) -> Result<ocrs::OcrEngine, String> {
    if !ocr_downloaded(data_dir) {
        crate::download::download_ocr(data_dir, &mut |p| {
            progress(OcrProgress::Downloading(p.done, p.total))
        })
        .map_err(|e| format!("the text-reading model didn't download ({e})"))?;
    }
    let dir = ocr_dir(data_dir);
    let load = |f: &ModelFile| {
        rten::Model::load_file(dir.join(f.name))
            .map_err(|e| format!("the text-reading model didn't load ({e})"))
    };
    let [detection, recognition] = &OCR_FILES;
    ocrs::OcrEngine::new(ocrs::OcrEngineParams {
        detection_model: Some(load(detection)?),
        recognition_model: Some(load(recognition)?),
        ..ocrs::OcrEngineParams::default()
    })
    .map_err(|e| format!("the text-reading model didn't start ({e})"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_from_config() {
        let mut c = ImportConfig::default();
        assert_eq!(OcrChoice::from_config(&c), Ok(OcrChoice::Auto));
        c.ocr = Some("Tesseract".into());
        assert_eq!(OcrChoice::from_config(&c), Ok(OcrChoice::Tesseract));
        c.ocr = Some("paper".into());
        assert!(OcrChoice::from_config(&c).is_err());
        assert_eq!(OcrChoice::Off.engine(&c), Ok(None));
        if cfg!(feature = "builtin-model") {
            assert_eq!(OcrChoice::Builtin.engine(&c), Ok(Some(OcrEngine::Builtin)));
        }
    }

    /// The built-in engine on real scans: `BLOSSOM_OCR_DATA` is a data
    /// folder (the models download there), `BLOSSOM_OCR_SAMPLES` a folder
    /// with `scan.png`, `scan.jpg`, `scan.pdf` (a JPEG page) and `bw.pdf`
    /// (a CCITT page), each showing an ACME invoice.
    #[test]
    #[cfg(feature = "builtin-model")]
    fn real_scans_with_the_builtin_engine() {
        let (Some(data), Some(samples)) = (
            std::env::var_os("BLOSSOM_OCR_DATA"),
            std::env::var_os("BLOSSOM_OCR_SAMPLES"),
        ) else {
            return;
        };
        let samples = PathBuf::from(samples);
        for (file, pages) in [
            ("scan.png", ScanPages::Picture),
            ("scan.jpg", ScanPages::Picture),
            ("scan.pdf", ScanPages::Pdf(vec![1])),
            ("bw.pdf", ScanPages::Pdf(vec![1])),
        ] {
            let bytes = std::fs::read(samples.join(file)).unwrap_or_default();
            let start = std::time::Instant::now();
            let text = read_scan(
                &OcrEngine::Builtin,
                Path::new(&data),
                &bytes,
                &pages,
                &mut |_| ControlFlow::Continue(()),
            );
            eprintln!("{file} ({:?}): {text:?}", start.elapsed());
            let text = text.unwrap_or_default();
            assert!(
                text.contains("ACME") && text.contains("hosting"),
                "{file}: {text}"
            );
        }
    }

    #[test]
    fn pinned_models() {
        for f in OCR_FILES {
            assert_eq!(f.sha256.len(), 64);
        }
        assert_eq!(ocr_download_mb(), 12);
        assert!(ocr_dir(Path::new("/d")).ends_with("models/ocr-ocrs-a917b23"));
    }
}

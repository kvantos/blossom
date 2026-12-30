//! Summaries for `blsm import` (S20 R9, R15): the same models and
//! settings as the app's, downloaded on first use with progress on stderr.
//! Scans are read first (R13).

use std::error::Error;
use std::path::PathBuf;

use blossom_index::NoteIndex;
use blossom_semantic::{Summarizer, Summary, summarise};
use blossom_vault::config::{self, Config};

/// Writes summaries, loading the model with the first one.
pub struct Writer {
    how: Summarizer,
    #[cfg_attr(not(feature = "builtin-model"), allow(dead_code))] // no models
    data_dir: PathBuf,
    /// The vault's tags, most used first.
    tags: Vec<String>,
    #[cfg(feature = "builtin-model")]
    model: Option<blossom_semantic::LocalModel>,
    #[cfg(feature = "builtin-model")]
    graphics: blossom_semantic::Graphics,
}

impl Writer {
    /// The configured writer; `None` when summaries are off.
    ///
    /// # Errors
    ///
    /// A bad `[import]` setting.
    pub fn new(config: &Config, index: &NoteIndex) -> Result<Option<Writer>, Box<dyn Error>> {
        let how = Summarizer::from_config(&config.import, config::data_dir().as_deref())?;
        if how == Summarizer::Off {
            return Ok(None);
        }
        let mut counts: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();
        for n in index.all()? {
            for t in n.record.tags {
                *counts.entry(t).or_default() += 1;
            }
        }
        let mut tags: Vec<(String, usize)> = counts.into_iter().collect();
        tags.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        Ok(Some(Writer {
            how,
            data_dir: config::data_dir().unwrap_or_default(),
            tags: tags.into_iter().map(|(t, _)| t).collect(),
            #[cfg(feature = "builtin-model")]
            model: None,
            #[cfg(feature = "builtin-model")]
            graphics: blossom_semantic::Graphics::from_config(&config.import),
        }))
    }

    /// A summary of `text`, titled `title`.
    ///
    /// # Errors
    ///
    /// Why there is none: the model or server failed.
    pub fn summarise(&mut self, title: &str, text: &str) -> Result<Summary, String> {
        match &self.how {
            Summarizer::Server(settings) => {
                summarise(settings, title, text, &self.tags, &|| false).map_err(|e| e.to_string())
            }
            Summarizer::Off => Err("summaries are off".into()),
            Summarizer::Builtin(m) => self.builtin(*m, title, text),
        }
    }

    #[cfg(feature = "builtin-model")]
    fn builtin(
        &mut self,
        m: blossom_semantic::SummaryModel,
        title: &str,
        text: &str,
    ) -> Result<Summary, String> {
        if self.model.is_none() {
            if !m.is_downloaded(&self.data_dir) {
                download(m, &self.data_dir).map_err(|e| e.to_string())?;
            }
            eprintln!("blsm: loading the {} summary model", m.display_name());
            self.model = Some(
                blossom_semantic::LocalModel::load(m, &self.data_dir, self.graphics, &|| false)
                    .map_err(|e| e.to_string())?,
            );
        }
        let model = self.model.as_ref().ok_or("no model")?;
        summarise(model, title, text, &self.tags, &|| false).map_err(|e| e.to_string())
    }

    #[cfg(not(feature = "builtin-model"))]
    #[allow(clippy::unused_self)] // the same shape as with built-in models
    fn builtin(
        &mut self,
        _: blossom_semantic::SummaryModel,
        _: &str,
        _: &str,
    ) -> Result<Summary, String> {
        Err("this blsm has no built-in models; set [import] summary = \"server\"".into())
    }
}

#[cfg(feature = "builtin-model")]
fn download(
    m: blossom_semantic::SummaryModel,
    data_dir: &std::path::Path,
) -> Result<(), Box<dyn Error>> {
    let (licence, _) = m.licence();
    eprintln!(
        "blsm: downloading the {} summary model ({} MB, only once; licence: {licence}) to {}",
        m.display_name(),
        m.download_mb(),
        m.dir(data_dir).display()
    );
    let mut meter = crate::semantic::Meter::new();
    let result = blossom_semantic::download_summary(m, data_dir, &mut |p| {
        meter.show(|| {
            format!(
                "blsm: downloaded {} of {} MB",
                p.done / 1_000_000,
                m.download_mb()
            )
        });
        std::ops::ControlFlow::Continue(())
    });
    meter.finish();
    Ok(result?)
}

/// The engine that reads scans, as `[import] ocr` says; `None` (with a
/// warning when it can't be used) for none.
pub fn scan_reader(config: &Config) -> Option<blossom_semantic::ocr::OcrEngine> {
    use blossom_semantic::ocr::OcrChoice;
    match OcrChoice::from_config(&config.import).and_then(|c| c.engine(&config.import)) {
        Ok(engine) => engine,
        Err(e) => {
            eprintln!("blsm: scans won't be read: {e}");
            None
        }
    }
}

/// The text read from `pages` of `bytes` with `engine`, page by page with
/// progress on stderr; kept in `cache` for search (S20 R7).
///
/// # Errors
///
/// Why nothing could be read.
pub fn read_scan(
    engine: &blossom_semantic::ocr::OcrEngine,
    pages: &blossom_vault::ScanPages,
    bytes: &[u8],
    cache: &std::path::Path,
) -> Result<String, String> {
    use blossom_semantic::ocr::{OCR_LICENCE, OcrProgress, ocr_download_mb};
    let data_dir = config::data_dir().unwrap_or_default();
    let mut meter = crate::semantic::Meter::new();
    let mut told = false;
    let text = blossom_semantic::ocr::read_scan(engine, &data_dir, bytes, pages, &mut |p| {
        match p {
            OcrProgress::Downloading(done, _) => {
                if !told {
                    told = true;
                    eprintln!(
                        "blsm: downloading the text-reading model ({} MB, only once; licence: {})",
                        ocr_download_mb(),
                        OCR_LICENCE.0
                    );
                }
                meter.show(|| {
                    format!(
                        "blsm: downloaded {} of {} MB",
                        done / 1_000_000,
                        ocr_download_mb()
                    )
                });
            }
            OcrProgress::Page(n, total) => {
                meter.show(|| format!("blsm: reading the scan, page {n} of {total}"));
            }
        }
        std::ops::ControlFlow::Continue(())
    });
    meter.finish();
    let text = text?;
    if !text.is_empty()
        && let Some(dir) = cache.parent()
        && std::fs::create_dir_all(dir).is_ok()
    {
        let tmp = cache.with_extension("tmp");
        if std::fs::write(&tmp, &text).is_ok() {
            let _ = std::fs::rename(&tmp, cache);
        }
    }
    Ok(text)
}

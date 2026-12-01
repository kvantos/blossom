//! Summaries for `blsm import` (S20 R9, R15): the same models and
//! settings as the app's, downloaded on first use with progress on stderr.

use std::error::Error;
use std::path::PathBuf;

use blossom_index::NoteIndex;
use blossom_semantic::{Summarizer, Summary};
use blossom_vault::config::{self, Config};

/// Writes summaries, loading the model with the first one.
pub struct Writer {
    how: Summarizer,
    #[cfg_attr(not(feature = "builtin-model"), allow(dead_code))] // no models
    data_dir: PathBuf,
    /// The vault's tags, most used first.
    tags: Vec<String>,
    #[cfg(feature = "builtin-model")]
    model: Option<blossom_semantic::Summariser>,
}

impl Writer {
    /// The configured writer; `None` when summaries are off.
    ///
    /// # Errors
    ///
    /// A bad `[import]` setting.
    pub fn new(config: &Config, index: &NoteIndex) -> Result<Option<Writer>, Box<dyn Error>> {
        let how = Summarizer::from_config(&config.import)?;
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
                blossom_semantic::summarise_with_server(settings, title, text, &self.tags)
                    .map_err(|e| e.to_string())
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
                blossom_semantic::Summariser::load(m, &self.data_dir).map_err(|e| e.to_string())?,
            );
        }
        let model = self.model.as_mut().ok_or("no model")?;
        model
            .summarise(title, text, &self.tags, &|| false)
            .map_err(|e| e.to_string())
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

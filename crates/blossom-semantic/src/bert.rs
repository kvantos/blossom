//! A built-in model run on the CPU with candle's BERT, or its XLM-RoBERTa
//! for models whose `config.json` says so (`multilingual-e5-base`).
//!
//! Texts get the model's prefix, are tokenized with its own tokenizer,
//! truncated to [`MAX_TOKENS`] and padded per batch; the attention mask
//! keeps padding out of the result. Token vectors are pooled as the model
//! was trained ([`Pooling`]).

use std::fs;
use std::path::Path;

use candle_core::{DType, Device, IndexOp, Tensor};
use candle_nn::VarBuilder;
use candle_transformers::models::bert::{BertModel, Config, DTYPE};
use candle_transformers::models::xlm_roberta::{Config as RobertaConfig, XLMRobertaModel};
use tokenizers::{PaddingParams, PaddingStrategy, Tokenizer, TruncationParams};

use crate::model::{Model, Pooling};
use crate::{CustomModel, Embedder, SemanticError};

/// Tokens per text at most, all the models take. Notes are cut into parts
/// well below it (S35 R1).
pub const MAX_TOKENS: usize = 512;

/// A loaded built-in or custom model.
pub struct BertEmbedder {
    pooling: Pooling,
    query_prefix: String,
    passage_prefix: String,
    id: String,
    bert: Encoder,
    tokenizer: Tokenizer,
    dims: usize,
}

impl std::fmt::Debug for BertEmbedder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BertEmbedder")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// The network that turns tokens into vectors.
enum Encoder {
    Bert(BertModel),
    Roberta(XLMRobertaModel),
}

/// Checks a custom model folder: its pooling, and a hash of its files for
/// its id (the weights by size, which is quick and changes with them).
///
/// # Errors
///
/// What is missing or wrong, in words that say what to do.
pub fn custom_check(dir: &Path) -> Result<(Pooling, u64), SemanticError> {
    let file = |name: &str| dir.join(name);
    for name in ["config.json", "tokenizer.json", "model.safetensors"] {
        if !file(name).is_file() {
            return Err(err(format!(
                "{} has no {name}; a model folder needs config.json, tokenizer.json and \
                 model.safetensors",
                dir.display()
            )));
        }
    }
    let config = fs::read_to_string(file("config.json"))?;
    let kind: serde_json::Value =
        serde_json::from_str(&config).map_err(|e| err(format!("config.json: {e}")))?;
    let model_type = kind["model_type"].as_str().unwrap_or("");
    if model_type != "bert" && model_type != "xlm-roberta" {
        return Err(err(format!(
            "{} is a {model_type} model; Blossom runs BERT and XLM-RoBERTa models. \
             For others, run them in Ollama and choose Server.",
            dir.display()
        )));
    }
    let pooling = fs::read_to_string(file("1_Pooling/config.json"))
        .ok()
        .and_then(|p| serde_json::from_str::<serde_json::Value>(&p).ok())
        .map_or(Pooling::Mean, |p| {
            if p["pooling_mode_cls_token"].as_bool() == Some(true) {
                Pooling::Cls
            } else {
                Pooling::Mean
            }
        });
    let weights = fs::metadata(file("model.safetensors"))?.len();
    let tokenizer = fs::read_to_string(file("tokenizer.json"))?;
    let id = crate::text_hash(&format!("{config}\n{weights}\n{tokenizer}"));
    Ok((pooling, id))
}

fn err(what: impl std::fmt::Display) -> SemanticError {
    SemanticError::Embed(what.to_string())
}

impl BertEmbedder {
    /// Loads `model` from its folder under `data_dir`.
    ///
    /// # Errors
    ///
    /// When the model isn't downloaded or its files can't be read.
    pub fn load(model: Model, data_dir: &Path) -> Result<BertEmbedder, SemanticError> {
        if !model.is_downloaded(data_dir) {
            return Err(SemanticError::NotDownloaded(model));
        }
        BertEmbedder::load_dir(
            &model.dir(data_dir),
            model.id(),
            model.pooling(),
            model.query_prefix(),
            model.passage_prefix(),
        )
    }

    /// Loads a model folder of the user's own (spec S16 R10): it must hold
    /// `config.json`, `tokenizer.json` and `model.safetensors` of a BERT or
    /// XLM-RoBERTa model; `1_Pooling/config.json`, when there, says how
    /// to pool (mean otherwise).
    ///
    /// # Errors
    ///
    /// A missing file, another kind of model (in words that say what to do
    /// instead), or files that can't be read.
    pub fn load_custom(c: &CustomModel) -> Result<BertEmbedder, SemanticError> {
        let (pooling, id) = custom_check(&c.path)?;
        let id = format!(
            "custom-{id:016x}-{:08x}",
            crate::text_hash(&format!("{}\n{}", c.query_prefix, c.passage_prefix)) & 0xffff_ffff
        );
        BertEmbedder::load_dir(&c.path, id, pooling, &c.query_prefix, &c.passage_prefix)
    }

    fn load_dir(
        dir: &Path,
        id: String,
        pooling: Pooling,
        query_prefix: &str,
        passage_prefix: &str,
    ) -> Result<BertEmbedder, SemanticError> {
        let config_bytes = fs::read(dir.join("config.json"))?;
        let kind: serde_json::Value =
            serde_json::from_slice(&config_bytes).map_err(|e| err(format!("config.json: {e}")))?;
        let model_type = kind["model_type"].as_str().unwrap_or("bert");
        let mut tokenizer = Tokenizer::from_file(dir.join("tokenizer.json"))
            .map_err(|e| err(format!("tokenizer.json: {e}")))?;
        let pad_id = ["[PAD]", "<pad>"]
            .iter()
            .find_map(|t| tokenizer.token_to_id(t))
            .unwrap_or(0);
        tokenizer.with_padding(Some(PaddingParams {
            strategy: PaddingStrategy::BatchLongest,
            pad_id,
            ..PaddingParams::default()
        }));
        tokenizer
            .with_truncation(Some(TruncationParams {
                max_length: MAX_TOKENS,
                ..TruncationParams::default()
            }))
            .map_err(err)?;
        let weights = fs::read(dir.join("model.safetensors"))?;
        let vb = VarBuilder::from_buffered_safetensors(weights, DTYPE, &Device::Cpu)
            .map_err(|e| err(format!("model.safetensors: {e}")))?;
        let (bert, dims) = if model_type == "xlm-roberta" {
            let config: RobertaConfig = serde_json::from_slice(&config_bytes)
                .map_err(|e| err(format!("config.json: {e}")))?;
            let m = XLMRobertaModel::new(&config, vb).map_err(|e| err(format!("model: {e}")))?;
            (Encoder::Roberta(m), config.hidden_size)
        } else {
            let config: Config = serde_json::from_slice(&config_bytes)
                .map_err(|e| err(format!("config.json: {e}")))?;
            let m = BertModel::load(vb, &config).map_err(|e| err(format!("model: {e}")))?;
            (Encoder::Bert(m), config.hidden_size)
        };
        Ok(BertEmbedder {
            pooling,
            query_prefix: query_prefix.to_string(),
            passage_prefix: passage_prefix.to_string(),
            id,
            bert,
            tokenizer,
            dims,
        })
    }

    fn embed(&self, prefix: &str, texts: &[&str]) -> Result<Vec<Vec<f32>>, SemanticError> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let inputs: Vec<String> = texts.iter().map(|t| format!("{prefix}{t}")).collect();
        let encodings = self.tokenizer.encode_batch(inputs, true).map_err(err)?;
        let rows =
            |f: &dyn Fn(&tokenizers::Encoding) -> Vec<u32>| -> Result<Tensor, SemanticError> {
                let rows = encodings
                    .iter()
                    .map(|e| Tensor::new(f(e).as_slice(), &Device::Cpu))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(err)?;
                Tensor::stack(&rows, 0).map_err(err)
            };
        let ids = rows(&|e| e.get_ids().to_vec())?;
        let mask = rows(&|e| e.get_attention_mask().to_vec())?;
        let types = ids.zeros_like().map_err(err)?;
        let out = match &self.bert {
            Encoder::Bert(m) => m.forward(&ids, &types, Some(&mask)),
            Encoder::Roberta(m) => m.forward(&ids, &mask, &types, None, None, None),
        }
        .map_err(err)?;
        let pooled = match self.pooling {
            Pooling::Cls => out.i((.., 0, ..)).map_err(err)?,
            Pooling::Mean => {
                let m = mask
                    .to_dtype(DType::F32)
                    .and_then(|m| m.unsqueeze(2))
                    .map_err(err)?;
                let sum = out.broadcast_mul(&m).and_then(|t| t.sum(1)).map_err(err)?;
                let count = m.sum(1).map_err(err)?;
                sum.broadcast_div(&count).map_err(err)?
            }
        };
        pooled.to_vec2::<f32>().map_err(err)
    }
}

impl Embedder for BertEmbedder {
    fn id(&self) -> &str {
        &self.id
    }

    fn dims(&self) -> usize {
        self.dims
    }

    fn embed_passages(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>, SemanticError> {
        self.embed(&self.passage_prefix, texts)
    }

    fn embed_query(&self, text: &str) -> Result<Vec<f32>, SemanticError> {
        self.embed(&self.query_prefix, &[text])?
            .pop()
            .ok_or(SemanticError::Shape {
                expected: 1,
                got: 0,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cosine(a: &[f32], b: &[f32]) -> f32 {
        let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
        let n = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
        dot / (n(a) * n(b))
    }

    #[test]
    fn custom_folders_are_checked() {
        // S16 R10.
        let dir = tempfile::tempdir().unwrap();
        let e = custom_check(dir.path()).unwrap_err().to_string();
        assert!(e.contains("config.json"), "{e}");
        let put = |name: &str, text: &str| {
            let p = dir.path().join(name);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        };
        put("config.json", r#"{"model_type": "mpnet"}"#);
        put("tokenizer.json", "{}");
        put("model.safetensors", "x");
        let e = custom_check(dir.path()).unwrap_err().to_string();
        assert!(e.contains("mpnet model") && e.contains("Ollama"), "{e}");
        put("config.json", r#"{"model_type": "bert"}"#);
        let (pooling, id) = custom_check(dir.path()).unwrap();
        assert_eq!(pooling, Pooling::Mean);
        put(
            "1_Pooling/config.json",
            r#"{"pooling_mode_cls_token": true}"#,
        );
        let (pooling, again) = custom_check(dir.path()).unwrap();
        assert_eq!(
            (pooling, again),
            (Pooling::Cls, id),
            "the id follows the model files"
        );
        put("model.safetensors", "xy");
        assert_ne!(custom_check(dir.path()).unwrap().1, id);
    }

    #[test]
    fn needs_the_files() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(
            BertEmbedder::load(Model::English, dir.path()),
            Err(SemanticError::NotDownloaded(Model::English))
        ));
    }

    /// Runs the real English model from `BLOSSOM_TEST_DATA_DIR` (a data
    /// folder holding `models/<id>/…`): `cargo test -p blossom-semantic
    /// --features builtin-model -- --ignored`.
    #[test]
    #[ignore = "needs the downloaded model"]
    fn english_model_ranks_by_meaning() {
        let data = std::env::var("BLOSSOM_TEST_DATA_DIR").expect("BLOSSOM_TEST_DATA_DIR");
        let e = BertEmbedder::load(Model::English, Path::new(&data)).unwrap();
        assert_eq!(e.dims(), 384);
        let passages = e
            .embed_passages(&[
                "Groceries\nmilk, eggs, bread and butter",
                "Fix the bicycle\nthe rear brake squeaks and the chain is loose",
                "Quarterly report\nrevenue grew 12% while costs stayed flat",
            ])
            .unwrap();
        // A single text and a padded batch give the same vector.
        let alone = e
            .embed_passages(&["Groceries\nmilk, eggs, bread and butter"])
            .unwrap();
        assert!(cosine(&alone[0], &passages[0]) > 0.999);
        let q = e.embed_query("what food do I need to buy").unwrap();
        let scores: Vec<f32> = passages.iter().map(|p| cosine(&q, p)).collect();
        assert!(scores[0] > scores[1] && scores[0] > scores[2], "{scores:?}");
        let q = e.embed_query("bike repair").unwrap();
        let scores: Vec<f32> = passages.iter().map(|p| cosine(&q, p)).collect();
        assert!(scores[1] > scores[0] && scores[1] > scores[2], "{scores:?}");
    }

    /// The relevance set (spec S16 R4): each query must find its headings
    /// and must leave out the unrelated ones. Real model from
    /// `BLOSSOM_TEST_DATA_DIR`; `BLOSSOM_TEST_MODEL` names another built-in
    /// model (`multilingual`, `english-mini`, …; default `english`).
    #[test]
    #[ignore = "needs the downloaded model"]
    #[allow(clippy::too_many_lines)] // mostly the notes and questions
    fn relevance_set() {
        use std::ops::ControlFlow;

        use blossom_core::{Document, Keywords};
        use blossom_index::{Note, records};

        use crate::VectorStore;

        let data = std::env::var("BLOSSOM_TEST_DATA_DIR").expect("BLOSSOM_TEST_DATA_DIR");
        let model = std::env::var("BLOSSOM_TEST_MODEL")
            .ok()
            .and_then(|m| Model::from_name(&m))
            .unwrap_or(Model::English);
        let e = BertEmbedder::load(model, Path::new(&data)).unwrap();
        let org = "\
* TODO Draw the architecture diagram
Boxes for the parser, the index and the app, with arrows between them.
* Groceries
milk, eggs, bread and butter
* TODO Fix the bicycle
The rear brake squeaks and the chain is loose.
* Quarterly report
Revenue grew 12% while costs stayed flat.
* TODO Call the dentist
Book a check-up for next month.
* Keyboard shortcuts
Ctrl+Shift+N captures, Ctrl+Shift+A opens the agenda.
* Holiday plans
Train to the mountains in July, book the hut.
* TODO Pay the rent
Transfer before the first of the month.
* Reading list
A novel, a history of maps, a book on gardening.
* TODO Water the tomatoes
Every evening while it is hot.
* Meeting notes
We agreed on the budget and the next steps.
* TODO Back up the laptop
Copy the photos to the external disk.
* Crosswalk mapping
Map the old codes to the new ones. Columns: source_code, target_code, valid_from.
* TODO Crosswalk: remaining work
Load the 2025 file, check duplicates, send to Anna for review.
* Data warehouse release
Deploy on Friday, then watch the nightly job.
* Interview with the new analyst
Ask about SQL and reporting.
";
        let doc = Document::parse(org, Keywords::default());
        let notes: Vec<Note> = records("a.org", &doc, &Keywords::default(), 0)
            .into_iter()
            .map(Note::from)
            .collect();
        let mut store = VectorStore::in_memory(&e);
        store
            .sync(&e, &crate::Parts::of(&notes), 16, &mut |_| {
                ControlFlow::Continue(())
            })
            .unwrap();
        let cases: [(&str, &[&str], &[&str]); 10] = [
            (
                "diagram",
                &["Draw the architecture diagram"],
                &["Groceries", "Pay the rent", "Water the tomatoes"],
            ),
            (
                "bike repair",
                &["Fix the bicycle"],
                &["Quarterly report", "Reading list"],
            ),
            (
                "food shopping",
                &["Groceries"],
                &["Back up the laptop", "Keyboard shortcuts"],
            ),
            (
                "monthly bills",
                &["Pay the rent"],
                &["Water the tomatoes", "Keyboard shortcuts"],
            ),
            (
                "vacation",
                &["Holiday plans"],
                &["Back up the laptop", "Meeting notes"],
            ),
            // Questions (S34 R2) …
            (
                "what is left for crosswalk task",
                &["Crosswalk: remaining work", "Crosswalk mapping"],
                &["Groceries", "Call the dentist", "Pay the rent"],
            ),
            (
                "what columns did we agree on for the crosswalk",
                &["Crosswalk mapping"],
                &["Groceries", "Fix the bicycle", "Holiday plans"],
            ),
            (
                "when is the data warehouse deployed",
                &["Data warehouse release"],
                &["Groceries", "Call the dentist"],
            ),
            // … and ones no note answers (R3).
            (
                "who won the football match",
                &[],
                &["Groceries", "Pay the rent", "Reading list", "Holiday plans"],
            ),
            (
                "guitar chords",
                &[],
                &["Groceries", "Pay the rent", "Reading list", "Holiday plans"],
            ),
        ];
        for (query, must, must_not) in cases {
            let hits = store.search(&e, query, &notes, 50).unwrap();
            let titles: Vec<&str> = hits
                .iter()
                .map(|h| notes[h.index].record.title.as_str())
                .collect();
            for m in must {
                assert!(
                    titles.contains(m),
                    "{query:?} should find {m:?}: {titles:?}"
                );
            }
            for m in must_not {
                assert!(
                    !titles.contains(m),
                    "{query:?} shouldn't show {m:?}: {titles:?}"
                );
            }
        }
    }
}

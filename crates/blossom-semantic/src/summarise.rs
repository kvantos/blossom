//! Running a built-in summary model with candle (S20 R15): a quantized
//! GGUF model of one of the families below, greedy decoding, its own chat
//! template (with thinking turned off for `SmolLM3`).

use std::path::Path;

use candle_core::quantized::gguf_file;
use candle_core::{Device, Tensor};
use candle_transformers::generation::{LogitsProcessor, Sampling};
use candle_transformers::models::{quantized_lfm2, smol::quantized_smollm3};
use tokenizers::Tokenizer;

use crate::SemanticError;
use crate::summary::{READ_CHARS, Summary, SummaryModel, parse, prompt_reading};

/// At most this many tokens are written.
const MAX_NEW: usize = 320;

/// The longest prompt plus answer; caps tables a model sets aside up
/// front for its whole context.
const CONTEXT: u32 = 4096;

/// A model family, from the GGUF file's `general.architecture`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// Liquid AI's `LFM2` (`ChatML`).
    Lfm2,
    /// `SmolLM3` (`ChatML`, thinks unless told not to).
    SmolLm3,
}

impl Family {
    fn from_architecture(arch: &str) -> Option<Family> {
        Some(match arch {
            "lfm2" => Family::Lfm2,
            "smollm3" => Family::SmolLm3,
            _ => return None,
        })
    }

    /// The chat up to the start of the model's answer.
    fn chat(self, system: &str, user: &str) -> String {
        match self {
            Family::SmolLm3 => format!(
                "<|im_start|>system\n{system}\n/no_think<|im_end|>\n<|im_start|>user\n{user}<|im_end|>\n\
                 <|im_start|>assistant\n<think>\n\n</think>\n"
            ),
            Family::Lfm2 => format!(
                "<|startoftext|><|im_start|>system\n{system}<|im_end|>\n<|im_start|>user\n{user}\
                 <|im_end|>\n<|im_start|>assistant\n"
            ),
        }
    }

    /// Tokens that end the answer.
    fn stops(self) -> &'static [&'static str] {
        match self {
            Family::Lfm2 | Family::SmolLm3 => &["<|im_end|>", "<|endoftext|>", "<|end_of_text|>"],
        }
    }
}

/// The loaded weights of one family.
enum Weights {
    Lfm2(quantized_lfm2::ModelWeights),
    SmolLm3(quantized_smollm3::QuantizedModelForCausalLM),
}

impl Weights {
    /// The logits for the last token of `input`, which starts at `at`. At
    /// 0 every family forgets what it read before.
    fn forward(&mut self, input: &Tensor, at: usize) -> candle_core::Result<Tensor> {
        let logits = match self {
            Weights::Lfm2(m) => m.forward(input, at)?,
            Weights::SmolLm3(m) => {
                if at == 0 {
                    m.clear_kv_cache();
                }
                m.forward(input, at)?
            }
        };
        // Some give [1, vocab], others [1, seq, vocab]: the last row.
        let logits = logits.squeeze(0)?;
        if logits.rank() == 2 {
            let n = logits.dim(0)?;
            logits.get(n - 1)
        } else {
            Ok(logits)
        }
    }
}

/// A loaded summary model.
pub struct Summariser {
    model: SummaryModel,
    family: Family,
    weights: Weights,
    tokenizer: Tokenizer,
    stops: Vec<u32>,
}

impl std::fmt::Debug for Summariser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Summariser")
            .field("model", &self.model)
            .field("family", &self.family)
            .finish_non_exhaustive()
    }
}

fn err(e: impl std::fmt::Display) -> SemanticError {
    SemanticError::Embed(format!("summary model: {e}"))
}

impl Summariser {
    /// Loads `model` from `data_dir` (downloaded already).
    ///
    /// # Errors
    ///
    /// When it isn't downloaded or can't be read.
    pub fn load(model: SummaryModel, data_dir: &Path) -> Result<Summariser, SemanticError> {
        if !model.is_downloaded(data_dir) {
            return Err(err(format!("{} isn't downloaded", model.display_name())));
        }
        Summariser::load_from(model, &model.dir(data_dir))
    }

    /// Loads `model`'s files from `dir`.
    ///
    /// # Errors
    ///
    /// When a file is missing or can't be read.
    pub fn load_from(model: SummaryModel, dir: &Path) -> Result<Summariser, SemanticError> {
        let [weights, tokenizer] = model.files();
        Summariser::open(
            model,
            &dir.join(weights.file.name),
            &dir.join(tokenizer.file.name),
        )
    }

    /// Loads `model` from these files; the family comes from the file.
    fn open(
        model: SummaryModel,
        path: &Path,
        tokenizer: &Path,
    ) -> Result<Summariser, SemanticError> {
        let tokenizer = Tokenizer::from_file(tokenizer).map_err(err)?;
        let mut file = std::fs::File::open(path)?;
        let mut content = gguf_file::Content::read(&mut file).map_err(err)?;
        let arch = content
            .metadata
            .get("general.architecture")
            .and_then(|v| v.to_string().ok())
            .cloned()
            .unwrap_or_default();
        let family = Family::from_architecture(&arch)
            .ok_or_else(|| err(format!("unknown model family \"{arch}\"")))?;
        let key = format!("{arch}.context_length");
        if content
            .metadata
            .get(&key)
            .and_then(|v| v.to_u32().ok())
            .is_some_and(|n| n > CONTEXT)
        {
            content.metadata.insert(key, gguf_file::Value::U32(CONTEXT));
        }
        let cpu = Device::Cpu;
        let weights = match family {
            Family::Lfm2 => Weights::Lfm2(
                quantized_lfm2::ModelWeights::from_gguf(content, &mut file, &cpu).map_err(err)?,
            ),
            Family::SmolLm3 => {
                drop(content);
                Weights::SmolLm3(
                    quantized_smollm3::QuantizedModelForCausalLM::from_gguf(path, &cpu, false)
                        .map_err(err)?,
                )
            }
        };
        let stops = family
            .stops()
            .iter()
            .filter_map(|t| tokenizer.token_to_id(t))
            .collect();
        Ok(Summariser {
            model,
            family,
            weights,
            tokenizer,
            stops,
        })
    }

    /// The model's family.
    #[must_use]
    pub fn family(&self) -> Family {
        self.family
    }

    /// Which model this is.
    #[must_use]
    pub fn model(&self) -> SummaryModel {
        self.model
    }

    /// The prompt's tokens, with the document cut so that they and the
    /// answer fit in [`CONTEXT`] (S25 R8): 8,000 characters of English
    /// are about 2,000 tokens, but of Chinese or Russian many more.
    fn prompt_tokens(
        &self,
        title: &str,
        text: &str,
        tags: &[String],
    ) -> Result<Vec<u32>, SemanticError> {
        let room = CONTEXT as usize - MAX_NEW;
        let mut chars = READ_CHARS;
        loop {
            let (system, user) = prompt_reading(title, text, tags, chars);
            // The answer starts in the form asked for.
            let chat = self.family.chat(&system, &user) + "Summary:";
            let tokens = self.tokenizer.encode(chat, false).map_err(err)?;
            let tokens = tokens.get_ids().to_vec();
            if tokens.len() <= room || chars == 0 {
                return Ok(tokens);
            }
            chars = fewer_chars(chars, tokens.len(), room);
        }
    }

    /// A summary of `text` (titled `title`), with tags chosen from `tags`
    /// first. `stop` is asked between tokens; when it says yes, the work
    /// ends with an error.
    ///
    /// # Errors
    ///
    /// When the model fails or `stop` says so.
    pub fn summarise(
        &mut self,
        title: &str,
        text: &str,
        tags: &[String],
        stop: &dyn Fn() -> bool,
    ) -> Result<Summary, SemanticError> {
        let mut tokens = self.prompt_tokens(title, text, tags)?;
        let start = tokens.len();
        let mut sampler = LogitsProcessor::from_sampling(0, Sampling::ArgMax);
        let device = Device::Cpu;
        let mut input = Tensor::new(tokens.as_slice(), &device)
            .and_then(|t| t.unsqueeze(0))
            .map_err(err)?;
        let mut at = 0;
        let clock = std::time::Instant::now();
        for _ in 0..MAX_NEW {
            if at > 0 && std::env::var_os("BLOSSOM_SUMMARY_TIMING").is_some() && at == start {
                eprintln!(
                    "prompt {start} tokens: {:.1} s",
                    clock.elapsed().as_secs_f32()
                );
            }
            if stop() {
                return Err(err("stopped"));
            }
            let logits = self.weights.forward(&input, at).map_err(err)?;
            let recent = &tokens[tokens.len().saturating_sub(64).max(start)..];
            let logits = candle_transformers::utils::apply_repeat_penalty(&logits, 1.1, recent)
                .map_err(err)?;
            let next = sampler.sample(&logits).map_err(err)?;
            at = tokens.len();
            if self.stops.contains(&next) {
                break;
            }
            tokens.push(next);
            input = Tensor::new(&[next], &device)
                .and_then(|t| t.unsqueeze(0))
                .map_err(err)?;
        }
        if std::env::var_os("BLOSSOM_SUMMARY_TIMING").is_some() {
            eprintln!(
                "{} tokens in {:.1} s",
                tokens.len() - start,
                clock.elapsed().as_secs_f32()
            );
        }
        let answer = self.tokenizer.decode(&tokens[start..], true).map_err(err)?;
        let answer = format!("Summary:{answer}");
        Ok(parse(&answer, tags))
    }
}

/// How many characters to read next, when `chars` gave `tokens` and
/// only `room` fit: in proportion, less a tenth for the instructions'
/// share, and always fewer than before.
fn fewer_chars(chars: usize, tokens: usize, room: usize) -> usize {
    let next = chars * room / tokens.max(1) * 9 / 10;
    next.min(chars.saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_prompt_is_cut_to_fit() {
        // S25 R8: 8,000 characters of Chinese may be 8,000 tokens.
        assert_eq!(fewer_chars(8_000, 8_000, 3_776), 3_398);
        assert!(fewer_chars(10, 11, 10) < 10);
        assert_eq!(fewer_chars(1, 5_000, 3_776), 0);
    }

    /// Whether any run of 4 words (or, without spaces, 8 characters)
    /// comes back in `text`: a sign of a model going round in circles.
    fn repeats(text: &str) -> bool {
        let lower = text.to_lowercase();
        let words: Vec<&str> = lower.split_whitespace().collect();
        let grams: Vec<String> = if words.len() > 8 {
            words.windows(4).map(|w| w.join(" ")).collect()
        } else {
            let chars: Vec<char> = lower.chars().filter(|c| !c.is_whitespace()).collect();
            chars.windows(8).map(|w| w.iter().collect()).collect()
        };
        // Overlapping windows of one phrase don't count: only a later one.
        let gap = if words.len() > 8 { 4 } else { 8 };
        grams
            .iter()
            .enumerate()
            .any(|(i, g)| grams.iter().skip(i + gap).any(|h| h == g))
    }

    #[test]
    fn repetition_is_found() {
        assert!(repeats(
            "The rent is due. The rent is due in March. The rent is due in March again."
        ));
        assert!(!repeats(
            "The society sets rules for plot holders: hoses after 6 pm, no bonfires, rent by 1 March."
        ));
    }

    /// Runs the real model when `BLOSSOM_SUMMARY_DIR` names a folder holding
    /// its files (`BLOSSOM_SUMMARY_MODEL`, default `english`). Prints each
    /// summary with its time, for the summary test set (S20 design).
    #[test]
    fn summaries_from_a_real_model() {
        let Some(dir) = std::env::var_os("BLOSSOM_SUMMARY_DIR") else {
            return;
        };
        let name = std::env::var("BLOSSOM_SUMMARY_MODEL").unwrap_or_else(|_| "smollm3".into());
        let model = SummaryModel::from_name(&name).unwrap();
        let dir = Path::new(&dir);
        let mut s = match std::env::var_os("BLOSSOM_SUMMARY_GGUF") {
            Some(f) => Summariser::open(model, &dir.join(f), &dir.join("tokenizer.json")),
            None => Summariser::load_from(model, dir),
        }
        .unwrap();
        let tags: Vec<String> = ["finance", "garden", "work", "health", "travel", "home"]
            .map(String::from)
            .to_vec();
        let mut failed = Vec::new();
        let all = std::time::Instant::now();
        for (title, text, must) in crate::summary::tests::SET {
            // The long one repeats to well past what the model reads.
            let long;
            let text = if text.len() < 2_000 && title.starts_with("Garden") {
                long = text.repeat(4);
                long.as_str()
            } else {
                text
            };
            let t = std::time::Instant::now();
            let sum = s.summarise(title, text, &tags, &|| false).unwrap();
            println!(
                "--- {title} ({:.1} s)\n{}\ntags: {:?}",
                t.elapsed().as_secs_f32(),
                sum.text,
                sum.tags
            );
            let named = must
                .iter()
                .any(|m| sum.text.to_lowercase().contains(&m.to_lowercase()));
            let copied = text.contains(&sum.text);
            let length = sum.text.chars().count() <= 600;
            let repeats = repeats(&sum.text);
            let mut why = Vec::new();
            for (bad, what) in [
                (!named, "misses the subject"),
                (copied, "copies"),
                (!length, "too long"),
                (repeats, "repeats itself"),
                (sum.tags.len() < 2, "no tags"),
            ] {
                if bad {
                    why.push(what);
                }
            }
            if !why.is_empty() {
                println!("FAILED: {}", why.join(", "));
                failed.push(*title);
            }
        }
        println!(
            "=== {:.0} s in all; failed: {failed:?}",
            all.elapsed().as_secs_f32()
        );
        assert_eq!(failed, Vec::<&str>::new());
    }
}

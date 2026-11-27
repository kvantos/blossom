//! The built-in models: which files, from which pinned revision, with which
//! checksums, and how each is used. Downloading and running them needs the
//! `builtin-model` feature; this part is always there so settings can be
//! read and shown without it.

use std::path::{Path, PathBuf};

/// A built-in embedding model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    /// `BAAI/bge-small-en-v1.5`: English, 384 dimensions, ~130 MB.
    English,
    /// `intfloat/multilingual-e5-small`: about 100 languages, 384
    /// dimensions, ~490 MB.
    Multilingual,
    /// `BAAI/bge-base-en-v1.5`: English, better than the small one, 768
    /// dimensions, ~440 MB (spec S16 R9).
    EnglishBase,
    /// `sentence-transformers/all-MiniLM-L6-v2`: English, small and fast,
    /// 384 dimensions, ~90 MB.
    EnglishMini,
    /// `intfloat/multilingual-e5-base`: about 100 languages, better than
    /// the small one, 768 dimensions, ~1.1 GB. An XLM-RoBERTa model, not
    /// BERT.
    MultilingualBase,
}

/// How a model turns per-token vectors into one vector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pooling {
    /// The first (`[CLS]`) token's vector.
    Cls,
    /// The mean over the real (unpadded) tokens.
    Mean,
}

/// A file of a model, pinned by size and SHA-256.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelFile {
    /// Name in the repository and on disk.
    pub name: &'static str,
    /// Size in bytes.
    pub size: u64,
    /// SHA-256, lowercase hex.
    pub sha256: &'static str,
}

impl Model {
    /// Every built-in model.
    pub const ALL: [Model; 5] = [
        Model::English,
        Model::EnglishBase,
        Model::EnglishMini,
        Model::Multilingual,
        Model::MultilingualBase,
    ];

    /// The config name: `english` or `multilingual`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Model::English => "english",
            Model::Multilingual => "multilingual",
            Model::EnglishBase => "english-base",
            Model::EnglishMini => "english-mini",
            Model::MultilingualBase => "multilingual-base",
        }
    }

    /// The model for a config name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Model> {
        Model::ALL
            .into_iter()
            .find(|m| m.name().eq_ignore_ascii_case(name.trim()))
    }

    /// The Hugging Face repository.
    #[must_use]
    pub fn repo(self) -> &'static str {
        match self {
            Model::English => "BAAI/bge-small-en-v1.5",
            Model::Multilingual => "intfloat/multilingual-e5-small",
            Model::EnglishBase => "BAAI/bge-base-en-v1.5",
            Model::EnglishMini => "sentence-transformers/all-MiniLM-L6-v2",
            Model::MultilingualBase => "intfloat/multilingual-e5-base",
        }
    }

    /// The pinned repository commit.
    #[must_use]
    pub fn revision(self) -> &'static str {
        match self {
            Model::English => "5c38ec7c405ec4b44b94cc5a9bb96e735b38267a",
            Model::Multilingual => "614241f622f53c4eeff9890bdc4f31cfecc418b3",
            Model::EnglishBase => "a5beb1e3e68b9ab74eb54cfd186867f64f240e1a",
            Model::EnglishMini => "1110a243fdf4706b3f48f1d95db1a4f5529b4d41",
            Model::MultilingualBase => "d128750597153bb5987e10b1c3493a34e5a4502a",
        }
    }

    /// The files needed, pinned.
    #[must_use]
    pub fn files(self) -> &'static [ModelFile] {
        match self {
            Model::English => &[
                ModelFile {
                    name: "config.json",
                    size: 743,
                    sha256: "094f8e891b932f2000c92cfc663bac4c62069f5d8af5b5278c4306aef3084750",
                },
                ModelFile {
                    name: "tokenizer.json",
                    size: 711_396,
                    sha256: "d241a60d5e8f04cc1b2b3e9ef7a4921b27bf526d9f6050ab90f9267a1f9e5c66",
                },
                ModelFile {
                    name: "model.safetensors",
                    size: 133_466_304,
                    sha256: "3c9f31665447c8911517620762200d2245a2518d6e7208acc78cd9db317e21ad",
                },
            ],
            Model::Multilingual => &[
                ModelFile {
                    name: "config.json",
                    size: 655,
                    sha256: "69137736cab8b8903a07fe8afaafdda25aac55415a12a55d1bffa9f581abf959",
                },
                ModelFile {
                    name: "tokenizer.json",
                    size: 17_082_730,
                    sha256: "0b44a9d7b51c3c62626640cda0e2c2f70fdacdc25bbbd68038369d14ebdf4c39",
                },
                ModelFile {
                    name: "model.safetensors",
                    size: 470_641_600,
                    sha256: "1a55775f53449dac10a2bcbc312469fac40b96d53198c407081a831f81c98477",
                },
            ],
            // Pinned 2026-11-28 from Hugging Face (sizes, LFS ids, and the
            // small files hashed after download).
            Model::EnglishBase => &[
                ModelFile {
                    name: "config.json",
                    size: 777,
                    sha256: "bc00af31a4a31b74040d73370aa83b62da34c90b75eb77bfa7db039d90abd591",
                },
                ModelFile {
                    name: "tokenizer.json",
                    size: 711_396,
                    sha256: "d241a60d5e8f04cc1b2b3e9ef7a4921b27bf526d9f6050ab90f9267a1f9e5c66",
                },
                ModelFile {
                    name: "model.safetensors",
                    size: 437_955_512,
                    sha256: "c7c1988aae201f80cf91a5dbbd5866409503b89dcaba877ca6dba7dd0a5167d7",
                },
            ],
            Model::EnglishMini => &[
                ModelFile {
                    name: "config.json",
                    size: 612,
                    sha256: "953f9c0d463486b10a6871cc2fd59f223b2c70184f49815e7efbcab5d8908b41",
                },
                ModelFile {
                    name: "tokenizer.json",
                    size: 466_247,
                    sha256: "be50c3628f2bf5bb5e3a7f17b1f74611b2561a3a27eeab05e5aa30f411572037",
                },
                ModelFile {
                    name: "model.safetensors",
                    size: 90_868_376,
                    sha256: "53aa51172d142c89d9012cce15ae4d6cc0ca6895895114379cacb4fab128d9db",
                },
            ],
            Model::MultilingualBase => &[
                ModelFile {
                    name: "config.json",
                    size: 694,
                    sha256: "9dab198f24c8c0879e481cf7822005d5ecbceedbacb390ffafa594e28d31bac4",
                },
                ModelFile {
                    name: "tokenizer.json",
                    size: 17_082_660,
                    sha256: "62c24cdc13d4c9952d63718d6c9fa4c287974249e16b7ade6d5a85e7bbb75626",
                },
                ModelFile {
                    name: "model.safetensors",
                    size: 1_112_201_288,
                    sha256: "a18a44fad1d0b46ded15928144138cff1135d5cc8233bdd90be5f18822de09a7",
                },
            ],
        }
    }

    /// The name to show people: `English` or `multilingual`.
    #[must_use]
    pub fn display_name(self) -> &'static str {
        match self {
            Model::English => "English",
            Model::Multilingual => "multilingual",
            Model::EnglishBase => "English (better)",
            Model::EnglishMini => "English (fastest)",
            Model::MultilingualBase => "multilingual (better)",
        }
    }

    /// Total download size in whole MB, rounded (134 for English).
    #[must_use]
    pub fn download_mb(self) -> u64 {
        (self.download_size() + 500_000) / 1_000_000
    }

    /// Total download size in bytes.
    #[must_use]
    pub fn download_size(self) -> u64 {
        self.files().iter().map(|f| f.size).sum()
    }

    /// The embedder id: the model plus its revision, so a new revision gets
    /// fresh vectors.
    #[must_use]
    pub fn id(self) -> String {
        let short = &self.revision()[..7];
        match self {
            Model::English => format!("bge-small-en-v1.5-{short}"),
            Model::Multilingual => format!("multilingual-e5-small-{short}"),
            Model::EnglishBase => format!("bge-base-en-v1.5-{short}"),
            Model::EnglishMini => format!("all-MiniLM-L6-v2-{short}"),
            Model::MultilingualBase => format!("multilingual-e5-base-{short}"),
        }
    }

    /// How token vectors are pooled (from the model's `1_Pooling/config.json`).
    #[must_use]
    pub fn pooling(self) -> Pooling {
        match self {
            Model::English | Model::EnglishBase => Pooling::Cls,
            Model::Multilingual | Model::EnglishMini | Model::MultilingualBase => Pooling::Mean,
        }
    }

    /// Put before a search query, as the model was trained.
    #[must_use]
    pub fn query_prefix(self) -> &'static str {
        match self {
            Model::English | Model::EnglishBase => {
                "Represent this sentence for searching relevant passages: "
            }
            Model::Multilingual | Model::MultilingualBase => "query: ",
            Model::EnglishMini => "",
        }
    }

    /// Put before each passage, as the model was trained.
    #[must_use]
    pub fn passage_prefix(self) -> &'static str {
        match self {
            Model::English | Model::EnglishBase | Model::EnglishMini => "",
            Model::Multilingual | Model::MultilingualBase => "passage: ",
        }
    }

    /// Where the files live under the data folder.
    #[must_use]
    pub fn dir(self, data_dir: &Path) -> PathBuf {
        data_dir.join("models").join(self.id())
    }

    /// Whether every file is present with its pinned size. (The checksum is
    /// checked when downloading.)
    #[must_use]
    pub fn is_downloaded(self, data_dir: &Path) -> bool {
        let dir = self.dir(data_dir);
        self.files().iter().all(|f| {
            std::fs::metadata(dir.join(f.name)).is_ok_and(|m| m.is_file() && m.len() == f.size)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_ids_and_folders() {
        assert_eq!(Model::from_name(" English "), Some(Model::English));
        assert_eq!(Model::from_name("multilingual"), Some(Model::Multilingual));
        assert_eq!(Model::from_name("server"), None);
        assert_eq!(Model::English.id(), "bge-small-en-v1.5-5c38ec7");
        assert_eq!(
            Model::Multilingual.dir(Path::new("/d")),
            Path::new("/d/models/multilingual-e5-small-614241f")
        );
        assert_eq!(Model::English.download_size(), 134_178_443);
        assert_eq!(Model::English.download_mb(), 134);
        assert_eq!(Model::Multilingual.download_mb(), 488);
        // S16 R9.
        assert_eq!(Model::from_name("english-base"), Some(Model::EnglishBase));
        assert_eq!(Model::EnglishBase.download_mb(), 439);
        assert_eq!(Model::EnglishMini.download_mb(), 91);
        assert_eq!(Model::MultilingualBase.download_mb(), 1129);
        assert_eq!(Model::MultilingualBase.id(), "multilingual-e5-base-d128750");
        for m in Model::ALL {
            for f in m.files() {
                assert_eq!(f.sha256.len(), 64);
            }
        }
    }

    #[test]
    fn downloaded_means_every_file_at_its_size() {
        let dir = tempfile::tempdir().unwrap();
        let m = Model::English;
        assert!(!m.is_downloaded(dir.path()));
        let folder = m.dir(dir.path());
        std::fs::create_dir_all(&folder).unwrap();
        for f in m.files() {
            let file = std::fs::File::create(folder.join(f.name)).unwrap();
            file.set_len(f.size).unwrap();
        }
        assert!(m.is_downloaded(dir.path()));
        std::fs::File::create(folder.join("config.json"))
            .unwrap()
            .set_len(1)
            .unwrap();
        assert!(!m.is_downloaded(dir.path()));
    }
}

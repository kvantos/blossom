//! Whether the built-in language models run on a graphics card (S36 R3).

use std::path::Path;

/// `[import] graphics`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Graphics {
    /// When there is one that is likely faster than the processor.
    #[default]
    Auto,
    /// Whatever there is.
    Always,
    /// The processor only.
    Never,
}

impl Graphics {
    /// Every choice, the default first.
    pub const ALL: [Graphics; 3] = [Graphics::Auto, Graphics::Always, Graphics::Never];

    /// The config name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Graphics::Auto => "auto",
            Graphics::Always => "on",
            Graphics::Never => "off",
        }
    }

    /// The choice in `[import] graphics`; `Auto` when there is none or it
    /// names no choice.
    #[must_use]
    pub fn from_config(c: &blossom_vault::config::ImportConfig) -> Graphics {
        let name = c.graphics.as_deref().unwrap_or_default().trim();
        Graphics::ALL
            .into_iter()
            .find(|g| g.name().eq_ignore_ascii_case(name))
            .unwrap_or_default()
    }

    /// Whether to use one on this computer.
    #[must_use]
    pub fn used(self) -> bool {
        match self {
            Graphics::Auto => fast_card(),
            Graphics::Always => true,
            Graphics::Never => false,
        }
    }
}

/// Whether this computer has a graphics card of its own, or Apple Silicon.
/// What is built into other processors was 3.5 times slower than the
/// processor itself (S36).
#[must_use]
pub fn fast_card() -> bool {
    if cfg!(target_os = "macos") {
        cfg!(target_arch = "aarch64")
    } else {
        separate_card(Path::new("/sys/bus/pci/devices"))
    }
}

/// Whether the PCI devices listed in `dir` have a graphics card worth it.
fn separate_card(dir: &Path) -> bool {
    /// An AMD card, or a processor with this much memory set aside.
    const OWN_MEMORY: u64 = 4 << 30;
    let Ok(devices) = std::fs::read_dir(dir) else {
        return false;
    };
    devices.flatten().any(|d| {
        let read = |f: &str| {
            std::fs::read_to_string(d.path().join(f))
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        // Display controllers.
        if !read("class").starts_with("0x03") {
            return false;
        }
        match read("vendor").as_str() {
            // NVIDIA
            "0x10de" => true,
            // AMD
            "0x1002" => read("mem_info_vram_total")
                .parse()
                .is_ok_and(|b: u64| b >= OWN_MEMORY),
            // Intel: the one built into the processor is always here.
            "0x8086" => d.file_name() != "0000:00:02.0",
            _ => false,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_card_of_its_own_counts() {
        // S36 R3: address, class, vendor, own memory → used.
        for (at, class, vendor, memory, want) in [
            ("0000:00:02.0", "0x030000", "0x8086", "", false),
            ("0000:03:00.0", "0x030000", "0x8086", "", true),
            ("0000:01:00.0", "0x030200", "0x10de", "", true),
            ("0000:01:00.1", "0x040300", "0x10de", "", false),
            ("0000:04:00.0", "0x030000", "0x1002", "536870912", false),
            ("0000:04:00.0", "0x030000", "0x1002", "17163091968", true),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let d = dir.path().join(at);
            std::fs::create_dir(&d).unwrap();
            for (f, v) in [
                ("class", class),
                ("vendor", vendor),
                ("mem_info_vram_total", memory),
            ] {
                std::fs::write(d.join(f), format!("{v}\n")).unwrap();
            }
            assert_eq!(separate_card(dir.path()), want, "{at} {vendor} {memory}");
        }
        assert!(!separate_card(Path::new("/nowhere")));
    }

    #[test]
    fn choices_and_their_names() {
        let c = |g: &str| {
            Graphics::from_config(&blossom_vault::config::ImportConfig {
                graphics: Some(g.into()),
                ..Default::default()
            })
        };
        assert_eq!(c("off"), Graphics::Never);
        assert_eq!(c(" On "), Graphics::Always);
        assert_eq!(c("whatever"), Graphics::Auto);
        assert!(Graphics::Always.used() && !Graphics::Never.used());
    }
}

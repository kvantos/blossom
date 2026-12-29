//! Larger Chinese characters (S30 R3): Chinese, Japanese and Korean fonts
//! differ in proportion from the letters beside them, so they get a size of
//! their own. The note view sets it on its spans. iced's editor has one
//! size for all its text but takes another font for part of a line, so it
//! gets a copy of the installed font whose units per em are smaller: every
//! glyph and its advance then come out larger.

use std::ops::Range;
use std::sync::Arc;

use iced::advanced::graphics::text::cosmic_text::{Attrs, Buffer, Metrics, Shaping, fontdb};
use iced::advanced::graphics::text::{font_system, to_attributes};
use iced::{Font, font};

/// A size in percent, as Settings offers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Percent(pub u32);

impl Percent {
    /// The sizes offered.
    pub const ALL: [Percent; 8] = [
        Percent(100),
        Percent(110),
        Percent(125),
        Percent(140),
        Percent(150),
        Percent(160),
        Percent(180),
        Percent(200),
    ];
}

impl std::fmt::Display for Percent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} %", self.0)
    }
}

/// Whether `c` is a Chinese, Japanese or Korean character or one of their
/// full-width signs.
#[must_use]
pub fn is_cjk(c: char) -> bool {
    matches!(u32::from(c),
        0x1100..=0x11FF       // Hangul letters
        | 0x2E80..=0x303F     // radicals, 。、「」
        | 0x3041..=0x33FF     // kana, bopomofo, squared signs
        | 0x3400..=0x4DBF | 0x4E00..=0x9FFF
        | 0xA960..=0xA97F | 0xAC00..=0xD7FF
        | 0xF900..=0xFAFF | 0xFE30..=0xFE4F
        | 0xFF00..=0xFFEF     // ，！（ and full-width letters
        | 0x20000..=0x3FFFF)
}

/// `text` cut where Chinese begins or ends: byte ranges, and whether each
/// is Chinese.
#[must_use]
pub fn runs(text: &str) -> Vec<(Range<usize>, bool)> {
    let mut out: Vec<(Range<usize>, bool)> = Vec::new();
    for (i, c) in text.char_indices() {
        let (end, cjk) = (i + c.len_utf8(), is_cjk(c));
        match out.last_mut() {
            Some((r, k)) if *k == cjk => r.end = end,
            _ => out.push((i..end, cjk)),
        }
    }
    out
}

/// Whether `family` is one of the scaled copies.
#[must_use]
pub fn is_scaled(family: &str) -> bool {
    family.starts_with("Blossom CJK ")
}

/// The family the scaled copy of `base`'s Chinese font goes by.
fn family(base: Font, percent: u32) -> String {
    let name = match base.family {
        font::Family::Name(n) => n,
        font::Family::Serif => "serif",
        font::Family::Monospace => "monospace",
        _ => "sans",
    };
    format!("Blossom CJK {percent} {name}")
}

/// Loads the font that draws Chinese beside `base`, regular and bold,
/// scaled to `percent`, and gives the family to ask for. Slow the first
/// time (it reads the font files). `None` when no installed font has
/// Chinese characters or it can't be scaled; the size then stays.
#[must_use]
pub fn load(base: Font, percent: u32) -> Option<&'static str> {
    if percent == 100 {
        return None;
    }
    let name = family(base, percent);
    let mut system = font_system().write().ok()?;
    let system = system.raw();
    if system
        .db()
        .faces()
        .any(|f| f.families.iter().any(|(n, _)| *n == name))
    {
        return Some(crate::fonts::intern(&name));
    }
    let mut loaded = false;
    for weight in [font::Weight::Normal, font::Weight::Bold] {
        // Shaping a character says which installed face draws it.
        let attrs: Attrs<'_> = to_attributes(Font { weight, ..base });
        let mut probe = Buffer::new(system, Metrics::new(16.0, 20.0));
        probe.set_text(system, "中", &attrs, Shaping::Advanced, None);
        probe.shape_until_scroll(system, false);
        let Some(id) = probe
            .layout_runs()
            .flat_map(|r| r.glyphs.iter())
            .find(|g| g.glyph_id != 0)
            .map(|g| g.font_id)
        else {
            continue;
        };
        let Some(face) = system.db().face(id).cloned() else {
            continue;
        };
        let scaled = system
            .db()
            .with_face_data(id, |data, index| scale(data, index, percent))
            .flatten();
        let Some(data) = scaled else { continue };
        system.db_mut().push_face_info(fontdb::FaceInfo {
            source: fontdb::Source::Binary(Arc::new(data)),
            families: vec![(name.clone(), fontdb::Language::English_UnitedStates)],
            post_script_name: format!("{} {percent}", face.post_script_name),
            weight: fontdb::Weight(if weight == font::Weight::Bold {
                700
            } else {
                400
            }),
            ..face
        });
        loaded = true;
    }
    loaded.then(|| crate::fonts::intern(&name))
}

fn u16_at(data: &[u8], at: usize) -> Option<usize> {
    let b = data.get(at..at + 2)?;
    Some(usize::from(u16::from_be_bytes([b[0], b[1]])))
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    let b = data.get(at..at + 4)?;
    usize::try_from(u32::from_be_bytes([b[0], b[1], b[2], b[3]])).ok()
}

/// The font file with face `index`'s units per em divided by the scale.
fn scale(data: &[u8], index: u32, percent: u32) -> Option<Vec<u8>> {
    let start = if data.starts_with(b"ttcf") {
        u32_at(data, 12 + 4 * usize::try_from(index).ok()?)?
    } else {
        0
    };
    let tables = u16_at(data, start + 4)?;
    let head = (0..tables)
        .map(|n| start + 12 + 16 * n)
        .find(|&at| data.get(at..at + 4) == Some(b"head"))
        .and_then(|at| u32_at(data, at + 8))?;
    let units = u16_at(data, head + 18)?;
    let new = u16::try_from(units * 100 / usize::try_from(percent).ok()?).ok()?;
    if new < 16 {
        return None; // the least a font may have
    }
    let mut out = data.to_vec();
    out.get_mut(head + 18..head + 20)?
        .copy_from_slice(&new.to_be_bytes());
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::graphics::text::cosmic_text::SwashCache;

    #[test]
    fn runs_split_chinese_from_the_rest() {
        assert_eq!(
            runs("ab中文，c"),
            [(0..2, false), (2..11, true), (11..12, false)]
        );
        assert_eq!(runs("").len(), 0);
        assert!(is_cjk('。') && is_cjk('か') && is_cjk('한'));
        assert!(!is_cjk('ж') && !is_cjk('é') && !is_cjk('“'));
    }

    /// Advance and drawn height of 国 in `font`.
    fn drawn(font: Font) -> (f32, u32) {
        let mut system = font_system().write().unwrap();
        let system = system.raw();
        let mut b = Buffer::new(system, Metrics::new(40.0, 60.0));
        b.set_text(system, "国", &to_attributes(font), Shaping::Advanced, None);
        b.shape_until_scroll(system, false);
        let run = b.layout_runs().next().unwrap();
        let g = &run.glyphs[0];
        let key = g.physical((0.0, 0.0), 1.0).cache_key;
        let image = SwashCache::new().get_image_uncached(system, key).unwrap();
        (g.w, image.placement.height)
    }

    #[test]
    fn the_scaled_font_draws_larger() {
        // S30 R3. Skipped where no installed font has Chinese (CI).
        let base = Font::MONOSPACE;
        let Some(name) = load(base, 150) else { return };
        let (w, h) = drawn(base);
        let (w2, h2) = drawn(Font {
            family: font::Family::Name(name),
            ..base
        });
        println!("{w}x{h} -> {w2}x{h2}");
        assert!((w2 / w - 1.5).abs() < 0.01, "advance {w} -> {w2}");
        #[allow(clippy::cast_precision_loss)]
        let ratio = h2 as f32 / h as f32;
        assert!((ratio - 1.5).abs() < 0.08, "height {h} -> {h2}");
        // Asking again finds it.
        assert_eq!(load(base, 150), Some(name));
    }
}

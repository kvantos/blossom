//! The text of an old Word document (`.doc`, Word 97 to 2003), read here
//! with no outside program (S25 R7). A `.doc` is a compound file (read by
//! `cfb`). Its `WordDocument` stream starts with the FIB, which says where
//! the piece table is in the table stream (`0Table` or `1Table`). The
//! piece table lists where each run of the main text is stored, as
//! Windows-1252 bytes or UTF-16. Only the words are kept: field codes,
//! pictures and other marks go. Word 95 and older files, and encrypted
//! ones, aren't read here; [`Problem`] says which.
//!
//! The layout is from Microsoft's \[MS-DOC\] specification.

use std::io::{Cursor, Read as _};

use crate::document::{Extracted, MAX_TEXT, Problem, from_text};

/// `wIdent`, the first two bytes of a Word document's FIB.
const W_IDENT: u16 = 0xA5EC;
/// The first `nFib` of Word 97; older files are laid out otherwise.
const WORD_97: u16 = 0x00C1;
/// At most this many bytes are read from one stream.
const MAX_STREAM: u64 = 128 * 1024 * 1024;
/// `fcClx` is the 34th of the FIB's offset and length pairs.
const CLX_PAIR: usize = 33;
/// `ccpText` is the 4th of the FIB's 32-bit counts.
const CCP_TEXT: usize = 3;

/// The text and title of the `.doc` file `bytes`.
#[must_use]
pub fn read(bytes: &[u8]) -> Extracted {
    match text(bytes) {
        Ok(text) => from_text(&text),
        Err(problem) => Extracted {
            problem: Some(problem),
            ..Extracted::default()
        },
    }
}

/// The main text, with Word's marks turned into line breaks or dropped.
fn text(bytes: &[u8]) -> Result<String, Problem> {
    let mut file = cfb::CompoundFile::open(Cursor::new(bytes)).map_err(|_| Problem::Broken)?;
    let word = stream(&mut file, "/WordDocument")?;
    let fib = Fib::read(&word)?;
    let table = stream(&mut file, if fib.table_1 { "/1Table" } else { "/0Table" })?;
    let clx = table
        .get(fib.clx.0..fib.clx.0.saturating_add(fib.clx.1))
        .ok_or(Problem::Broken)?;
    let pieces = pieces(clx)?;
    let mut raw = String::new();
    for p in pieces {
        // Only the main text: footnotes, headers and the rest follow it.
        if p.start >= fib.text_len {
            break;
        }
        let count = ((p.end.min(fib.text_len) - p.start) as usize).min(MAX_TEXT);
        let (at, width) = if p.compressed {
            (p.offset / 2, 1)
        } else {
            (p.offset, 2)
        };
        let Some(run) = at
            .checked_add(count * width)
            .and_then(|end| word.get(at..end))
        else {
            continue;
        };
        if p.compressed {
            raw.extend(run.iter().map(|&b| windows_1252(b)));
        } else {
            let units = run
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c));
            raw.extend(char::decode_utf16(units).map(|c| c.unwrap_or('\u{FFFD}')));
        }
        if raw.len() > MAX_TEXT {
            let mut end = MAX_TEXT;
            while !raw.is_char_boundary(end) {
                end -= 1;
            }
            raw.truncate(end);
            break;
        }
    }
    Ok(clean(&raw))
}

/// Reads the stream at `path`, at most [`MAX_STREAM`] bytes.
fn stream(file: &mut cfb::CompoundFile<Cursor<&[u8]>>, path: &str) -> Result<Vec<u8>, Problem> {
    let s = file.open_stream(path).map_err(|_| Problem::Broken)?;
    let mut out = Vec::new();
    s.take(MAX_STREAM)
        .read_to_end(&mut out)
        .map_err(|_| Problem::Broken)?;
    Ok(out)
}

/// What the text needs from the FIB.
struct Fib {
    /// The table stream is `1Table`, not `0Table`.
    table_1: bool,
    /// Where the piece table is in it, and how long.
    clx: (usize, usize),
    /// How many characters the main text has.
    text_len: u32,
}

impl Fib {
    fn read(word: &[u8]) -> Result<Fib, Problem> {
        let u16_at = |at: usize| {
            word.get(at..at + 2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .ok_or(Problem::Broken)
        };
        let u32_at = |at: usize| {
            word.get(at..at + 4)
                .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .ok_or(Problem::Broken)
        };
        if u16_at(0)? != W_IDENT {
            return Err(Problem::Broken);
        }
        if u16_at(2)? < WORD_97 {
            // Word 6 or 95: another layout.
            return Err(Problem::Broken);
        }
        let flags = u16_at(0x0A)?;
        if flags & 0x0100 != 0 {
            return Err(Problem::Locked);
        }
        // FibBase (32 bytes), then three arrays, each after its count.
        let shorts = usize::from(u16_at(32)?);
        let lw = 32 + 2 + shorts * 2;
        let longs = usize::from(u16_at(lw)?);
        let pairs = lw + 2 + longs * 4;
        let count = usize::from(u16_at(pairs)?);
        if longs <= CCP_TEXT || count <= CLX_PAIR {
            return Err(Problem::Broken);
        }
        let text_len = u32_at(lw + 2 + CCP_TEXT * 4)?;
        let clx = pairs + 2 + CLX_PAIR * 8;
        Ok(Fib {
            table_1: flags & 0x0200 != 0,
            clx: (u32_at(clx)? as usize, u32_at(clx + 4)? as usize),
            text_len,
        })
    }
}

/// One run of text: characters `start..end`, stored at byte `offset`.
#[derive(Debug, PartialEq, Eq)]
struct Piece {
    start: u32,
    end: u32,
    offset: usize,
    compressed: bool,
}

/// The pieces in a `Clx`: formatting runs (`Prc`, skipped), then the
/// piece table (`Pcdt`): the characters where pieces start, and a
/// descriptor for each.
fn pieces(clx: &[u8]) -> Result<Vec<Piece>, Problem> {
    let mut at = 0;
    while clx.get(at) == Some(&0x01) {
        let len = clx
            .get(at + 1..at + 3)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .ok_or(Problem::Broken)?;
        at += 3 + usize::try_from(len).map_err(|_| Problem::Broken)?;
    }
    if clx.get(at) != Some(&0x02) {
        return Err(Problem::Broken);
    }
    let len = clx
        .get(at + 1..at + 5)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
        .ok_or(Problem::Broken)?;
    let plc = clx.get(at + 5..at + 5 + len).ok_or(Problem::Broken)?;
    // n + 1 positions of 4 bytes and n descriptors of 8.
    if plc.len() < 4 || (plc.len() - 4) % 12 != 0 {
        return Err(Problem::Broken);
    }
    let n = (plc.len() - 4) / 12;
    let u32_at = |i: usize| u32::from_le_bytes([plc[i], plc[i + 1], plc[i + 2], plc[i + 3]]);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let (start, end) = (u32_at(i * 4), u32_at(i * 4 + 4));
        if end <= start {
            continue;
        }
        let fc = u32_at((n + 1) * 4 + i * 8 + 2);
        out.push(Piece {
            start,
            end,
            offset: (fc & 0x3FFF_FFFF) as usize,
            compressed: fc & 0x4000_0000 != 0,
        });
    }
    out.sort_by_key(|p| p.start);
    Ok(out)
}

/// A Windows-1252 byte as a character (Word's 8-bit text).
fn windows_1252(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž',
        '\u{8F}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}',
        'ž', 'Ÿ',
    ];
    match b {
        0x80..=0x9F => HIGH[usize::from(b - 0x80)],
        _ => char::from(b),
    }
}

/// Word's text as plain lines: paragraph, line, page and cell marks become
/// line breaks; a field keeps what it shows, not its code (`HYPERLINK …`);
/// pictures, notes' marks and other control characters go.
fn clean(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    // For each open field: whether its code has ended (its result shows).
    let mut fields: Vec<bool> = Vec::new();
    let mut cell_ended = false;
    for c in raw.chars() {
        let after_cell = std::mem::replace(&mut cell_ended, c == '\u{07}');
        match c {
            '\u{13}' => {
                fields.push(false);
                continue;
            }
            '\u{14}' => {
                if let Some(f) = fields.last_mut() {
                    *f = true;
                }
                continue;
            }
            '\u{15}' => {
                fields.pop();
                continue;
            }
            _ => {}
        }
        if fields.iter().any(|shows| !shows) {
            continue;
        }
        match c {
            '\r' | '\u{0B}' | '\u{0C}' | '\u{0E}' => out.push('\n'),
            // The end of a table cell; right after one, of its row.
            '\u{07}' if after_cell => {
                out.push('\n');
                cell_ended = false;
            }
            '\u{07}' | '\t' => out.push('\t'),
            '\u{1E}' => out.push('-'),
            '\u{A0}' => out.push(' '),
            '\u{1F}' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    // A table row: its cells' tabs, then the row's own, as one line.
    out.split('\n')
        .map(|l| {
            let cells: Vec<&str> = l
                .split('\t')
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .collect();
            cells.join(" | ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
#[allow(clippy::cast_possible_truncation)]
pub(crate) mod tests {
    use super::*;

    /// A minimal Word 97 `.doc` holding `pieces`: each a run of text,
    /// stored as 8-bit (`true`) or UTF-16.
    pub(crate) fn word_doc(pieces: &[(&str, bool)]) -> Vec<u8> {
        word_doc_with(pieces, 0)
    }

    pub(crate) fn word_doc_with(pieces: &[(&str, bool)], extra_flags: u16) -> Vec<u8> {
        // The FIB: FibBase, 14 shorts, 22 longs, 93 pairs (Word 97's).
        let (shorts, longs, pairs) = (14usize, 22usize, 93usize);
        let fib_len = 32 + 2 + shorts * 2 + 2 + longs * 4 + 2 + pairs * 8;
        let mut word = vec![0u8; fib_len];
        word[0..2].copy_from_slice(&W_IDENT.to_le_bytes());
        word[2..4].copy_from_slice(&0x00C1u16.to_le_bytes());
        word[0x0A..0x0C].copy_from_slice(&(0x0200 | extra_flags).to_le_bytes());
        word[32..34].copy_from_slice(&(shorts as u16).to_le_bytes());
        let lw = 32 + 2 + shorts * 2;
        word[lw..lw + 2].copy_from_slice(&(longs as u16).to_le_bytes());
        let pairs_at = lw + 2 + longs * 4;
        word[pairs_at..pairs_at + 2].copy_from_slice(&(pairs as u16).to_le_bytes());
        // The text, then the piece table.
        let mut cps = vec![0u32];
        let mut fcs = Vec::new();
        for (text, eight_bit) in pieces {
            let at = word.len() as u32;
            let n = if *eight_bit {
                let bytes: Vec<u8> = text.chars().map(|c| c as u8).collect();
                word.extend(&bytes);
                fcs.push((at * 2) | 0x4000_0000);
                bytes.len()
            } else {
                let units: Vec<u16> = text.encode_utf16().collect();
                for u in &units {
                    word.extend(u.to_le_bytes());
                }
                fcs.push(at);
                units.len()
            };
            cps.push(cps.last().unwrap() + n as u32);
        }
        let total = *cps.last().unwrap();
        word[lw + 2 + CCP_TEXT * 4..lw + 2 + CCP_TEXT * 4 + 4]
            .copy_from_slice(&total.to_le_bytes());
        let mut plc = Vec::new();
        for cp in &cps {
            plc.extend(cp.to_le_bytes());
        }
        for fc in &fcs {
            plc.extend([0, 0]);
            plc.extend(fc.to_le_bytes());
            plc.extend([0, 0]);
        }
        let mut table = vec![0x01, 2, 0, 0xAA, 0xBB, 0x02];
        table.extend((plc.len() as u32).to_le_bytes());
        table.extend(&plc);
        let clx = pairs_at + 2 + CLX_PAIR * 8;
        word[clx..clx + 4].copy_from_slice(&0u32.to_le_bytes());
        word[clx + 4..clx + 8].copy_from_slice(&(table.len() as u32).to_le_bytes());
        let mut out = Cursor::new(Vec::new());
        {
            let mut cf = cfb::CompoundFile::create(&mut out).unwrap();
            std::io::Write::write_all(&mut cf.create_stream("/WordDocument").unwrap(), &word)
                .unwrap();
            std::io::Write::write_all(&mut cf.create_stream("/1Table").unwrap(), &table).unwrap();
            cf.flush().unwrap();
        }
        out.into_inner()
    }

    #[test]
    fn a_word_97_document() {
        // S25 R7: 8-bit and UTF-16 pieces, paragraphs, a field, a table.
        let bytes = word_doc(&[
            (
                "Seed order\r\u{93}Beans\u{94} and peas \x13 HYPERLINK \"x\" \x14here\x15.\r",
                true,
            ),
            (
                "Привет, Анна\x0bновая строка\rItem\x07Price\x07\x07Beans\x07€2\x07\x07",
                false,
            ),
        ]);
        let d = read(&bytes);
        assert_eq!(d.problem, None);
        assert_eq!(d.title.as_deref(), Some("Seed order"));
        assert_eq!(
            d.text,
            "Seed order\n“Beans” and peas here.\nПривет, Анна\nновая строка\nItem | Price\nBeans | €2"
        );
    }

    #[test]
    fn only_the_main_text() {
        // A footnote's text follows the main text in the same stream.
        let mut bytes = word_doc(&[("Body\r", true)]);
        let d = read(&bytes);
        assert_eq!(d.text, "Body");
        // Broken, locked, and not Word at all.
        bytes.truncate(bytes.len() / 2);
        assert_eq!(read(&bytes).problem, Some(Problem::Broken));
        let locked = word_doc_with(&[("Secret\r", true)], 0x0100);
        assert_eq!(read(&locked).problem, Some(Problem::Locked));
        assert_eq!(read(b"plain text").problem, Some(Problem::Broken));
        assert_eq!(read(b"").problem, Some(Problem::Broken));
    }

    /// Real files, when `BLOSSOM_DOC_SAMPLES` names a folder of them:
    /// each is read without a panic, and what it gives is printed.
    #[test]
    fn real_word_files() {
        let Some(dir) = std::env::var_os("BLOSSOM_DOC_SAMPLES") else {
            return;
        };
        let mut names: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        names.sort();
        for path in names {
            let d = read(&std::fs::read(&path).unwrap());
            let start: String = d.text.chars().take(160).collect();
            println!(
                "{}: {:?} {:?} {} chars\n  {start:?}",
                path.display(),
                d.problem,
                d.title,
                d.text.chars().count()
            );
        }
    }

    #[test]
    fn nested_fields_keep_what_they_show() {
        assert_eq!(
            clean("a \u{13}IF \u{13}PAGE\u{14}1\u{15} x\u{14}shown\u{15} b\u{1}\u{8}"),
            "a shown b"
        );
        assert_eq!(clean("\u{13}code only\u{15}after"), "after");
    }
}

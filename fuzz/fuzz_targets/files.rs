//! blossom-import's file readers on any input (S20 R16, S25 R7): the DOCX,
//! ODT, PDF and DOC text readers and the scan decoders never panic, and
//! every picture they give has `width × height` pixels.
//!
//! Input layout: one byte that picks the reader, then the file.
#![no_main]

use blossom_import::document;
use blossom_import::scan::{self, Picture, Scan};
use libfuzzer_sys::fuzz_target;

fn check(p: &Picture) {
    assert_eq!(p.grey.len() as u64, u64::from(p.width) * u64::from(p.height));
    assert!(u64::from(p.width) * u64::from(p.height) <= scan::MAX_PIXELS);
    if let Some(small) = p.at_most(64) {
        assert!(small.width.max(small.height) <= 64);
        assert_eq!(small.grey.len() as u64, u64::from(small.width) * u64::from(small.height));
    }
}

fuzz_target!(|data: &[u8]| {
    let Some((&pick, file)) = data.split_first() else {
        return;
    };
    match pick % 5 {
        0 => {
            let d = document::extract("docx", file);
            assert!(d.text.len() <= document::MAX_TEXT + 4);
        }
        1 => {
            let d = document::extract("odt", file);
            assert!(d.text.len() <= document::MAX_TEXT + 4);
        }
        2 => {
            let d = document::extract("pdf", file);
            assert!(d.pages_without_text.len() <= document::MAX_PAGES);
            if let Some(s) = Scan::open(file) {
                for n in d.pages_without_text.iter().take(3) {
                    if let Some(p) = s.page(*n) {
                        check(&p);
                    }
                }
            }
        }
        3 => {
            if let Some(p) = scan::picture(file) {
                check(&p);
            }
        }
        _ => {
            let d = document::extract("doc", file);
            assert!(d.text.len() <= document::MAX_TEXT + 4);
        }
    }
});

//! blossom-import on any input (S20 R16): reading bytes as an email and
//! converting text as HTML never panic, and the Org they give never starts
//! a heading.
#![no_main]

use blossom_import::{email, html};
use libfuzzer_sys::fuzz_target;

fn no_headings(org: &str) {
    for line in org.lines() {
        assert!(!html::makes_heading(line), "{line:?}");
    }
}

fuzz_target!(|data: &[u8]| {
    if let Some(e) = email::read(data) {
        no_headings(&e.body);
        assert!(!e.subject.contains('\n'));
    }
    let text = String::from_utf8_lossy(data);
    no_headings(&html::to_org(&text));
    no_headings(&email::plain(&text));
});

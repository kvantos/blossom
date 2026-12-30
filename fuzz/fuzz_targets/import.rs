//! blossom-import on any input (S20 R16): reading bytes as an email and
//! converting text as HTML never panic, and the Org they give never starts
//! a heading. Bold, italic and code change the markers and spaces only,
//! never the words (R1a).
#![no_main]

use blossom_import::{email, html};
use libfuzzer_sys::fuzz_target;

fn no_headings(org: &str) {
    for line in org.lines() {
        assert!(!html::makes_heading(line), "{line:?}");
    }
}

/// The words of `html` as Org, without spaces and markers.
fn words(html: &str) -> String {
    html::to_org(html).replace(|c: char| c.is_whitespace() || "*/~".contains(c), "")
}

fuzz_target!(|data: &[u8]| {
    if let Some(e) = email::read(data) {
        no_headings(&e.body);
        assert!(!e.subject.contains('\n'));
    }
    let text = String::from_utf8_lossy(data);
    no_headings(&html::to_org(&text));
    // `<u>` is a tag the converter ignores. (In quotes it would be text.)
    if !text.contains(['"', '\'']) {
        let mut bare = text.to_string();
        for tag in ["b", "i", "code"] {
            bare = bare
                .replace(&format!("<{tag}>"), "<u>")
                .replace(&format!("</{tag}>"), "</u>");
        }
        assert_eq!(words(&text), words(&bare));
    }
    no_headings(&email::plain(&text));
});

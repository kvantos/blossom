//! Emails (`.eml`, as Outlook's "Save as" and other mail programs write
//! them) read into their parts (S20 R1).

use chrono::{FixedOffset, Local, NaiveDateTime, TimeZone};
use mail_parser::{AddressList, MessageParser, PartKind};

use crate::{Attachment, emphasis, html};

/// What an email holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Email {
    /// The subject, on one line; `(no subject)` without one.
    pub subject: String,
    /// The senders, `Name <address>`, comma separated.
    pub from: String,
    /// The recipients, the same way.
    pub to: String,
    /// When it was sent, in local time.
    pub date: Option<NaiveDateTime>,
    /// Its `Message-ID`, without the angle brackets.
    pub message_id: Option<String>,
    /// The body as Org text (from the HTML part when there is one).
    pub body: String,
    /// Files attached to it; a forwarded email is one, as `.eml`.
    pub attachments: Vec<Attachment>,
}

/// Reads `bytes` as an email; `None` when it isn't one.
#[must_use]
pub fn read(bytes: &[u8]) -> Option<Email> {
    let m = MessageParser::default().parse(bytes)?;
    // Something with no headers at all isn't an email.
    if m.subject().is_none() && m.from().is_none() && m.date().is_none() {
        return None;
    }
    let subject = m
        .subject()
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "(no subject)".to_string());
    let date = m.date().and_then(|d| {
        let secs = i32::from(d.tz_hour) * 3600 + i32::from(d.tz_minute) * 60;
        let offset = if d.tz_before_gmt {
            FixedOffset::west_opt(secs)
        } else {
            FixedOffset::east_opt(secs)
        }?;
        let naive = chrono::NaiveDate::from_ymd_opt(
            i32::from(d.year),
            u32::from(d.month),
            u32::from(d.day),
        )?
        .and_hms_opt(u32::from(d.hour), u32::from(d.minute), u32::from(d.second))?;
        let sent = offset.from_local_datetime(&naive).single()?;
        Some(sent.with_timezone(&Local).naive_local())
    });
    let body = match m.body_html(0) {
        Some(h) => html::to_org(&h),
        None => m.body_text(0).map_or_else(String::new, |t| plain(&t)),
    };
    let mut attachments = Vec::new();
    for part in m.attachments() {
        // Pictures in the body (logos, signatures) aren't attachments.
        if part.is_inline() && part.content_id().is_some() {
            continue;
        }
        // A forwarded email is kept as `.eml`, named by its subject.
        let name = if let PartKind::Message(inner) = part.kind() {
            let subject = inner
                .subject()
                .map_or_else(|| "forwarded".to_string(), str::to_string);
            format!("{subject}.eml")
        } else {
            part.attachment_name()
                .map_or_else(|| "attachment".to_string(), str::to_string)
        };
        attachments.push(Attachment {
            name,
            bytes: part.decoded().into_owned(),
        });
    }
    Some(Email {
        subject,
        from: people(m.from()),
        to: people(m.to()),
        date,
        message_id: m.message_id().map(str::to_string),
        body,
        attachments,
    })
}

/// `Name <address>, …`.
fn people(list: Option<AddressList<'_>>) -> String {
    let Some(list) = list else {
        return String::new();
    };
    list.mailboxes()
        .map(|b| match (b.name(), b.address()) {
            (Some(n), Some(a)) => format!("{n} <{a}>"),
            (Some(n), None) => n.to_string(),
            (None, Some(a)) => a.to_string(),
            (None, None) => String::new(),
        })
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

/// A plain text body as Org text: no line starts a heading, and runs of
/// blank lines become one.
#[must_use]
pub fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut blank = 0;
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            blank += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        blank = 0;
        let label = emphasis::label_line(line);
        let line = label.as_deref().unwrap_or(line);
        if html::makes_heading(line) {
            out.push(' ');
        }
        out.push_str(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUTLOOK: &[u8] = b"From: =?utf-8?B?0JDQvdC90LA=?= <anna@example.com>\r\n\
To: Sergio <sergio@example.com>, team@example.com\r\n\
Subject: Re: Q3 contract\r\n renewal\r\n\
Date: Fri, 27 Nov 2026 14:02:00 +0000\r\n\
Message-ID: <CA+abc123@mail.example.com>\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"b1\"\r\n\
\r\n\
--b1\r\n\
Content-Type: multipart/alternative; boundary=\"b2\"\r\n\
\r\n\
--b2\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
Hi Sergio, the revised contract is attached.\r\n\
--b2\r\n\
Content-Type: text/html; charset=utf-8\r\n\
\r\n\
<html><body><p>Hi Sergio,</p><p>the <b>revised</b> contract is attached.</p>\
<img src=\"cid:logo\"></body></html>\r\n\
--b2--\r\n\
--b1\r\n\
Content-Type: image/png\r\n\
Content-Disposition: inline\r\n\
Content-ID: <logo>\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
iVBORw0KGgo=\r\n\
--b1\r\n\
Content-Type: application/pdf; name=\"contract-v2.pdf\"\r\n\
Content-Disposition: attachment; filename=\"contract-v2.pdf\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
JVBERi0xLjQK\r\n\
--b1--\r\n";

    #[test]
    fn an_outlook_email() {
        // S20 R1.
        let e = read(OUTLOOK).unwrap();
        assert_eq!(e.subject, "Re: Q3 contract renewal");
        assert_eq!(e.from, "Анна <anna@example.com>");
        assert_eq!(e.to, "Sergio <sergio@example.com>, team@example.com");
        assert_eq!(e.message_id.as_deref(), Some("CA+abc123@mail.example.com"));
        let sent = Local
            .from_utc_datetime(
                &chrono::NaiveDate::from_ymd_opt(2026, 11, 27)
                    .unwrap()
                    .and_hms_opt(14, 2, 0)
                    .unwrap(),
            )
            .naive_local();
        assert_eq!(e.date, Some(sent));
        assert_eq!(e.body, "Hi Sergio,\n\nthe *revised* contract is attached.");
        // The logo in the body isn't an attachment; the PDF is.
        assert_eq!(e.attachments.len(), 1);
        assert_eq!(e.attachments[0].name, "contract-v2.pdf");
        assert_eq!(e.attachments[0].bytes, b"%PDF-1.4\n");
    }

    #[test]
    fn gmail_labels_in_plain_text() {
        // S20 R1a.
        assert_eq!(
            plain("*From: *Sergey <s@x.org>\n> *Sent:*Monday\n*To:* Anna\n*Cc: *"),
            "*From:* Sergey <s@x.org>\n> *Sent:* Monday\n*To:* Anna\n*Cc:*"
        );
        // Anything else stays as it was written.
        for same in [
            "2 * 3: *x",
            "*bold* text",
            "*a *b",
            " * one: *two",
            "*x",
            "a *b: *c",
        ] {
            assert_eq!(plain(same), same);
        }
    }

    #[test]
    fn plain_text_and_not_an_email() {
        let e = read(b"Subject: x\r\n\r\n* one\r\ntwo\r\n").unwrap();
        assert_eq!(e.body, " * one\ntwo");
        assert_eq!(plain("* a\n\n\n*b*\n  \nc  \n"), " * a\n\n*b*\n\nc");
        assert_eq!(e.from, "");
        assert_eq!(read(b"%PDF-1.4 just some bytes"), None);
        assert_eq!(read(b""), None);
    }
}

//! Asking a language model: one request to an OpenAI-compatible
//! `chat/completions`, read as it is written. The built-in models answer
//! through the same interface (`llama.rs`, S36).

use std::io::{BufRead, BufReader};
use std::time::Duration;

use serde_json::{Value, json};

use crate::{SemanticError, ServerSettings};

/// What to ask.
#[derive(Clone, Copy, Debug)]
pub struct Request<'a> {
    /// How the model is to behave.
    pub system: &'a str,
    /// The text and the question.
    pub user: &'a str,
    /// The only form the answer can take (llama.cpp's GBNF); used by the
    /// built-in models, other servers are only asked for it.
    pub grammar: &'a str,
    /// At most this many tokens are written.
    pub most: usize,
}

/// Something that answers.
pub trait Chat {
    /// The answer to `request`. `written` gets all of it so far, each time
    /// more comes; `stop` is asked in between.
    ///
    /// # Errors
    ///
    /// When it can't be asked, fails, or `stop` says so.
    fn chat(
        &self,
        request: &Request<'_>,
        written: &mut dyn FnMut(&str),
        stop: &dyn Fn() -> bool,
    ) -> Result<String, SemanticError>;
}

impl Chat for ServerSettings {
    fn chat(
        &self,
        request: &Request<'_>,
        written: &mut dyn FnMut(&str),
        stop: &dyn Fn() -> bool,
    ) -> Result<String, SemanticError> {
        ask(self, false, request, written, stop)
    }
}

/// Posts `request` to `to`; `ours` for the llama.cpp Blossom started, which
/// takes more than the common fields.
pub(crate) fn ask(
    to: &ServerSettings,
    ours: bool,
    request: &Request<'_>,
    written: &mut dyn FnMut(&str),
    stop: &dyn Fn() -> bool,
) -> Result<String, SemanticError> {
    let base = to.url.trim().trim_end_matches('/');
    let endpoint = if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    };
    let fail = |what: String| {
        SemanticError::Embed(if ours {
            format!("the built-in model: {what}")
        } else {
            format!("{endpoint}: {what}")
        })
    };
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_mins(10)))
        .http_status_as_error(false)
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let mut body = json!({
        "model": to.model,
        "messages": [
            { "role": "system", "content": request.system },
            { "role": "user", "content": request.user },
        ],
        // Always the likeliest word: the same text, the same answer.
        "temperature": 0,
        "max_tokens": request.most,
        "stream": true,
    });
    if ours && let Some(b) = body.as_object_mut() {
        b.insert("grammar".into(), json!(request.grammar));
        // Lines while it still reads, so `stop` is asked then too.
        b.insert("return_progress".into(), json!(true));
    }
    let mut post = agent
        .post(&endpoint)
        .header("Content-Type", "application/json");
    if let Some(key) = &to.api_key {
        post = post.header("Authorization", &format!("Bearer {key}"));
    }
    let mut resp = post.send_json(&body).map_err(|e| fail(e.to_string()))?;
    let status = resp.status();
    if !status.is_success() {
        let why = resp.body_mut().read_to_string().unwrap_or_default();
        return Err(fail(format!(
            "{status}: {}",
            why.chars().take(300).collect::<String>()
        )));
    }
    let mut answer = String::new();
    let mut whole = String::new();
    for line in BufReader::new(resp.into_body().into_reader()).lines() {
        if stop() {
            return Err(fail("stopped".into()));
        }
        let line = line.map_err(|e| fail(e.to_string()))?;
        let Some(data) = line.strip_prefix("data:") else {
            // A server that doesn't stream answers in one piece.
            whole.push_str(&line);
            continue;
        };
        let data = data.trim();
        if data == "[DONE]" {
            break;
        }
        let v: Value = serde_json::from_str(data).map_err(|e| fail(e.to_string()))?;
        if let Some(e) = v.pointer("/error/message").and_then(Value::as_str) {
            return Err(fail(e.to_string()));
        }
        if let Some(t) = v
            .pointer("/choices/0/delta/content")
            .and_then(Value::as_str)
        {
            answer.push_str(t);
            written(&answer);
        }
    }
    if answer.is_empty() && !whole.trim().is_empty() {
        let v: Value = serde_json::from_str(&whole).map_err(|e| fail(e.to_string()))?;
        answer = v
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .ok_or_else(|| fail("unexpected answer".into()))?
            .to_string();
        written(&answer);
    }
    // A model may think aloud first.
    Ok(match answer.rfind("</think>") {
        Some(at) => answer[at + "</think>".len()..].to_string(),
        None => answer,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    use super::*;

    /// A server that answers one request with `reply`; gives its address
    /// and the request it got.
    pub(crate) fn one_answer(kind: &str, reply: String) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let (tx, rx) = mpsc::channel();
        let kind = kind.to_string();
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut got = Vec::new();
            let mut buf = [0; 4096];
            loop {
                let n = s.read(&mut buf).unwrap();
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got).to_string();
                let Some(at) = text.find("\r\n\r\n") else {
                    continue;
                };
                let length: usize = text
                    .to_lowercase()
                    .split("content-length: ")
                    .nth(1)
                    .and_then(|l| l.split("\r\n").next()?.parse().ok())
                    .unwrap_or(0);
                if got.len() >= at + 4 + length || n == 0 {
                    tx.send(text).unwrap();
                    break;
                }
            }
            write!(
                s,
                "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{reply}",
                reply.len()
            )
            .unwrap();
        });
        (url, rx)
    }

    const REQUEST: Request<'_> = Request {
        system: "s",
        user: "u",
        grammar: "root ::= \"x\"",
        most: 5,
    };

    fn to(url: String) -> ServerSettings {
        ServerSettings {
            url,
            model: "m".into(),
            api_key: Some("k".into()),
        }
    }

    #[test]
    fn an_answer_comes_as_it_is_written() {
        let reply = "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":null}}]}\n\n\
                     data: {\"choices\":[{\"delta\":{\"content\":\"One \"}}]}\n\n\
                     data: {\"choices\":[{\"delta\":{\"content\":\"two\"}}]}\n\ndata: [DONE]\n\n";
        let (url, got) = one_answer("text/event-stream", reply.into());
        let mut seen = Vec::new();
        let a = to(url).chat(&REQUEST, &mut |t| seen.push(t.to_string()), &|| false);
        assert_eq!(a.unwrap(), "One two");
        assert_eq!(seen, ["One ", "One two"]);
        let got = got.recv().unwrap();
        assert!(got.to_lowercase().contains("authorization: bearer k"));
        // Only our own llama.cpp knows grammars.
        assert!(!got.contains("grammar"), "{got}");
    }

    #[test]
    fn a_server_that_does_not_stream_and_a_stop() {
        let whole = r#"{"choices":[{"message":{"content":"<think>hm</think>Yes"}}]}"#;
        let (url, _got) = one_answer("application/json", whole.into());
        let a = to(url).chat(&REQUEST, &mut |_| {}, &|| false);
        assert_eq!(a.unwrap(), "Yes");
        let (url, _got) = one_answer("text/event-stream", "data: [DONE]\n\n".into());
        let e = to(url).chat(&REQUEST, &mut |_| {}, &|| true).unwrap_err();
        assert!(e.to_string().contains("stopped"), "{e}");
    }
}

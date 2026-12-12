//! The assistant's AI server (File › Options › AI): one chat completion, as any server with the
//! OpenAI chat API answers it (Ollama, LM Studio, or a hosted one), asked on a thread of its own.
//! What's asked, and what's made of the answer, is `mailcraft_model::ai`'s.
//!
//! The server is wherever the user said, this computer and its network included. Its key, when
//! it has one, is kept in the system keychain (never MailCraft's files) and sent only over HTTPS,
//! or to a server on this computer or its network. Answers are hostile input: their size is
//! capped, and only the text of the first choice is taken.

use std::time::Duration;

use mailcraft_model::AccountConfig;
use mailcraft_model::ai::{AiChat, AiServer};
use serde_json::{Value, json};

use crate::http::{self, Request, Url};

/// The keychain entry the key is kept under: an "account" of its own, never one of the user's.
pub const KEY_ACCOUNT: &str = "mailcraft-ai";
pub const KEY_SECRET: &str = "key";
/// The longest an answer may take between its bytes: a model on this computer may think for
/// minutes before it writes.
const WAIT: Duration = Duration::from_secs(300);
/// The largest answer read.
const MAX_ANSWER: usize = 4 << 20;
/// Tokens a model may spend thinking, over what its answer may take.
const THINKING_ROOM: u32 = 2048;

/// The "account" the key is kept for in the keychain.
pub fn key_account() -> AccountConfig {
    AccountConfig { id: KEY_ACCOUNT.into(), name: "AI server".into(), ..Default::default() }
}

/// Ask the server; its answer's text, or why there is none (in words for the user).
pub fn chat(server: &AiServer, key: Option<&str>, chat: &AiChat) -> Result<String, String> {
    if !server.is_set() {
        return Err("no AI server is set up".into());
    }
    let address = server.chat_url();
    let url = Url::parse(&address).map_err(|_| format!("{} isn't an address MailCraft can use", server.url.trim()))?;
    let key = key.map(str::trim).filter(|k| !k.is_empty());
    if key.is_some() && !url.https && !server.is_local() {
        return Err("the AI server's key is only sent over HTTPS to a server elsewhere than this computer's network".into());
    }
    // A model that thinks first spends its room on that: one on this computer or its network
    // is asked not to (Ollama's `reasoning_effort: "none"`), and every one is given room for it
    // over the answer's.
    let mut quiet = server.is_local();
    for _ in 0..2 {
        let mut body = json!({
            "model": server.model.trim(),
            "messages": [{"role": "system", "content": chat.system}, {"role": "user", "content": chat.user}],
            "max_tokens": chat.max_tokens.saturating_add(THINKING_ROOM),
            "temperature": 0.2,
            "stream": false,
        });
        if quiet {
            body["reasoning_effort"] = json!("none");
        }
        let bytes = serde_json::to_vec(&body).map_err(|e| e.to_string())?;
        let mut req = Request::post(&address, "application/json", bytes, MAX_ANSWER).header("Accept", "application/json");
        if let Some(k) = key {
            req = req.header("Authorization", &format!("Bearer {k}"));
        }
        let resp = http::send_waiting(&req, WAIT).map_err(|e| format!("the AI server couldn't be reached: {e}"))?;
        let v: Value = serde_json::from_slice(&resp.body).unwrap_or(Value::Null);
        if !resp.ok() {
            let said = v.pointer("/error/message").or_else(|| v.get("error")).and_then(Value::as_str).unwrap_or_default();
            // A server that doesn't take the request not to think: asked again without it.
            if quiet && resp.status == 400 && said.to_ascii_lowercase().contains("reasoning") {
                quiet = false;
                continue;
            }
            let said: String = said.chars().take(200).collect();
            return Err(match resp.status {
                401 | 403 => "the AI server refused the key".into(),
                404 if said.is_empty() => format!("the AI server has no model {} (or no chat API at {address})", server.model.trim()),
                s => format!("the AI server answered {s} {said}").trim().to_string(),
            });
        }
        let text = without_thinking(v.pointer("/choices/0/message/content").and_then(Value::as_str).unwrap_or_default());
        if text.trim().is_empty() {
            let cut = v.pointer("/choices/0/finish_reason").and_then(Value::as_str) == Some("length");
            return Err(if cut {
                "the model used all its room thinking before it answered: choose one that doesn't think first, or a smaller task".into()
            } else {
                "the AI server gave no answer".into()
            });
        }
        return Ok(text);
    }
    Err("the AI server refused the request".into())
}

/// An answer without the reasoning some models write first (`<think>…</think>`).
fn without_thinking(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("<think>") {
        out.push_str(&rest[..start]);
        match rest[start..].find("</think>") {
            Some(end) => rest = &rest[start + end + "</think>".len()..],
            // Thinking that never ended: there's no answer after it.
            None => rest = "",
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

#[cfg(test)]
mod tests;

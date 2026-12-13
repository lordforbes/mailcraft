//! Commands: the assistant (File › Options › AI): its server and prompts, a conversation
//! summarised, replies suggested, text explained, and what's being written proofread or
//! rewritten. Each request answers with a ticket at once; `ai.result` says what came of it.

use mailcraft_model::ai::Writing;

use crate::AiPrompt;

use super::*;

/// The Deskwork linker's, beside the assistant's: both ask a server of the firm's about mail.
pub(super) mod matters;

pub(super) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("ai.settings", "AI settings", "File › Options › AI", |s, _| {
            let a = &s.prefs.ai;
            Ok(json!({"url": a.url, "model": a.model, "hasKey": a.has_key, "prompts": a.prompts.iter().map(|p| json!({"name": p.name, "prompt": p.prompt})).collect::<Vec<_>>()}))
        }),
        CommandSpec::new("ai.setServer", "Set AI server", "File › Options › AI", |s, v| {
            s.ai_set_server(p::str(v, "url").unwrap_or_default(), p::str(v, "model").unwrap_or_default(), p::str(v, "key"));
            if let Some(language) = p::str(v, "language") {
                s.ai_set_language(language);
            }
            Ok(json!({"set": s.prefs.ai.server().is_set(), "hasKey": s.prefs.ai.has_key}))
        })
        .params(r#"{"url": string (its address, such as http://localhost:11434 for Ollama; "" for none), "model": string, "key"?: string (kept in the system keychain; "" forgets it), "language"?: string (what it writes in, such as British English; "" for that)}"#),
        CommandSpec::new("ai.setPrompts", "Set AI prompts", "File › Options › AI", |s, v| {
            let prompts = v
                .get("prompts")
                .and_then(Value::as_array)
                .ok_or_else(|| CmdError::Params("prompts must be a list".into()))?
                .iter()
                .map(|p| AiPrompt { name: p::str(p, "name").unwrap_or_default().into(), prompt: p::str(p, "prompt").unwrap_or_default().into() })
                .collect();
            s.ai_set_prompts(prompts);
            Ok(json!({"prompts": s.prefs.ai.prompts.len()}))
        })
        .params(r#"{"prompts": [{"name": string, "prompt": string}] (each a name for the menu and what it asks for)}"#),
        CommandSpec::new("ai.summarize", "Summarize conversation", "Reading pane › AI", |s, v| ticket(s.ai_summarize(parse_key(v))))
            .params(r#"{"key"?: string (a message of the conversation; the one shown when left out)}"#),
        CommandSpec::new("ai.suggestReplies", "Suggest replies", "Reading pane › AI", |s, v| ticket(s.ai_suggest_replies(parse_key(v))))
            .params(r#"{"key"?: string (a message of the conversation; the one shown when left out)}"#),
        CommandSpec::new("ai.ask", "Ask AI", "Reading pane › AI", |s, v| {
            let prompt = prompt_named(s, p::str(v, "prompt"))?;
            ticket(s.ai_ask(p::req_str(v, "text")?, prompt.as_deref(), parse_key(v)))
        })
        .params(r#"{"text": string (the text selected), "prompt"?: string (the name of one of your prompts; explained when left out), "key"?: string (the message it was selected in: the answer is shown over it)}"#),
        CommandSpec::new("ai.replyWith", "Reply with this", "Reading pane › AI", |s, v| s.ai_reply_with(p::req_str(v, "text")?))
            .params(r#"{"text": string (the reply to start from, to edit)}"#),
        CommandSpec::new("ai.closePanel", "Close", "Reading pane › AI", |s, _| {
            s.ai_close_panel();
            Ok(json!({}))
        }),
        CommandSpec::new("ai.write", "Writing tools", "Message › AI", |s, v| {
            let prompt = prompt_named(s, p::str(v, "prompt"))?;
            let how = prompt.as_deref().map_or(Writing::Proofread, Writing::Prompt);
            let into = p::u64(v, "compose").map(|id| (id, p::u64(v, "at").and_then(|n| usize::try_from(n).ok()).unwrap_or(0)));
            ticket(s.ai_write(p::req_str(v, "text")?, how, into))
        })
        .params(
            r#"{"text": string (what's being written, or the part selected), "prompt"?: string (the name of one of your prompts; proofread when left out), "compose"?: number (the message being written it's from: the changes go back into it), "at"?: number (the character of its text it starts at)}"#,
        ),
        CommandSpec::new("ai.dismiss", "Close", "Message › AI", |s, v| {
            s.ai_dismiss(p::u64(v, "ticket").ok_or_else(|| CmdError::Params("say which request (its ticket)".into()))?);
            Ok(json!({}))
        })
        .params(r#"{"ticket": number}"#),
        CommandSpec::new("ai.result", "AI result", "Reading pane › AI", |s, v| {
            let t = p::u64(v, "ticket").ok_or_else(|| CmdError::Params("say which request (its ticket)".into()))?;
            let outcome = s.ai_outcome(t).ok_or_else(|| CmdError::Params("no such request (it may have been forgotten)".into()))?;
            serde_json::to_value(outcome).map_err(|e| CmdError::Failed(e.to_string()))
        })
        .params(r#"{"ticket": number}"#),
    ]
}

fn ticket(r: Result<u64, CmdError>) -> CmdResult {
    r.map(|t| json!({"ticket": t}))
}

/// The prompt of the person's prompt named `name`, if a name is given.
fn prompt_named(s: &Session, name: Option<&str>) -> Result<Option<String>, CmdError> {
    let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) else { return Ok(None) };
    s.prefs
        .ai
        .prompts
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(name))
        .map(|p| Some(p.prompt.clone()))
        .ok_or_else(|| CmdError::Params(format!("you have no prompt named {name}")))
}

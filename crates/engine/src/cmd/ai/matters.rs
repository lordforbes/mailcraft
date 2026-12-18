//! Matters' commands (Deskwork): which matters a message is on, filing it by hand and the
//! matters to file to. Asking the linker is `crate::deskwork`'s.

use mailcraft_model::matters;
use mailcraft_model::summary::MessageKey;

use super::*;
use crate::MattersView;

/// The message a command is about: `key`, or the one shown.
fn key_param(s: &Session, v: &Value) -> Result<MessageKey, CmdError> {
    match p::str(v, "key") {
        Some(id) => MessageKey::from_id(id).ok_or_else(|| CmdError::Params("key isn't a message's".into())),
        None => s.reading.as_ref().map(|r| r.key.clone()).ok_or_else(|| CmdError::Disabled("open a message first".into())),
    }
}

fn view_json(view: &MattersView<'_>) -> Value {
    match view {
        MattersView::Off => json!({"state": "off"}),
        MattersView::NotAsked => json!({"state": "notAsked"}),
        MattersView::Asking => json!({"state": "asking"}),
        MattersView::Failed(e) => json!({"state": "failed", "error": e}),
        MattersView::Known(f) => json!({"state": "known", "filing": f}),
    }
}

pub(crate) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("matters.setLinker", "Set the Deskwork linker", "File › Options › Matters", |s, v| {
            let (url, user, account) = (p::str(v, "url").unwrap_or_default(), p::str(v, "user").unwrap_or_default(), p::str(v, "account").unwrap_or_default());
            s.matters_set_linker(url, user, p::str(v, "password"), account)?;
            let m = &s.prefs.matters;
            Ok(json!({"set": m.linker().is_set(), "hasPassword": m.has_password, "account": m.linker().account}))
        })
        .params(r#"{"url": string (its address; "" for none), "user"?: string (who signs in; "" for deskwork), "password"?: string (kept in the system keychain; "" forgets it), "account"?: string (a Deskwork account's id: the linker takes its sign-in instead of the user and password; "" for none)}"#),
        CommandSpec::new("matters.lookup", "Look up matters", "Reading pane › Matters", |s, v| {
            let mut keys: Vec<MessageKey> = match v.get("keys").and_then(Value::as_array) {
                Some(ids) => ids.iter().filter_map(Value::as_str).filter_map(MessageKey::from_id).collect(),
                None => vec![key_param(s, v)?],
            };
            keys.truncate(matters::LOOKUP_MAX);
            Ok(json!({"asked": s.matters_want(&keys)}))
        })
        .params(r#"{"keys"?: [string] (messages; the one shown when left out)}"#),
        CommandSpec::new("matters.of", "Matters of a message", "Reading pane › Matters", |s, v| {
            let key = key_param(s, v)?;
            Ok(view_json(&s.matters_on(&key)))
        })
        .params(r#"{"key"?: string}"#),
        CommandSpec::new("matters.file", "File to matter", "Reading pane › Matters", |s, v| {
            let key = key_param(s, v)?;
            s.matters_file(&key, p::req_str(v, "matter")?, true)?;
            Ok(json!({}))
        })
        .params(r#"{"key"?: string, "matter": string (such as M-1042)}"#),
        CommandSpec::new("matters.unfile", "Unfile", "Reading pane › Matters", |s, v| {
            let key = key_param(s, v)?;
            s.matters_file(&key, p::req_str(v, "matter")?, false)?;
            Ok(json!({}))
        })
        .params(r#"{"key"?: string, "matter": string}"#),
        CommandSpec::new("matters.list", "Matters to file to", "Reading pane › Matters", |s, v| {
            s.matters_list(p::str(v, "q").unwrap_or_default());
            let m = &s.matters;
            Ok(json!({"listing": m.listing, "matters": m.list, "error": m.list_error}))
        })
        .params(r#"{"q"?: string (part of a matter number)}"#),
    ]
}

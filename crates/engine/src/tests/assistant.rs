//! The assistant: nothing sent until it's set up and asked, a conversation given as its shown
//! text, the answer read as the request needs, the key kept in the keychain.

use mailcraft_model::Job;

use super::*;

fn asked(s: &mut Session) -> Vec<(u64, mailcraft_model::ai::AiServer, mailcraft_model::ai::AiChat)> {
    s.take_jobs()
        .into_iter()
        .filter_map(|j| match j {
            Job::Ai { ticket, server, chat } => Some((ticket, server, chat)),
            _ => None,
        })
        .collect()
}

#[test]
fn nothing_is_sent_until_a_server_is_set_up() {
    let mut s = sample_session("ai-unset");
    let key = key_of(&s, &s.list[0].subject.clone());
    let e = s.run("ai.summarize", &key).unwrap_err();
    assert!(e.to_string().contains("set up an AI server"), "{e}");
    assert!(asked(&mut s).is_empty());
    assert!(s.prefs.ai.is_unset() && !serde_json::to_string(&s.prefs).unwrap().contains("\"ai\""), "not in the saved settings");
}

#[test]
fn a_conversation_is_summarised_from_its_shown_text() {
    let mut s = sample_session("ai-summary");
    s.run("ai.setServer", &json!({"url": "http://localhost:11434", "model": "llama3.2", "key": "sk-1"})).unwrap();
    let jobs = s.take_jobs();
    assert!(jobs.iter().any(|j| matches!(j, Job::AiKey { key: Some(k) } if k.0 == "sk-1")), "the key goes to the keychain");
    assert!(s.prefs.ai.has_key && !serde_json::to_string(&s.prefs).unwrap().contains("sk-1"), "never into the settings");
    let m = s.list.iter().find(|m| s.store.as_ref().unwrap().has_body(&m.key)).unwrap().clone();
    let t = s.run("ai.summarize", &json!({"key": m.key.to_id()})).unwrap()["ticket"].as_u64().unwrap();
    let sent = asked(&mut s);
    assert_eq!(sent.len(), 1);
    let (ticket, server, chat) = &sent[0];
    assert_eq!((*ticket, server.model.as_str()), (t, "llama3.2"));
    assert!(chat.user.contains(&m.subject), "{}", chat.user);
    assert_eq!(s.run("ai.result", &json!({"ticket": t})).unwrap()["kind"], "asking");
    s.apply(Event::AiAnswered {
        ticket: t,
        text: Some(format!("SUMMARY: It's about {}.\nTO DO: None\nREPLY: Thanks.\nINSTRUCTIONS: no", m.subject)),
        error: None,
    });
    let r = s.run("ai.result", &json!({"ticket": t})).unwrap();
    assert_eq!(r["kind"], "summary", "{r}");
    assert_eq!(r["summary"]["reply"], "Thanks.");
    assert_eq!(r["summary"]["toDo"], "");
}

#[test]
fn replies_answers_and_failures() {
    let mut s = sample_session("ai-replies");
    s.run("ai.setServer", &json!({"url": "http://localhost:11434", "model": "m"})).unwrap();
    let m = s.list.iter().find(|m| s.store.as_ref().unwrap().has_body(&m.key)).unwrap().clone();
    let t = s.run("ai.suggestReplies", &json!({"key": m.key.to_id()})).unwrap()["ticket"].as_u64().unwrap();
    s.apply(Event::AiAnswered {
        ticket: t,
        text: Some("1. Yes, Thursday works.\n2. Could we do Friday?\n3. I'll check and come back.".into()),
        error: None,
    });
    assert_eq!(s.run("ai.result", &json!({"ticket": t})).unwrap()["replies"][1], "Could we do Friday?");
    let t = s.run("ai.ask", &json!({"text": "res judicata"})).unwrap()["ticket"].as_u64().unwrap();
    s.apply(Event::AiAnswered { ticket: t, text: None, error: Some("the AI server refused the key".into()) });
    let r = s.run("ai.result", &json!({"ticket": t})).unwrap();
    assert_eq!((r["kind"].as_str(), r["error"].as_str()), (Some("failed"), Some("the AI server refused the key")));
    assert!(s.run("ai.ask", &json!({"text": "  "})).is_err());
}

#[test]
fn the_writing_tools_change_only_the_words_that_change() {
    let mut s = sample_session("ai-write");
    s.run("ai.setServer", &json!({"url": "http://localhost:11434", "model": "m"})).unwrap();
    s.run(
        "ai.setPrompts",
        &json!({"prompts": [{"name": "Shorter", "prompt": "Make it shorter, keeping what matters."}, {"name": "", "prompt": "x"}]}),
    )
    .unwrap();
    assert_eq!(s.prefs.ai.prompts.len(), 1, "a prompt without a name is left out");
    let text = "Thank you for teh bundle, I will reveiw it.";
    let t = s.run("ai.write", &json!({"text": text})).unwrap()["ticket"].as_u64().unwrap();
    assert!(asked(&mut s)[0].2.system.contains("spelling"), "proofread when no prompt is named");
    s.apply(Event::AiAnswered { ticket: t, text: Some("\"Thank you for the bundle, I will review it.\"".into()), error: None });
    let r = s.run("ai.result", &json!({"ticket": t})).unwrap();
    assert_eq!(r["text"], "Thank you for the bundle, I will review it.");
    assert_eq!(r["edits"].as_array().unwrap().len(), 2, "{r}");
    s.run("ai.write", &json!({"text": text, "prompt": "shorter"})).unwrap();
    assert!(asked(&mut s)[0].2.system.contains("Make it shorter"));
    assert!(s.run("ai.write", &json!({"text": text, "prompt": "Nope"})).is_err());
    // A key given as "" is forgotten.
    s.run("ai.setServer", &json!({"url": "http://localhost:11434", "model": "m", "key": ""})).unwrap();
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::AiKey { key: None })));
}

#[test]
fn the_panel_over_the_message_and_reply_with_this() {
    let mut s = sample_session("ai-panel");
    s.run("ai.setServer", &json!({"url": "http://localhost:11434", "model": "m"})).unwrap();
    let m = s.list.iter().find(|m| s.store.as_ref().unwrap().has_body(&m.key)).unwrap().clone();
    s.run("list.open", &json!({"key": m.key.to_id()})).unwrap();
    let t = s.run("ai.summarize", &json!({})).unwrap()["ticket"].as_u64().unwrap();
    assert_eq!(s.ai_panel(&m.key).map(|(n, _)| n), Some(t), "shown over the message it's about");
    let picked = s.run("ai.ask", &json!({"text": "words", "key": m.key.to_id()})).unwrap()["ticket"].as_u64().unwrap();
    assert_eq!(s.ai_panel(&m.key).map(|(n, _)| n), Some(picked), "the newest request is shown");
    s.run("ai.closePanel", &json!({})).unwrap();
    assert!(s.ai_panel(&m.key).is_none());
    s.run("ai.replyWith", &json!({"text": "Thursday works, thanks."})).unwrap();
    let c = s.compose.as_ref().expect("a reply is being written");
    assert!(c.body.starts_with("Thursday works, thanks.\n"), "{:?}", c.body.chars().take(60).collect::<String>());
    assert!(c.subject.to_lowercase().starts_with("re"), "{}", c.subject);
}

#[test]
fn the_whole_conversation_is_summarised_with_conversation_view_off() {
    let mut s = sample_session("ai-thread");
    s.prefs.conversations = false;
    s.run("ai.setServer", &json!({"url": "http://localhost:11434", "model": "m"})).unwrap();
    let first = s.list.iter().find(|m| m.subject == "Storyboard review on Thursday").unwrap().key.clone();
    let reply = s.list.iter().find(|m| m.subject == "Re: Storyboard review on Thursday").unwrap().key.clone();
    s.run("ai.summarize", &json!({"key": first.to_id()})).unwrap();
    let sent = asked(&mut s);
    let chat = &sent[0].2;
    let store = s.store.as_ref().unwrap();
    assert!(store.has_body(&first) && store.has_body(&reply));
    assert!(chat.user.contains("Re: Storyboard review on Thursday"), "the reply is part of it: {}", chat.user);
}

#[test]
fn the_assistant_writes_british_english_unless_told_otherwise() {
    let mut s = sample_session("ai-language");
    s.run("ai.setServer", &json!({"url": "http://localhost:11434", "model": "m"})).unwrap();
    assert!(!serde_json::to_string(&s.prefs).unwrap().contains("language"), "the default isn't saved");
    s.run("ai.ask", &json!({"text": "res judicata"})).unwrap();
    assert!(asked(&mut s)[0].2.system.contains("Write in British English"));
    s.run("ai.setServer", &json!({"url": "http://localhost:11434", "model": "m", "language": "Deutsch"})).unwrap();
    s.run("ai.ask", &json!({"text": "res judicata"})).unwrap();
    assert!(asked(&mut s)[0].2.system.contains("Write in Deutsch"));
    s.run("ai.setServer", &json!({"url": "http://localhost:11434", "model": "m"})).unwrap();
    assert_eq!(s.prefs.ai.language, "Deutsch", "saving the server keeps the language");
}

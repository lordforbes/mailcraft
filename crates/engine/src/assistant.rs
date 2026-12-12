//! The assistant (File › Options › AI): a conversation summarised, replies suggested, text
//! explained, and what the person writes proofread or rewritten, by the AI server they set up.
//! What's asked and how answers are read is `mailcraft_model::ai`'s; this keeps the requests
//! made (each a ticket) and their outcomes, for the window and the commands to show.
//!
//! Nothing is set up at first and nothing is sent until the person asks. The server gets only
//! what a request is about: the conversation summarised (each message's shown text, never text a
//! sender hid, and no encrypted message), or the text the person picked.

use mailcraft_model::ai::{self, AiServer, MailText, Writing};
use mailcraft_model::summary::MessageKey;
use mailcraft_model::{Event, Job};

use crate::{AiAsk, AiOutcome, AiPrompt, AiTask, CmdError, Session};

/// Requests kept with their outcomes: past that, the oldest is forgotten.
const KEPT: usize = 20;

/// Whether a message's source is encrypted (S/MIME or OpenPGP): kept from the server.
fn encrypted(raw: &[u8]) -> bool {
    let head = mailcraft_mime::header_end(raw).map_or(raw, |b| &raw[..b.start]);
    let head = String::from_utf8_lossy(head).to_ascii_lowercase();
    head.contains("application/pkcs7-mime") || head.contains("application/x-pkcs7-mime") || head.contains("multipart/encrypted")
}

impl Session {
    /// The server set up, or what to do first.
    fn ai_server(&self) -> Result<AiServer, CmdError> {
        let server = self.prefs.ai.server();
        if server.is_set() { Ok(server) } else { Err(CmdError::Disabled("set up an AI server first (File › Options › AI)".into())) }
    }

    /// Send a request; its ticket.
    fn ai_send(&mut self, server: AiServer, chat: ai::AiChat, task: AiTask) -> u64 {
        self.ai.next = self.ai.next.saturating_add(1);
        let ticket = self.ai.next;
        self.jobs.push(Job::Ai { ticket, server, chat });
        self.ai.asks.insert(ticket, AiAsk { task, outcome: AiOutcome::Asking });
        while self.ai.asks.len() > KEPT {
            self.ai.asks.pop_first();
        }
        ticket
    }

    /// The conversation `key` is in (just it, when the list isn't grouped by conversation), as
    /// the assistant is given it: oldest first, downloaded ones only, encrypted ones left out.
    /// Those not downloaded yet are asked for.
    fn ai_conversation(&mut self, key: &MessageKey) -> Result<Vec<MailText>, CmdError> {
        let mut keys = self.thread_of(key);
        if keys.is_empty() {
            keys.push(key.clone());
        }
        let mut found: Vec<(i64, MailText)> = Vec::new();
        let mut waiting = 0usize;
        for k in keys.iter().take(200) {
            let Some(raw) = self.body_raw(k) else {
                waiting += 1;
                self.jobs.push(Job::FetchBody { key: k.clone() });
                continue;
            };
            if encrypted(&raw) {
                continue;
            }
            let Some(m) = mailcraft_mime::parse(&raw) else { continue };
            let text = crate::cmd::shown_text(&m);
            found.push((
                m.date,
                MailText { from: m.from.to_string(), date: mailcraft_model::dates::full_time(m.date, &self.clock), subject: m.subject.clone(), text },
            ));
        }
        if found.is_empty() {
            return Err(CmdError::Disabled(
                if waiting > 0 {
                    "the conversation is still downloading: try again in a moment"
                } else {
                    "there's nothing in it the assistant may read"
                }
                .into(),
            ));
        }
        found.sort_by_key(|(date, _)| *date);
        Ok(found.into_iter().map(|(_, m)| m).collect())
    }

    /// The message a request is about: the one given, or the one shown.
    fn ai_key(&self, key: Option<MessageKey>) -> Result<MessageKey, CmdError> {
        key.or_else(|| self.reading.as_ref().map(|r| r.key.clone())).ok_or_else(|| CmdError::Disabled("open a message first".into()))
    }

    /// Summarise the conversation of `key` (default: the message shown).
    pub fn ai_summarize(&mut self, key: Option<MessageKey>) -> Result<u64, CmdError> {
        let server = self.ai_server()?;
        let key = self.ai_key(key)?;
        let mails = self.ai_conversation(&key)?;
        let (chat, left_out) = ai::summary_request(&server, &mails);
        Ok(self.ai_send(server, chat, AiTask::Summary { key, mails, left_out }))
    }

    /// Suggest replies to the conversation of `key` (default: the message shown).
    pub fn ai_suggest_replies(&mut self, key: Option<MessageKey>) -> Result<u64, CmdError> {
        let server = self.ai_server()?;
        let key = self.ai_key(key)?;
        let mails = self.ai_conversation(&key)?;
        let chat = ai::replies_request(&server, &mails);
        Ok(self.ai_send(server, chat, AiTask::Replies { key }))
    }

    /// Explain text the person picked, or run one of their prompts on it.
    pub fn ai_ask(&mut self, text: &str, prompt: Option<&str>) -> Result<u64, CmdError> {
        let server = self.ai_server()?;
        if text.trim().is_empty() {
            return Err(CmdError::Params("select some text first".into()));
        }
        let chat = ai::ask_request(&server, text, prompt);
        Ok(self.ai_send(server, chat, AiTask::Ask))
    }

    /// Proofread the person's text, or run one of their prompts on it.
    pub fn ai_write(&mut self, text: &str, how: Writing) -> Result<u64, CmdError> {
        let server = self.ai_server()?;
        if text.trim().is_empty() {
            return Err(CmdError::Params("there's no text to work on".into()));
        }
        let chat = ai::writing_request(&server, text, how);
        Ok(self.ai_send(server, chat, AiTask::Write { text: text.to_string() }))
    }

    /// What came of a request, if it's one of those kept.
    pub fn ai_outcome(&self, ticket: u64) -> Option<&AiOutcome> {
        self.ai.asks.get(&ticket).map(|a| &a.outcome)
    }

    /// The server's answer to a request.
    pub(crate) fn ai_answered(&mut self, ticket: u64, text: Option<String>, error: Option<String>) {
        let Some(ask) = self.ai.asks.get_mut(&ticket) else { return };
        ask.outcome = match (text, &ask.task) {
            (None, _) => AiOutcome::Failed { error: error.unwrap_or_else(|| "the AI server gave no answer".into()) },
            (Some(t), AiTask::Summary { mails, left_out, .. }) => AiOutcome::Summary { summary: ai::read_summary(&t, mails, *left_out) },
            (Some(t), AiTask::Replies { .. }) => AiOutcome::Replies { replies: ai::read_replies(&t) },
            (Some(t), AiTask::Ask) => AiOutcome::Answer { text: ai::plain(&t) },
            (Some(t), AiTask::Write { text }) => {
                let new = rewritten(&t);
                AiOutcome::Rewritten { edits: ai::word_edits(text, &new), text: new }
            }
        };
    }

    /// Keep the server set up (and its key, in the keychain: `Some("")` forgets it).
    pub fn ai_set_server(&mut self, url: &str, model: &str, key: Option<&str>) {
        self.prefs.ai.url = url.trim().to_string();
        self.prefs.ai.model = model.trim().to_string();
        if let Some(k) = key {
            let k = k.trim();
            self.prefs.ai.has_key = !k.is_empty();
            self.jobs.push(Job::AiKey { key: (!k.is_empty()).then(|| mailcraft_model::job::Secret(k.to_string())) });
        }
    }

    /// Keep the person's prompts, in this order (those without a name or a prompt left out).
    pub fn ai_set_prompts(&mut self, prompts: Vec<AiPrompt>) {
        self.prefs.ai.prompts = prompts
            .into_iter()
            .map(|p| AiPrompt { name: p.name.trim().chars().take(60).collect(), prompt: p.prompt.trim().chars().take(2000).collect() })
            .filter(|p| !p.name.is_empty() && !p.prompt.is_empty())
            .take(30)
            .collect();
    }

    /// Apply an event for the assistant (the window's run loop hands every event to `apply`).
    pub(crate) fn ai_event(&mut self, e: Event) {
        if let Event::AiAnswered { ticket, text, error } = e {
            self.ai_answered(ticket, text, error);
        }
    }
}

/// A rewritten text as the person's: the answer trimmed, without a code fence or quotes the
/// server put round it.
fn rewritten(answer: &str) -> String {
    let t = answer.trim();
    let t = t.strip_prefix("```").map(|r| r.split_once('\n').map_or("", |(_, rest)| rest)).unwrap_or(t);
    let t = t.strip_suffix("```").unwrap_or(t).trim();
    let quoted = t.len() >= 2 && (t.starts_with('"') && t.ends_with('"') || t.starts_with('“') && t.ends_with('”'));
    if quoted { t.trim_start_matches(['"', '“']).trim_end_matches(['"', '”']).to_string() } else { t.to_string() }
}

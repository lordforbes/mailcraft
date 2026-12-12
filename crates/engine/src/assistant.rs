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
        let mut keys = self.conversation_of(key);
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

    /// Whose mailbox `key` is in, as the server is told: the account's name and address.
    fn ai_whose(&self, key: &MessageKey) -> String {
        self.account(&key.account)
            .map(|a| format!("{} <{}>", a.config.name.trim(), a.config.email.trim()).trim_start_matches(" <>").trim().to_string())
            .unwrap_or_default()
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
        let (chat, left_out) = ai::summary_request(&server, &mails, &self.ai_whose(&key));
        let t = self.ai_send(server, chat, AiTask::Summary { key: key.clone(), mails, left_out });
        self.ai.panel = Some((key, t));
        Ok(t)
    }

    /// Suggest replies to the conversation of `key` (default: the message shown).
    pub fn ai_suggest_replies(&mut self, key: Option<MessageKey>) -> Result<u64, CmdError> {
        let server = self.ai_server()?;
        let key = self.ai_key(key)?;
        let mails = self.ai_conversation(&key)?;
        let chat = ai::replies_request(&server, &mails, &self.ai_whose(&key));
        let t = self.ai_send(server, chat, AiTask::Replies { key: key.clone() });
        self.ai.panel = Some((key, t));
        Ok(t)
    }

    /// Explain text the person picked, or run one of their prompts on it; the answer shown over
    /// the message `key` it was picked in, if any.
    pub fn ai_ask(&mut self, text: &str, prompt: Option<&str>, key: Option<MessageKey>) -> Result<u64, CmdError> {
        let server = self.ai_server()?;
        if text.trim().is_empty() {
            return Err(CmdError::Params("select some text first".into()));
        }
        let chat = ai::ask_request(&server, text, prompt);
        let t = self.ai_send(server, chat, AiTask::Ask);
        if let Some(key) = key {
            self.ai.panel = Some((key, t));
        }
        Ok(t)
    }

    /// The request shown over the message `key` in the reading pane, with its ticket.
    pub fn ai_panel(&self, key: &MessageKey) -> Option<(u64, &AiAsk)> {
        let (k, t) = self.ai.panel.as_ref()?;
        (k == key).then(|| self.ai.asks.get(t).map(|a| (*t, a))).flatten()
    }

    /// Close the assistant's panel over the message.
    pub fn ai_close_panel(&mut self) {
        self.ai.panel = None;
    }

    /// Reply to the message shown with `text` (a summary's proposed reply, or a suggested one)
    /// to edit: written over the quoted message, as the person's own words.
    pub fn ai_reply_with(&mut self, text: &str) -> crate::CmdResult {
        let text = text.trim();
        if text.is_empty() {
            return Err(CmdError::Params("there's no reply to start from".into()));
        }
        let r = self.reply_compose(mailcraft_mime::ReplyMode::Reply)?;
        let c = self.compose.as_mut().ok_or_else(|| CmdError::Failed("the reply couldn't be opened".into()))?;
        let words = format!("{text}\n");
        let styles = mailcraft_mime::rich::Styles::plain(&words);
        c.styles.fit(&c.body);
        mailcraft_mime::rich::splice(&mut c.body, &mut c.styles, 0..0, &words, &styles);
        Ok(r)
    }

    /// Proofread the person's text, or run one of their prompts on it: `into` the message being
    /// written it's from and the character it starts at, for the answer to go back there.
    pub fn ai_write(&mut self, text: &str, how: Writing, into: Option<(u64, usize)>) -> Result<u64, CmdError> {
        let server = self.ai_server()?;
        if text.trim().is_empty() {
            return Err(CmdError::Params("there's no text to work on".into()));
        }
        let chat = ai::writing_request(&server, text, how);
        Ok(self.ai_send(server, chat, AiTask::Write { text: text.to_string(), into }))
    }

    /// The writing tools' newest request for message `compose` still to show (being answered,
    /// or failed), with its ticket.
    pub fn ai_writing(&self, compose: u64) -> Option<(u64, &AiOutcome)> {
        self.ai
            .asks
            .iter()
            .rev()
            .find(|(_, a)| {
                matches!(a.task, AiTask::Write { into: Some((id, _)), .. } if id == compose)
                    && matches!(a.outcome, AiOutcome::Asking | AiOutcome::Failed { .. })
            })
            .map(|(t, a)| (*t, &a.outcome))
    }

    /// A rewrite for message `compose` that's come, taken to be made: where its text starts in
    /// the message (a character), the text that was sent, and the word changes.
    pub fn ai_take_rewrite(&mut self, compose: u64) -> Option<(usize, String, Vec<mailcraft_model::ai::WordEdit>)> {
        let ticket = self.ai.asks.iter().find_map(|(t, a)| match (&a.task, &a.outcome) {
            (AiTask::Write { into: Some((id, _)), .. }, AiOutcome::Rewritten { .. }) if *id == compose => Some(*t),
            _ => None,
        })?;
        let ask = self.ai.asks.remove(&ticket)?;
        match (ask.task, ask.outcome) {
            (AiTask::Write { text, into: Some((_, at)) }, AiOutcome::Rewritten { edits, .. }) => Some((at, text, edits)),
            _ => None,
        }
    }

    /// A rewrite that couldn't be made (the text changed meanwhile): said, in place of it.
    pub fn ai_rewrite_failed(&mut self, compose: u64, error: &str) {
        self.ai.next = self.ai.next.saturating_add(1);
        let task = AiTask::Write { text: String::new(), into: Some((compose, 0)) };
        self.ai.asks.insert(self.ai.next, AiAsk { task, outcome: AiOutcome::Failed { error: error.to_string() } });
    }

    /// Forget a request (its failure seen).
    pub fn ai_dismiss(&mut self, ticket: u64) {
        self.ai.asks.remove(&ticket);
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
            (Some(t), AiTask::Write { text, .. }) => {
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

    /// The language the assistant writes in (empty: British English).
    pub fn ai_set_language(&mut self, language: &str) {
        self.prefs.ai.language = language.lines().next().unwrap_or_default().trim().chars().take(60).collect();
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

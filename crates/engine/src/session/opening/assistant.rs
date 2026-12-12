//! The assistant's requests this run (each a ticket) and what came of them, for the window and
//! the commands to show. Asking is `crate::assistant`'s.

use std::collections::BTreeMap;

use mailcraft_model::ai::{AiSummary, MailText, WordEdit};
use mailcraft_model::summary::MessageKey;
use serde::Serialize;

/// What a request was for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AiTask {
    /// The conversation of `key` summarised: what it was given, and how many older messages
    /// were left out.
    Summary { key: MessageKey, mails: Vec<MailText>, left_out: usize },
    /// Replies to pick from, for the conversation of `key`.
    Replies { key: MessageKey },
    /// Selected text explained, or a prompt run on it.
    Ask,
    /// The person's text proofread or rewritten: `text` is what was sent, and `into` the message
    /// being written it's from (its id) and where in its text it starts (a character).
    Write { text: String, into: Option<(u64, usize)> },
}

/// What came of a request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AiOutcome {
    /// Still being answered.
    Asking,
    Summary {
        summary: AiSummary,
    },
    Replies {
        replies: Vec<String>,
    },
    Answer {
        text: String,
    },
    /// The text as it's rewritten, and the word changes that make it from what was sent.
    Rewritten {
        text: String,
        #[serde(serialize_with = "edits_json")]
        edits: Vec<WordEdit>,
    },
    Failed {
        error: String,
    },
}

fn edits_json<S: serde::Serializer>(edits: &[WordEdit], s: S) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeSeq;
    let mut seq = s.serialize_seq(Some(edits.len()))?;
    for e in edits {
        seq.serialize_element(&serde_json::json!({"start": e.start, "end": e.end, "with": e.with}))?;
    }
    seq.end()
}

/// A request and what came of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiAsk {
    pub task: AiTask,
    pub outcome: AiOutcome,
}

/// The requests made this run.
#[derive(Clone, Debug, Default)]
pub struct AiState {
    pub(crate) next: u64,
    pub asks: BTreeMap<u64, AiAsk>,
    /// The request shown in the reading pane over a message: the message, and its ticket.
    pub panel: Option<(MessageKey, u64)>,
}

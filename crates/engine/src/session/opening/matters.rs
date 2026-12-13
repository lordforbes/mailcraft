//! What the Deskwork linker has said this run: each message's matters, the matters to file to,
//! and what came of filing. Asking is `crate::matters`'s.

use std::collections::{HashMap, HashSet};

use mailcraft_model::matters::{Filing, MatterRef};
use mailcraft_model::summary::MessageKey;

#[derive(Clone, Debug, Default)]
pub struct MattersState {
    /// What the linker said of each message asked about.
    pub found: HashMap<MessageKey, Filing>,
    /// Messages asked about, still to be answered.
    pub asking: HashSet<MessageKey>,
    /// Messages the linker couldn't be asked about, and why.
    pub failed: HashMap<MessageKey, String>,
    /// The matters to file to (for what was last typed), and whether they're being asked for.
    pub list: Vec<MatterRef>,
    pub list_q: Option<String>,
    pub listing: bool,
    pub list_error: Option<String>,
    /// Filings being made (the message and the matter).
    pub filing: HashSet<(MessageKey, String)>,
    /// What came of the last filing, to say under the message.
    pub said: Option<(MessageKey, FilingOutcome)>,
}

/// What came of a filing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FilingOutcome {
    /// FilingOutcome to the matter (its conversation follows).
    On(String),
    /// Taken off it.
    Off(String),
    /// It couldn't be: the matter, whether it was being filed (or taken off), and why.
    Failed { matter: String, file: bool, error: String },
}

/// What's known of one message's matters, for the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MattersView<'a> {
    /// No linker is set up, or the message isn't a JMAP account's.
    Off,
    /// Not asked about yet.
    NotAsked,
    Asking,
    Known(&'a Filing),
    Failed(&'a str),
}

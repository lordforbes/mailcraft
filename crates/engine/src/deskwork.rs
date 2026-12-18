//! Matters (Deskwork): which of the firm's matters a message is on, said by the Deskwork linker,
//! and filing it to one by hand. Only for JMAP accounts (the linker knows their messages by the
//! server's ids, or by `Message-ID` for a Stalwart server), and only once a linker is set up in
//! File › Options › Matters: an IMAP account's mail, a person's own, is never asked about. Nothing is asked
//! until a message is shown.

use mailcraft_model::matters::{self, Linker};
use mailcraft_model::summary::MessageKey;
use mailcraft_model::{Event, Job};

use crate::{CmdError, FilingOutcome, MattersView, Session};

impl Session {
    /// The linker, when one is set up.
    fn linker(&self) -> Option<Linker> {
        let l = self.prefs.matters.linker();
        l.is_set().then_some(l)
    }

    /// The account's messages can have matters: it's a JMAP account.
    fn has_matters(&self, key: &MessageKey) -> bool {
        self.account(&key.account).is_some_and(|a| a.config.jmap.as_deref().is_some_and(|j| !j.trim().is_empty()))
    }

    /// The message's `Message-ID` (without angle brackets), when it has one: what the linker
    /// knows a Stalwart server's message by.
    fn message_id_of(&self, key: &MessageKey) -> Option<String> {
        self.summary(key).map(|s| s.message_id.trim().to_string()).filter(|m| !m.is_empty() && m.len() <= 500)
    }

    /// What's known of a message's matters.
    pub fn matters_on(&self, key: &MessageKey) -> MattersView<'_> {
        if self.linker().is_none() || !self.has_matters(key) {
            return MattersView::Off;
        }
        let m = &self.matters;
        if let Some(f) = m.found.get(key) {
            MattersView::Known(f)
        } else if m.asking.contains(key) {
            MattersView::Asking
        } else if let Some(e) = m.failed.get(key) {
            MattersView::Failed(e)
        } else {
            MattersView::NotAsked
        }
    }

    /// Ask the linker about those of these messages not asked about yet (one request per
    /// account). How many were asked about.
    pub fn matters_want(&mut self, keys: &[MessageKey]) -> usize {
        let Some(linker) = self.linker() else { return 0 };
        let wanted: Vec<MessageKey> = keys.iter().filter(|k| self.matters_on(k) == MattersView::NotAsked).cloned().collect();
        let mut accounts: Vec<String> = wanted.iter().map(|k| k.account.clone()).collect();
        accounts.dedup();
        accounts.sort();
        accounts.dedup();
        for account in accounts {
            let keys: Vec<MessageKey> = wanted.iter().filter(|k| k.account == account).take(matters::LOOKUP_MAX).cloned().collect();
            self.matters.asking.extend(keys.iter().cloned());
            let message_ids = keys.iter().filter_map(|k| self.message_id_of(k).map(|m| (k.clone(), m))).collect();
            self.jobs.push(Job::MattersLookup { linker: linker.clone(), account, keys, message_ids });
        }
        wanted.len()
    }

    /// Ask again about every message (after a filing: its conversation follows it).
    fn matters_forget(&mut self) {
        self.matters.found.clear();
        self.matters.failed.clear();
    }

    /// File a message to a matter by hand (`file`), or take it off.
    pub fn matters_file(&mut self, key: &MessageKey, matter: &str, file: bool) -> Result<(), CmdError> {
        let linker = self.linker().ok_or_else(|| CmdError::Disabled("set up the Deskwork linker in File › Options › Matters first".into()))?;
        if !self.has_matters(key) {
            return Err(CmdError::Disabled("only a JMAP account's messages can be filed to matters".into()));
        }
        let matter = matters::tidy_ref(matter).ok_or_else(|| CmdError::Params("say which matter, such as M-1042".into()))?;
        let by = self.account(&key.account).map(|a| a.config.email.trim().to_string()).unwrap_or_default();
        if !self.matters.filing.insert((key.clone(), matter.clone())) {
            return Ok(());
        }
        self.matters.said = None;
        let message_id = self.message_id_of(key).unwrap_or_default();
        self.jobs.push(Job::FileToMatter { linker, key: key.clone(), message_id, matter, by, file });
        Ok(())
    }

    /// The matters to file to, for what's typed (asked again only when that changes).
    pub fn matters_list(&mut self, q: &str) {
        let Some(linker) = self.linker() else { return };
        let q = q.trim().to_string();
        if self.matters.list_q.as_deref() == Some(q.as_str()) {
            return;
        }
        self.matters.list_q = Some(q.clone());
        self.matters.listing = true;
        self.jobs.push(Job::ListMatters { linker, q });
    }

    /// A filing of this message to this matter is being made.
    pub fn matters_filing(&self, key: &MessageKey, matter: &str) -> bool {
        self.matters.filing.contains(&(key.clone(), matter.to_string()))
    }

    /// What came of the last filing of this message.
    pub fn matters_said(&self, key: &MessageKey) -> Option<&FilingOutcome> {
        self.matters.said.as_ref().filter(|(k, _)| k == key).map(|(_, s)| s)
    }

    /// The linker's address and sign-in; its password to the keychain (`Some("")` forgets it), or
    /// the Deskwork account whose sign-in it takes (`account`; empty: the user and password).
    /// What it said before is forgotten, so shown messages are asked about again.
    pub fn matters_set_linker(&mut self, url: &str, user: &str, password: Option<&str>, account: &str) -> Result<(), CmdError> {
        let account = account.trim();
        if !account.is_empty() && !self.account(account).is_some_and(|a| a.config.oauth.as_deref() == Some("deskwork")) {
            return Err(CmdError::Params("`account`: a Deskwork account's id (one that signs in with Deskwork)".into()));
        }
        self.prefs.matters.account = account.to_string();
        self.prefs.matters.url = url.trim().to_string();
        self.prefs.matters.user = user.trim().to_string();
        if let Some(pw) = password {
            let pw = pw.trim();
            self.prefs.matters.has_password = !pw.is_empty();
            self.jobs.push(Job::LinkerPassword { password: (!pw.is_empty()).then(|| mailcraft_model::job::Secret(pw.to_string())) });
        }
        self.matters = Default::default();
        Ok(())
    }

    pub(crate) fn matters_event(&mut self, e: Event) {
        match e {
            Event::MattersFound { asked, found, error } => {
                for k in &asked {
                    self.matters.asking.remove(k);
                }
                match error {
                    Some(e) => {
                        for k in asked {
                            self.matters.failed.insert(k, e.clone());
                        }
                    }
                    None => {
                        for k in asked {
                            let f = found.iter().find(|(f, _)| *f == k).map(|(_, f)| f.clone()).unwrap_or_default();
                            self.matters.found.insert(k, f);
                        }
                    }
                }
            }
            Event::MatterFiled { key, matter, file, error } => {
                self.matters.filing.remove(&(key.clone(), matter.clone()));
                let said = match error {
                    Some(error) => FilingOutcome::Failed { matter, file, error },
                    None => {
                        self.matters_forget();
                        if file { FilingOutcome::On(matter) } else { FilingOutcome::Off(matter) }
                    }
                };
                self.matters.said = Some((key, said));
            }
            Event::MattersListed { q, matters, error } if self.matters.list_q.as_deref() == Some(q.as_str()) => {
                self.matters.listing = false;
                self.matters.list = matters;
                self.matters.list_error = error;
            }
            _ => {}
        }
    }
}

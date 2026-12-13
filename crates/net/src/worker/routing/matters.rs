//! The Deskwork linker's jobs (File › Options › Matters), each on a thread of its own: a
//! linker that's slow or away never holds up mail.

use mailcraft_model::matters::Linker;

use super::threads::spawn;
use super::*;

impl Pool {
    fn linker_password(&self) -> Option<String> {
        self.creds.get_secret(&crate::matters::key_account(), crate::matters::KEY_SECRET)
    }

    /// Which matters these messages are on; their server ids read from the account's JMAP state.
    pub(super) fn look_up_matters(&mut self, linker: Linker, account: String, keys: Vec<MessageKey>) {
        let (sink, store, password) = (self.sink.clone(), self.store.clone(), self.linker_password());
        let asked = keys.clone();
        let spawned = spawn("mail-matters", move || {
            let ids = crate::matters::server_ids(&store, &account, &keys);
            let wanted: Vec<String> = ids.iter().map(|(_, id)| id.clone()).collect();
            let e = match if wanted.is_empty() { Ok(Vec::new()) } else { crate::matters::lookup(&linker, password.as_deref(), &wanted) } {
                Ok(found) => {
                    let found = found.into_iter().filter_map(|(id, f)| ids.iter().find(|(_, i)| *i == id).map(|(k, _)| (k.clone(), f))).collect();
                    Event::MattersFound { asked: keys, found, error: None }
                }
                Err(e) => Event::MattersFound { asked: keys, found: Vec::new(), error: Some(e) },
            };
            sink.emit(e);
        });
        if let Err(e) = spawned {
            self.sink.emit(Event::MattersFound { asked, found: Vec::new(), error: Some(e.to_string()) });
        }
    }

    pub(super) fn file_to_matter(&mut self, linker: Linker, key: MessageKey, matter: String, by: String, file: bool) {
        let (sink, store, password) = (self.sink.clone(), self.store.clone(), self.linker_password());
        let (k, m) = (key.clone(), matter.clone());
        let spawned = spawn("mail-matters", move || {
            let id = crate::matters::server_ids(&store, &key.account, std::slice::from_ref(&key)).pop().map(|(_, id)| id);
            let error = match id {
                Some(id) => crate::matters::file(&linker, password.as_deref(), &id, &matter, &by, file).err(),
                None => Some("this message isn't on the server yet".to_string()),
            };
            sink.emit(Event::MatterFiled { key, matter, file, error });
        });
        if let Err(e) = spawned {
            self.sink.emit(Event::MatterFiled { key: k, matter: m, file, error: Some(e.to_string()) });
        }
    }

    pub(super) fn list_matters(&mut self, linker: Linker, q: String) {
        let (sink, password) = (self.sink.clone(), self.linker_password());
        let asked = q.clone();
        let spawned = spawn("mail-matters", move || {
            let e = match crate::matters::list(&linker, password.as_deref(), &q) {
                Ok(matters) => Event::MattersListed { q, matters, error: None },
                Err(e) => Event::MattersListed { q, matters: Vec::new(), error: Some(e) },
            };
            sink.emit(e);
        });
        if let Err(e) = spawned {
            self.sink.emit(Event::MattersListed { q: asked, matters: Vec::new(), error: Some(e.to_string()) });
        }
    }

    /// Keep the linker's password in the keychain, or forget it.
    pub(super) fn keep_linker_password(&mut self, password: Option<mailcraft_model::job::Secret>) {
        let account = crate::matters::key_account();
        match password.filter(|p| !p.0.trim().is_empty()) {
            Some(p) => {
                if let Err(e) = self.creds.set_secret(&account, crate::matters::KEY_SECRET, p.0.trim()) {
                    self.sink.not_kept("", "the linker's password", &e);
                }
            }
            None => self.creds.delete_secret(&account, crate::matters::KEY_SECRET),
        }
    }
}

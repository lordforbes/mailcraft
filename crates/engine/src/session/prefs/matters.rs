//! Matters' settings (File › Options › Matters): the Deskwork linker's address and sign-in: a
//! user and password (kept in the system keychain, never here) or a Deskwork account's.

use mailcraft_model::matters::Linker;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MattersPrefs {
    /// The linker's address; empty, matters aren't shown.
    pub url: String,
    /// Who signs in to it (empty: `deskwork`, its development sign-in).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub user: String,
    /// The Deskwork account whose sign-in the linker takes (its id; empty: the user and password).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub account: String,
    /// A password was given (kept in the keychain, where the window can't read it back).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_password: bool,
}

impl MattersPrefs {
    /// Nothing set up (left out of the saved settings).
    pub fn is_unset(&self) -> bool {
        *self == MattersPrefs::default()
    }

    pub fn linker(&self) -> Linker {
        let account = Some(self.account.trim().to_string()).filter(|a| !a.is_empty());
        Linker { url: self.url.trim().to_string(), user: self.user.trim().to_string(), account }
    }
}

//! The assistant's settings (File › Options › AI): its server and the person's prompts. Its key
//! is kept in the system keychain, never here.

use mailcraft_model::ai::AiServer;
use serde::{Deserialize, Serialize};

/// The assistant's settings, kept with the others (its key is in the system keychain).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AiPrefs {
    /// The server's address and model; empty, there is none.
    pub url: String,
    pub model: String,
    /// The language it writes in; empty, British English (`ai::DEFAULT_LANGUAGE`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub language: String,
    /// A key was given for it (kept in the keychain, where the window can't read it back).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_key: bool,
    /// The person's own prompts for the writing tools and Ask AI, in their order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub prompts: Vec<AiPrompt>,
}

/// One of the person's prompts: a name for the menu, and what it asks for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiPrompt {
    pub name: String,
    pub prompt: String,
}

impl AiPrefs {
    /// Nothing set up (left out of the saved settings).
    pub fn is_unset(&self) -> bool {
        *self == AiPrefs::default()
    }

    pub fn server(&self) -> AiServer {
        AiServer { url: self.url.trim().to_string(), model: self.model.trim().to_string(), language: self.language.trim().to_string() }
    }
}

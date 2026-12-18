//! Signing in with Deskwork, the firm's own workspace: its Keycloak realm (`MAILCRAFT_DESKWORK_ISSUER`)
//! and MailCraft's public client there (`MAILCRAFT_DESKWORK_CLIENT_ID`), with PKCE and no
//! secret. One sign-in covers the mail (JMAP), the calendars and the contacts (DAV): the
//! interoperable scopes ask the mail server for all three. Where they are is
//! `MAILCRAFT_DESKWORK_JMAP` and `MAILCRAFT_DESKWORK_DAV` ([`site`]). Without them, Deskwork
//! isn't offered.

use mailcraft_model::DeskworkSite;

use super::{Provider, setting};

/// What a Deskwork sign-in asks for: who signed in, a refresh token that outlives the session
/// in the browser, and the mail, contacts and calendars at the mail server.
pub(super) const SCOPE: &str =
    "openid email profile offline_access urn:ietf:params:oauth:scope:mail urn:ietf:params:oauth:scope:contacts urn:ietf:params:oauth:scope:calendars";

/// The provider for an issuer (a Keycloak realm's address, over https) and a client id.
pub(super) fn provider_from(issuer: Option<String>, client_id: Option<String>) -> Option<Provider> {
    let issuer = issuer?;
    let issuer = issuer.trim().trim_end_matches('/');
    let https = issuer.len() > "https://".len() && issuer.to_ascii_lowercase().starts_with("https://");
    if !https || issuer.chars().any(char::is_whitespace) {
        return None;
    }
    let client_id = client_id.filter(|c| c.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)))?;
    Some(Provider {
        id: "deskwork".into(),
        name: "Deskwork".into(),
        auth_url: format!("{issuer}/protocol/openid-connect/auth"),
        token_url: format!("{issuer}/protocol/openid-connect/token"),
        scope: SCOPE.into(),
        client_id,
        client_secret: None,
    })
}

/// Deskwork's provider, from the settings.
pub(super) fn provider() -> Option<Provider> {
    provider_from(
        setting("MAILCRAFT_DESKWORK_ISSUER", option_env!("MAILCRAFT_DESKWORK_ISSUER")),
        setting("MAILCRAFT_DESKWORK_CLIENT_ID", option_env!("MAILCRAFT_DESKWORK_CLIENT_ID")),
    )
}

/// Where Deskwork's mail, calendars and contacts are, when this copy is set up to sign in with
/// it.
pub fn site() -> Option<DeskworkSite> {
    provider()?;
    DeskworkSite::from_settings(
        setting("MAILCRAFT_DESKWORK_JMAP", option_env!("MAILCRAFT_DESKWORK_JMAP")).as_deref(),
        setting("MAILCRAFT_DESKWORK_DAV", option_env!("MAILCRAFT_DESKWORK_DAV")).as_deref(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deskwork_provider_from_settings() {
        let p = provider_from(Some("https://id.example/realms/deskwork/".into()), Some("mailcraft".into()));
        let p = p.unwrap_or_else(|| panic!("provider"));
        assert_eq!(p.id, "deskwork");
        assert_eq!(p.name, "Deskwork");
        assert_eq!(p.auth_url, "https://id.example/realms/deskwork/protocol/openid-connect/auth");
        assert_eq!(p.token_url, "https://id.example/realms/deskwork/protocol/openid-connect/token");
        assert_eq!(p.client_secret, None);
        assert!(p.scope.contains("offline_access") && p.scope.contains("urn:ietf:params:oauth:scope:mail"), "{}", p.scope);
        // No settings, or not over https: not offered.
        assert_eq!(provider_from(None, Some("mailcraft".into())), None);
        assert_eq!(provider_from(Some("https://id.example/realms/deskwork".into()), None), None);
        assert_eq!(provider_from(Some("http://id.example/realms/deskwork".into()), Some("mailcraft".into())), None);
        assert_eq!(provider_from(Some("https://id.example/realms/deskwork".into()), Some("mail craft".into())), None);
    }
}

//! Deskwork, the firm's own workspace: where its mail, calendars and contacts are, for an account
//! that signs in with Deskwork (its Keycloak) instead of a password. Set by whoever ships the
//! copy (`MAILCRAFT_DESKWORK_JMAP`, `MAILCRAFT_DESKWORK_DAV`), never typed by the user.

/// Deskwork's JMAP session address and its CalDAV and CardDAV addresses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeskworkSite {
    pub jmap: String,
    pub caldav: String,
    pub carddav: String,
}

impl DeskworkSite {
    /// From the JMAP session address and the DAV server's base (`…/dav/`, whose `cal/` and
    /// `card/` hold the calendars and the contacts). Both over https, or none: a bearer token
    /// is never sent in the clear.
    pub fn from_settings(jmap: Option<&str>, dav: Option<&str>) -> Option<DeskworkSite> {
        let https = |s: &str| {
            let s = s.trim();
            (s.len() > "https://".len() && s.to_ascii_lowercase().starts_with("https://") && !s.chars().any(char::is_whitespace))
                .then(|| s.to_string())
        };
        let jmap = https(jmap?)?;
        let base = https(dav?)?;
        let base = format!("{}/", base.trim_end_matches('/'));
        Some(DeskworkSite { jmap, caldav: format!("{base}cal/"), carddav: format!("{base}card/") })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deskwork_site_from_settings() {
        let s = DeskworkSite::from_settings(Some("https://mail.lab.example/jmap/session"), Some("https://mail.lab.example/dav"))
            .unwrap_or_else(|| panic!("site"));
        assert_eq!(s.jmap, "https://mail.lab.example/jmap/session");
        assert_eq!(s.caldav, "https://mail.lab.example/dav/cal/");
        assert_eq!(s.carddav, "https://mail.lab.example/dav/card/");
        // Not over https, or missing: none.
        assert_eq!(DeskworkSite::from_settings(Some("http://m.example/jmap"), Some("https://m.example/dav/")), None);
        assert_eq!(DeskworkSite::from_settings(Some("https://m.example/jmap"), Some("http://m.example/dav/")), None);
        assert_eq!(DeskworkSite::from_settings(None, Some("https://m.example/dav/")), None);
        assert_eq!(DeskworkSite::from_settings(Some("https://"), Some("https://m.example/dav/")), None);
    }
}

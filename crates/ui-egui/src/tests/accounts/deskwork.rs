//! Signing in with Deskwork, the firm's own workspace: offered only in a copy set up for it, and
//! it adds a JMAP account with its calendars and contacts, signing in through the browser.

use mailcraft_engine::model::DeskworkSite;

use super::*;

const LABEL: &str = "Sign in with Deskwork";

fn site() -> DeskworkSite {
    DeskworkSite {
        jmap: "https://mail.firm.example/jmap/session".into(),
        caldav: "https://mail.firm.example/dav/cal/".into(),
        carddav: "https://mail.firm.example/dav/card/".into(),
    }
}

#[test]
fn adding_offers_deskwork_only_when_configured() {
    let (mut a, _) = app("deskwork-offer");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let size = egui::vec2(1280.0, 800.0);
    let offered = |a: &mut MailApp| drawn_strings(&ctx, a, size).iter().any(|t| t == LABEL);
    a.ui.dialog = Some(Dialog::add_account_with("sam@firm.example", false));
    assert!(!offered(&mut a), "not set up");
    a.session.oauth_available = vec!["deskwork".into()];
    assert!(!offered(&mut a), "a provider but nowhere to find the mail");
    a.session.deskwork = Some(site());
    assert!(offered(&mut a), "set up");
    click_named(&ctx, &mut a, LABEL);
    frame(&ctx, &mut a, vec![]);
    let added = a.session.accounts.iter().find(|x| x.config.email == "sam@firm.example").map(|x| x.config.clone());
    let added = added.unwrap_or_else(|| panic!("added: {:?}", a.ui.dialog.as_ref().map(std::mem::discriminant)));
    assert_eq!(added.oauth.as_deref(), Some("deskwork"));
    assert_eq!(added.jmap.as_deref(), Some("https://mail.firm.example/jmap/session"));
    let dav = added.dav.unwrap_or_default();
    assert_eq!(
        (dav.caldav.as_str(), dav.carddav.as_str(), dav.username),
        ("https://mail.firm.example/dav/cal/", "https://mail.firm.example/dav/card/", None)
    );
}

/// File › Options › Matters offers signing in to the linker with a Deskwork account once there
/// is one; with one chosen, there's no user or password to give.
#[test]
fn the_linker_offers_a_deskwork_accounts_sign_in() {
    let (mut a, _) = app("deskwork-linker");
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 8000.0);
    let _tall = crate::tests::windows::layout::Dressed::new(size, "");
    a.ui.backstage = Some(crate::backstage::Backstage::new(crate::backstage::Page::Options));
    options_part(&mut a, crate::backstage::Section::Matters);
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, size);
    assert!(texts.iter().any(|t| t == "Password") && !texts.iter().any(|t| t == "Sign in with"), "no Deskwork account: {texts:?}");
    a.session.oauth_available = vec!["deskwork".into()];
    let added = a.session.run(
        "account.add",
        &json!({"email": "sam@firm.example", "oauth": "deskwork", "jmap": site().jmap, "caldav": site().caldav, "carddav": site().carddav}),
    );
    let id = added.ok().and_then(|r| r["account"].as_str().map(str::to_string)).unwrap_or_else(|| panic!("added"));
    let texts = drawn_strings(&ctx, &mut a, size);
    assert!(texts.iter().any(|t| t == "Sign in with") && texts.iter().any(|t| t == "Password"), "{texts:?}");
    a.run("matters.setLinker", json!({"url": "https://linker.example", "account": id}));
    let texts = drawn_strings(&ctx, &mut a, size);
    assert!(texts.iter().any(|t| t == "sam@firm.example"), "the account chosen: {texts:?}");
    assert!(!texts.iter().any(|t| t == "Password" || t == "User"), "no password with a Deskwork sign-in: {texts:?}");
}

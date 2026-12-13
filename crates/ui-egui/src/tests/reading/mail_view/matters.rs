//! Matters over a message (Deskwork): nothing without a linker; with one, the message is looked
//! up as it's shown, its matters drawn with how each came to be, and × takes one filed by hand off.

use mailcraft_engine::MattersView;
use mailcraft_engine::model::matters::{Filing, How, OnMatter};

use super::*;

#[test]
fn a_messages_matters_show_with_how_and_one_filed_by_hand_comes_off() {
    let (mut a, ctx) = shown("matters-row", &[("list.open", json!({"key": "sample:1:1:INBOX"}))]);
    let key = a.session.reading.as_ref().map(|r| r.key.clone()).unwrap();
    assert!(!has(&drawn_strings(&ctx, &mut a, SIZE), "File to matter"), "nothing without a linker");

    let account = a.session.accounts.iter_mut().find(|x| x.config.id == key.account).unwrap();
    account.config.jmap = Some("https://mail.example/.well-known/jmap".into());
    account.config.email = "riley@studio.example".into();
    a.run("matters.setLinker", json!({"url": "https://linker.example"}));
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(a.session.matters_on(&key), MattersView::Asking, "looked up as it's shown");
    assert!(has(&drawn_strings(&ctx, &mut a, SIZE), "Looking up matters…"));

    let filing = Filing {
        known: true,
        contact: true,
        matters: vec![
            OnMatter { reference: "M-1042".into(), privileged: false, how: How::Manual, by: Some("riley@studio.example".into()), by_hand: true },
            OnMatter { reference: "M-1188".into(), privileged: true, how: How::Tag, by: None, by_hand: false },
        ],
    };
    a.session.apply(MailEvent::MattersFound { asked: vec![key.clone()], found: vec![(key.clone(), filing)], error: None });
    frame(&ctx, &mut a, vec![]);
    let texts = drawn_strings(&ctx, &mut a, SIZE);
    for want in ["M-1042", "· filed by hand by riley@studio.example", "M-1188", "· matter number in the subject", "File to matter"] {
        assert!(has(&texts, want), "{want} in {texts:?}");
    }
    ctx.enable_accesskit();
    click_named(&ctx, &mut a, "Take this message off M-1042");
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.matters_filing(&key, "M-1042"), "being taken off");
}

//! Profile with several transports says which relay is its own.
//!
//! Own address (invite link) = own contact's; core 2.66+ takes first relay's.
//! Account list has none since 2.61; `configured_addr` refused since 2.66. Mailbox
//! shown = that relay's quota bar, not a later relay's.

mod common;
use std::rc::Rc;

use common::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        // Nobody's until core is up: a profile asked before that has nothing to ask.
        Profile { id: profile; account_id: 0 }
        function refresh() { core.refresh_accounts(); return 'ok' }
        function watch(id) { profile.account_id = id; return 'ok' }
        function address() { return profile.address }
        function percent() { return String(profile.quota_percent) }
        function words() { return profile.quota_text }
    }
";

#[test]
fn the_row_and_the_mailbox_are_the_profiles_own_relay() {
    let mut probe = Probe::new("second-relay")
        .env("PIIRIT_FAKE_ACCOUNTS", "1")
        // Set up on this relay first, so own address (core 2.66+); another added since.
        .env("PIIRIT_FAKE_OLDER_RELAY", "ada@old.example.net")
        .core()
        .load(PROBE_QML)
        .start();

    probe.after(1, move |qml| {
        call!(qml, "refresh");
        call!(qml, "watch", 1);
    });

    let listed = Rc::new(std::cell::RefCell::new(String::new()));
    let answers = Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let listed_at_end = Rc::clone(&listed);
    let answers_at_end = Rc::clone(&answers);

    probe.after(3, move |qml| {
        *listed.borrow_mut() = qml
            .core()
            .pinned()
            .borrow()
            .account_list
            .borrow()
            .iter()
            .find(|row| row.account_id == 1)
            .map_or_else(|| "<not listed>".to_owned(), |row| row.addr.to_string());
        answers.borrow_mut().push(call!(qml, "address"));
        answers.borrow_mut().push(call!(qml, "percent"));
        answers.borrow_mut().push(call!(qml, "words"));
    });

    probe.run();

    let listed = listed_at_end.borrow().clone();
    let answers = answers_at_end.borrow().clone();
    let methods = probe.methods();
    assert_eq!(
        listed, "ada@old.example.net",
        "the profiles page's row does not name the profile's own address, \
         the one its own contact carries. Calls: {methods:?}"
    );
    assert_eq!(
        answers.first().map(String::as_str),
        Some("ada@old.example.net"),
        "the profile page showed something other than the profile's own \
         address. Calls: {methods:?}"
    );
    assert_eq!(
        answers.get(1).map(String::as_str),
        Some("95"),
        "the mailbox shown is not the relay with the profile's own \
         address. Calls: {methods:?}"
    );
    assert_eq!(
        answers.get(2).map(String::as_str),
        Some("1.9 GiB of 2 GiB used"),
        "the mailbox words are not the ones beside this profile's relay. \
         Calls: {methods:?}"
    );
}

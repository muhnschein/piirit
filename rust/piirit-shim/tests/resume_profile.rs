//! Resume last-shown profile on restart.
//!
//! Chat list tells core shown profile; core saves it to disk; next start's account
//! list names it. Not first configured (old behavior). Stale selection falls back
//! to first usable.

mod common;
use common::{call, Probe};

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        // Every answer, in order: what the core said to resume each time
        // the list was read.
        property string resumed: ''
        Connections {
            target: core
            onAccounts_refreshed: {
                resumed = resumed + configured_count + ':' + resume_account_id + ','
            }
        }
        function refresh() { core.refresh_accounts(); return 'ok' }
        function select(id) { core.select_account(id); return 'ok' }
        function resumeAll() { core.start_all_account_io(); return 'ok' }
        function seen() { return resumed }
    }
";

#[test]
fn the_list_names_the_selected_profile_as_the_one_to_resume() {
    let mut probe = Probe::new("resume")
        // Two profiles, none selected.
        .env("PIIRIT_FAKE_ACCOUNTS", "1,2")
        .core()
        .load(PROBE_QML)
        .start();

    // None selected: first profile.
    probe.after(2, move |qml| {
        call!(qml, "refresh");
    });
    // Chat list on profile 2; app restarted.
    probe.after(2, move |qml| {
        call!(qml, "select", 2);
        call!(qml, "resumeAll");
    });
    probe.after(2, move |qml| {
        call!(qml, "refresh");
    });
    // Selection core has no profile for.
    probe.after(2, move |qml| {
        call!(qml, "select", 7);
    });
    probe.after(2, move |qml| {
        call!(qml, "refresh");
    });
    probe.settle(2);

    probe.run();

    let seen = call!(probe.qml(), "seen");
    let methods = probe.methods();
    assert_eq!(
        seen, "2:1,2:2,2:2,",
        "the account list did not name the selected profile as the one to \
         resume: first nothing selected, then profile 2, then a selection \
         the core refused. Calls: {methods:?}"
    );
    assert!(
        methods.iter().any(|method| method == "select_account"),
        "the chat list's choice never reached the core, so it cannot be \
         remembered across a restart. Calls: {methods:?}"
    );
    assert!(
        methods
            .iter()
            .any(|method| method == "get_selected_account_id"),
        "the list was read without asking which profile is selected, so \
         the answer can only ever be the first. Calls: {methods:?}"
    );
    assert!(
        methods
            .iter()
            .any(|method| method == "start_io_for_all_accounts"),
        "IO was not resumed for every profile. Calls: {methods:?}"
    );
}

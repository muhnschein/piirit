//! Webxdc app in realtime channel, page's side over a socket: joins, sends, hears others through
//! core events, leaves; connects to nobody from a contact request; channel survives closed and
//! reopened page, lost network. Fake core's peer answers each piece backwards.

#![allow(clippy::expect_used)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{json, Value};

mod common;
use common::probe::{call, Probe};
use common::webxdc_app::App;

/// Message 1: own, in own channel. Message 10: in a contact request.
const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Piirit 1.0
    Item {
        WebxdcApp { id: known; account_id: 1; message_id: 1 }
        WebxdcApp { id: stranger; account_id: 1; message_id: 10 }
        function open() { known.start(); stranger.start() }
        function url(which) { return which === 'known' ? known.url : stranger.url }
        function away(yes) { core.set_live_away(yes) }
        function start() { known.start() }
        function online(yes) {
            if (yes) { core.start_all_account_io() } else { core.stop_all_account_io() }
        }
        function stop() { known.stop(); stranger.stop() }
        // Network lost while core restarts.
        property bool unlucky: false
        function tempt() { unlucky = true }
        Connections {
            target: core
            // Qt 5.6 handler syntax; see WelcomePage.qml.
            onStatus_changed: {
                if (unlucky && core.status === 'reconnecting') { core.stop_all_account_io() }
            }
        }
    }
";

/// Answer well before the poll's own 20 s run out.
fn answered(poll: &mpsc::Receiver<String>) -> String {
    poll.recv_timeout(Duration::from_secs(10))
        .unwrap_or_else(|_| "no answer".to_owned())
}

/// Core's side of channels, and of IO, in order. Big piece by size.
fn channel_calls(calls: &[(String, Value)]) -> Vec<(String, Value)> {
    calls
        .iter()
        .filter(|(method, _)| method.contains("realtime") || method.ends_with("_io"))
        .map(|(method, params)| {
            let size = params.get(2).and_then(Value::as_array).map(Vec::len);
            match size {
                Some(size) if size > 10 => (method.clone(), json!(size)),
                _ => (method.clone(), params.clone()),
            }
        })
        .collect()
}

#[test]
#[allow(clippy::too_many_lines)]
fn an_app_joins_hears_the_others_and_leaves_and_a_strangers_app_reaches_nobody() {
    let probe = Probe::new("webxdc-realtime");
    let hold = probe.temp().join("hold");
    let caches = (probe.temp().join("cache"), probe.temp().join("data"));
    let mut probe = probe
        .env("XDG_CACHE_HOME", caches.0)
        .env("XDG_DATA_HOME", caches.1)
        .env("PIIRIT_FAKE_HOLD", &hold)
        .env("PIIRIT_FAKE_OWN_CHANNELS", "1")
        .env("PIIRIT_FAKE_OWN_MESSAGES", "1")
        .env("PIIRIT_FAKE_REQUESTS", "2")
        .core()
        .start();
    let apps = Rc::new(RefCell::new((App::default(), App::default())));
    let poll = Rc::new(RefCell::new(None));

    probe.after(0, |qml| {
        qml.load(PROBE_QML);
        call!(qml, "open");
    });
    let opened = Rc::clone(&apps);
    let blocker = hold;
    probe.after(0, move |qml| {
        let known = App::open(&call!(qml, "url", "known"));
        let stranger = App::open(&call!(qml, "url", "stranger"));
        for (name, app) in [("known", &known), ("stranger", &stranger)] {
            qml.record(format!("{name}-api").as_str(), app.api.as_str());
            for flag in ["isAppSender", "isBroadcast"] {
                let told = app.bridge.split(&format!("{flag}: ")).nth(1);
                let told = told.and_then(|rest| rest.split(',').next());
                qml.record(&format!("{name}-{flag}"), told.unwrap_or_default());
            }
        }
        // Advertisement waits (no network): app is in all the same.
        std::fs::write(&blocker, "send_webxdc_realtime_advertisement").expect("hold core");
        qml.record("join", known.post("join", &[]));
        qml.record("stranger-join", stranger.post("join", &[]));
        qml.record("stranger-send", stranger.post("send", &[7]));
        qml.record("stranger-leave", stranger.post("leave", &[]));
        qml.record("stranger-join-again", stranger.post("join", &[]));
        std::fs::remove_file(&blocker).expect("let core go");
        *opened.borrow_mut() = (known, stranger);
    });
    // A second with the poll waiting, then data: it has to wake.
    let (seen, waiting) = (Rc::clone(&apps), Rc::clone(&poll));
    probe.after(0, move |_| {
        *waiting.borrow_mut() = Some(seen.borrow().0.receive());
    });
    let (seen, waiting) = (Rc::clone(&apps), Rc::clone(&poll));
    probe.after(1, move |qml| {
        let app = &seen.borrow().0;
        qml.record("send", app.post("send", &[1, 2, 3]));
        let mut heard = waiting.borrow().as_ref().map(answered).unwrap_or_default();
        if heard == "200 OK []" {
            // Slow box: that ask's 20 s were over before the send.
            heard = answered(&app.receive());
        }
        qml.record("heard", heard);
        qml.record("most", app.post("send", &vec![0; 128_000]));
        qml.record("too-big", app.post("send", &vec![0; 128_001]));
    });
    // That answer, then a wait that leaving ends.
    let (seen, waiting) = (Rc::clone(&apps), Rc::clone(&poll));
    probe.after(0, move |_| {
        let app = &seen.borrow().0;
        answered(&app.receive());
        *waiting.borrow_mut() = Some(app.receive());
    });
    let (seen, waiting) = (Rc::clone(&apps), Rc::clone(&poll));
    probe.after(1, move |qml| {
        let app = &seen.borrow().0;
        qml.record("leave", app.post("leave", &[]));
        // Ask may reach host after that leave: left again, no news to core, wakes it too.
        let mut heard = None;
        for _ in 0..50 {
            heard = waiting
                .borrow()
                .as_ref()
                .and_then(|poll| poll.recv_timeout(Duration::from_millis(200)).ok());
            if heard.is_some() {
                break;
            }
            app.post("leave", &[]);
        }
        qml.record("heard-left", heard.unwrap_or_default());
        qml.record("send-left", app.post("send", &[9]));
        qml.record("rejoin", app.post("join", &[]));
    });
    // Piirit long in background: core out, its endpoint closed, app not told. Back: in again.
    probe.after(0, |qml| {
        call!(qml, "away", true);
    });
    let seen = Rc::clone(&apps);
    probe.after(0, move |qml| {
        qml.record("send-away", seen.borrow().0.post("send", &[8]));
        call!(qml, "away", false);
    });
    let (seen, waiting) = (Rc::clone(&apps), Rc::clone(&poll));
    probe.after(0, move |qml| {
        let app = &seen.borrow().0;
        qml.record("send-back", app.post("send", &[4, 5]));
        qml.record("heard-back", answered(&app.receive()));
        // Page loaded anew: joins without leave.
        qml.record("join-reload", app.post("join", &[]));
        *waiting.borrow_mut() = Some(app.receive());
    });
    let waiting = Rc::clone(&poll);
    probe.after(1, move |qml| {
        call!(qml, "stop");
        let heard = waiting.borrow().as_ref().map(answered);
        qml.record("heard-closed", heard.unwrap_or_default());
    });
    probe.settle(0);
    probe.run();

    let value = |label: &str| probe.value(label);
    let context = format!("steps: {:?}", probe.steps());
    for (label, wanted) in [
        ("known-isAppSender", "true"),
        ("known-isBroadcast", "true"),
        ("stranger-isAppSender", "false"),
        ("stranger-isBroadcast", "false"),
        ("join", "204 No Content"),
        ("stranger-join", "204 No Content"),
        ("stranger-send", "204 No Content"),
        ("stranger-leave", "204 No Content"),
        ("stranger-join-again", "204 No Content"),
        ("send", "204 No Content"),
        ("heard", "200 OK [[3,2,1]]"),
        ("most", "204 No Content"),
        ("too-big", "413 Payload Too Large"),
        ("leave", "204 No Content"),
        ("heard-left", "200 OK []"),
        ("send-left", "409 Conflict"),
        ("rejoin", "204 No Content"),
        ("send-away", "204 No Content"),
        ("send-back", "204 No Content"),
        ("heard-back", "200 OK [[5,4]]"),
        ("join-reload", "204 No Content"),
        ("heard-closed", "404 Not Found 404 Not Found"),
    ] {
        assert_eq!(value(label), wanted, "{label}. {context}");
    }

    let told = |method: &str, params: Value| (method.to_owned(), params);
    assert_eq!(
        channel_calls(&probe.calls()),
        // Nothing of message 10.
        [
            told("send_webxdc_realtime_advertisement", json!([1, 1])),
            told("send_webxdc_realtime_data", json!([1, 1, [1, 2, 3]])),
            told("send_webxdc_realtime_data", json!(128_000)),
            told("leave_webxdc_realtime", json!([1, 1])),
            told("send_webxdc_realtime_advertisement", json!([1, 1])),
            told("leave_webxdc_realtime", json!([1, 1])),
            told("stop_io", json!([1])),
            told("start_io", json!([1])),
            told("send_webxdc_realtime_advertisement", json!([1, 1])),
            told("send_webxdc_realtime_data", json!([1, 1, [4, 5]])),
            told("send_webxdc_realtime_advertisement", json!([1, 1])),
            told("leave_webxdc_realtime", json!([1, 1])),
        ],
        "{context}"
    );
}

const ADVERTISE: &str = "send_webxdc_realtime_advertisement";

/// Channel and IO calls so far, short.
fn told_core(journal: &std::path::Path) -> String {
    common::methods(journal)
        .iter()
        .filter_map(|method| match method.as_str() {
            ADVERTISE => Some("join"),
            "leave_webxdc_realtime" => Some("leave"),
            "send_webxdc_realtime_data" => Some("send"),
            "stop_io_for_all_accounts" => Some("stop"),
            "start_io_for_all_accounts" => Some("start"),
            "stop_io" => Some("rest"),
            "start_io" => Some("wake"),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_game_is_back_in_after_a_closed_page_and_a_lost_network() {
    let probe = Probe::new("webxdc-realtime-back");
    let hold = probe.temp().join("hold");
    let fail = probe.temp().join("fail");
    let journal = probe.journal().to_owned();
    let caches = (probe.temp().join("cache"), probe.temp().join("data"));
    let mut probe = probe
        .env("XDG_CACHE_HOME", caches.0)
        .env("XDG_DATA_HOME", caches.1)
        .env("PIIRIT_FAKE_HOLD", &hold)
        .env("PIIRIT_FAKE_FAIL_ONCE", &fail)
        .core()
        .start();
    let app = Rc::new(RefCell::new(App::default()));
    // Joins with core's answer held (no network), then waits till core has it.
    let joined = |probe: &mut Probe, wanted: &'static str| {
        let (app, hold, journal) = (Rc::clone(&app), hold.clone(), journal.clone());
        probe.after(0, move |_| {
            std::fs::write(&hold, ADVERTISE).expect("hold core");
            app.borrow().post("join", &[]);
        });
        probe.until(1, 30, move |qml, last| {
            let told = told_core(&journal);
            if told == wanted || last {
                qml.record(wanted, told);
                return true;
            }
            false
        });
    };
    let file = hold.clone();
    let let_go = |probe: &mut Probe| {
        let hold = file.clone();
        probe.after_busy(1, move |_| {
            std::fs::remove_file(&hold).expect("let core go");
        });
    };
    // What core was told once all is done, and whether others are heard.
    let check = |probe: &mut Probe, wanted: &'static str| {
        let (app, journal) = (Rc::clone(&app), journal.clone());
        probe.after(0, |_| ());
        probe.until(1, 30, move |qml, last| {
            let told = told_core(&journal);
            if told != wanted && !last {
                return false;
            }
            qml.record(wanted, told);
            app.borrow().post("send", &[1, 2]);
            let heard = answered(&app.borrow().receive());
            qml.record(&format!("{wanted}-heard"), heard);
            true
        });
    };

    probe.after(0, |qml| {
        qml.load(PROBE_QML);
        call!(qml, "start");
    });
    let first = Rc::clone(&app);
    probe.after(0, move |qml| {
        *first.borrow_mut() = App::open(&call!(qml, "url", "known"));
    });

    // Page closed while core still joins, opened again: old page's leave comes first.
    joined(&mut probe, "join");
    probe.after_busy(0, |qml| {
        call!(qml, "stop");
        call!(qml, "start");
    });
    let second = Rc::clone(&app);
    probe.until(1, 30, move |qml, last| {
        let url = call!(qml, "url", "known");
        if url.is_empty() {
            return last;
        }
        let again = App::open(&url);
        *second.borrow_mut() = again.clone();
        // Waits for core: off this thread.
        std::thread::spawn(move || again.post("join", &[]));
        true
    });
    let_go(&mut probe);
    check(&mut probe, "join leave join");

    // Network gone while core joins: IO stops after, not on top (core would stand still).
    joined(&mut probe, "join leave join send join");
    probe.after_busy(0, |qml| {
        call!(qml, "online", false);
    });
    let_go(&mut probe);
    let offline = Rc::clone(&app);
    probe.after(0, move |qml| {
        // No network: app is in, core not asked.
        qml.record("join-offline", offline.borrow().post("join", &[]));
        qml.record("send-offline", offline.borrow().post("send", &[9]));
    });
    probe.after(0, |qml| {
        call!(qml, "online", true);
    });
    check(
        &mut probe,
        "join leave join send join leave stop start join",
    );

    // Network back before core was done: IO never stops.
    joined(
        &mut probe,
        "join leave join send join leave stop start join send join",
    );
    probe.after_busy(0, |qml| {
        call!(qml, "online", false);
        call!(qml, "online", true);
    });
    let_go(&mut probe);
    check(
        &mut probe,
        "join leave join send join leave stop start join send join start",
    );

    // Long in background while core joins: account's IO restarts after that, once; back while it
    // does, core joins after.
    joined(
        &mut probe,
        "join leave join send join leave stop start join send join start send join",
    );
    probe.after_busy(0, |qml| {
        call!(qml, "away", true);
    });
    let_go(&mut probe);
    probe.after(0, |qml| {
        call!(qml, "away", true);
    });
    probe.after(0, |qml| {
        call!(qml, "away", false);
    });
    let stop = hold.clone();
    probe.after(0, move |qml| {
        std::fs::write(&stop, "stop_io").expect("hold core");
        call!(qml, "away", true);
    });
    let resting = journal.clone();
    probe.until(1, 30, move |_, last| {
        last || told_core(&resting).ends_with("rest wake join leave rest")
    });
    probe.after_busy(0, |qml| {
        call!(qml, "away", false);
    });
    let_go(&mut probe);
    check(
        &mut probe,
        "join leave join send join leave stop start join send join start send join \
         leave rest wake join leave rest wake join",
    );

    // Back before core was done: nothing restarts. Nor in background with network gone as well.
    joined(
        &mut probe,
        "join leave join send join leave stop start join send join start send join \
         leave rest wake join leave rest wake join send join",
    );
    probe.after_busy(0, |qml| {
        call!(qml, "away", true);
        call!(qml, "away", false);
    });
    let_go(&mut probe);
    joined(
        &mut probe,
        "join leave join send join leave stop start join send join start send join \
         leave rest wake join leave rest wake join send join join",
    );
    probe.after_busy(0, |qml| {
        call!(qml, "away", true);
        call!(qml, "online", false);
    });
    let_go(&mut probe);
    for (method, yes) in [("online", true), ("away", true), ("away", false)] {
        probe.after(0, move |qml| {
            call!(qml, method, yes);
        });
    }
    check(
        &mut probe,
        "join leave join send join leave stop start join send join start send join \
         leave rest wake join leave rest wake join send join join leave stop start join",
    );

    // App closed: endpoint is still open, closes all the same. Stop fails: IO starts even so.
    probe.after(0, |qml| {
        call!(qml, "stop");
    });
    probe.after(0, move |qml| {
        std::fs::write(&fail, "stop_io").expect("make core refuse");
        call!(qml, "away", true);
    });
    let end = journal.clone();
    probe.after(0, move |qml| {
        let told = told_core(&end);
        qml.record("end", told.rsplit("join ").next().unwrap_or_default());
    });
    probe.run();

    for (label, value) in probe.steps() {
        if label.ends_with("-heard") {
            assert_eq!(value, "200 OK [[2,1]]", "{label}");
        } else if label.ends_with("-offline") {
            assert_eq!(value, "204 No Content", "{label}");
        } else if label == "end" {
            assert_eq!(value, "send leave rest wake");
        } else {
            assert_eq!(value, label);
        }
    }
    assert_eq!(probe.steps().len(), 19, "{:?}", probe.steps());
}

#[test]
fn an_open_game_goes_on_with_a_restarted_core() {
    let probe = Probe::new("webxdc-realtime-restart");
    let exit = probe.temp().join("exit");
    let journal = probe.journal().to_owned();
    let caches = (probe.temp().join("cache"), probe.temp().join("data"));
    let mut probe = probe
        .env("XDG_CACHE_HOME", caches.0)
        .env("XDG_DATA_HOME", caches.1)
        .env("PIIRIT_FAKE_EXIT_ONCE", &exit)
        .core()
        .start();
    let app = Rc::new(RefCell::new(App::default()));
    let (back, again) = (Rc::clone(&app), exit.clone());
    probe.after(0, |qml| {
        qml.load(PROBE_QML);
        call!(qml, "online", true);
        call!(qml, "start");
    });
    let opened = Rc::clone(&app);
    probe.after(0, move |qml| {
        let app = App::open(&call!(qml, "url", "known"));
        app.post("join", &[]);
        app.post("send", &[1, 2]);
        qml.record("heard", answered(&app.receive()));
        std::fs::write(&exit, "").expect("drop exit-once file");
        app.post("send", &[3]);
        *opened.borrow_mut() = app;
    });
    probe.until(1, 30, move |_, last| {
        last || told_core(&journal).ends_with("start join")
    });
    probe.after(0, move |qml| {
        let app = app.borrow();
        qml.record("send", app.post("send", &[4, 5]));
        qml.record("heard-after", answered(&app.receive()));
        qml.record("update", app.update("{\"payload\":1}"));
        qml.record("file", app.file("/index.html"));
        // Crashes again, network gone before it is back.
        call!(qml, "tempt");
        std::fs::write(&again, "").expect("drop exit-once file");
        app.post("send", &[6]);
    });
    probe.until(1, 30, |qml, last| last || common::ready(qml.core()));
    probe.after(0, |qml| {
        call!(qml, "online", true);
    });
    let online = probe.journal().to_owned();
    probe.until(1, 30, move |_, last| {
        last || told_core(&online).ends_with("start join")
    });
    probe.after(0, move |qml| {
        let app = back.borrow();
        qml.record("send-again", app.post("send", &[7, 8]));
        qml.record("heard-again", answered(&app.receive()));
        qml.record("leave", app.post("leave", &[]));
    });
    probe.settle(0);
    probe.run();
    let context = format!("steps: {:?}", probe.steps());
    for (label, wanted) in [
        ("heard", "200 OK [[2,1]]"),
        ("send", "204 No Content"),
        ("heard-after", "200 OK [[5,4]]"),
        ("update", "204 No Content"),
        ("file", "200 OK"),
        ("send-again", "204 No Content"),
        ("heard-again", "200 OK [[8,7]]"),
        ("leave", "204 No Content"),
    ] {
        assert_eq!(probe.value(label), wanted, "{label}. {context}");
    }
    let told = told_core(probe.journal());
    assert!(told.ends_with("start join send leave"), "{told}");
}

#[test]
fn no_message_is_cut_off_for_the_rest() {
    let probe = Probe::new("webxdc-realtime-busy");
    let busy = probe.temp().join("busy");
    let fail = probe.temp().join("fail");
    let hold = probe.temp().join("hold");
    let journal = probe.journal().to_owned();
    let caches = (probe.temp().join("cache"), probe.temp().join("data"));
    let mut probe = probe
        .env("XDG_CACHE_HOME", caches.0)
        .env("XDG_DATA_HOME", caches.1)
        .env("PIIRIT_FAKE_BUSY", &busy)
        .env("PIIRIT_FAKE_FAIL_ONCE", &fail)
        .env("PIIRIT_FAKE_HOLD", &hold)
        .core()
        .start();
    let told = |journal: &std::path::Path| {
        let asked = common::methods(journal);
        let looks = asked.iter().filter(|name| *name == "get_connectivity");
        (told_core(journal), looks.count())
    };
    // Away while messages come in; waits till core was looked at.
    let leave = |probe: &mut Probe, looks: usize| {
        let (incoming, journal) = (busy.clone(), journal.clone());
        probe.after(0, move |qml| {
            std::fs::write(incoming, "").expect("messages come in");
            call!(qml, "away", true);
        });
        probe.until(1, 30, move |_, last| last || told(&journal).1 >= looks);
    };
    let received = |probe: &mut Probe| {
        let incoming = busy.clone();
        probe.after_busy(0, move |_| {
            std::fs::remove_file(incoming).expect("all received");
        });
    };
    probe.after(0, |qml| {
        qml.load(PROBE_QML);
        call!(qml, "start");
    });
    probe.after(0, |qml| {
        App::open(&call!(qml, "url", "known")).post("join", &[]);
    });
    // Back before all is received: no restart any more.
    leave(&mut probe, 1);
    probe.after_busy(0, |qml| {
        call!(qml, "away", false);
    });
    received(&mut probe);
    // Third look: called-off one looked once more.
    leave(&mut probe, 3);
    received(&mut probe);
    let over = |probe: &mut Probe| {
        let seen = journal.clone();
        probe.until(1, 30, move |_, last| {
            last || told(&seen).0.ends_with("wake")
        });
    };
    over(&mut probe);
    // No answer how things stand: channel rests nonetheless.
    let back = |probe: &mut Probe| {
        let seen = journal.clone();
        probe.after(0, |qml| {
            call!(qml, "away", false);
        });
        probe.until(1, 30, move |_, last| {
            last || told(&seen).0.ends_with("join")
        });
    };
    back(&mut probe);
    probe.after(0, move |qml| {
        std::fs::write(fail, "get_connectivity").expect("next one fails");
        call!(qml, "away", true);
    });
    over(&mut probe);
    // Back while core still answers: no restart either.
    back(&mut probe);
    let (answer, asked) = (hold.clone(), journal.clone());
    let looks = Rc::new(Cell::new(0));
    let before = Rc::clone(&looks);
    probe.after(0, move |qml| {
        before.set(told(&asked).1);
        std::fs::write(answer, "get_connectivity").expect("answer held");
        call!(qml, "away", true);
    });
    let seen = journal.clone();
    probe.until(1, 30, move |_, last| last || told(&seen).1 > looks.get());
    probe.after_busy(0, move |qml| {
        call!(qml, "away", false);
        std::fs::remove_file(hold).expect("answer comes");
    });
    probe.settle(0);
    probe.run();
    assert_eq!(
        told(&journal).0,
        "join leave join leave rest wake join leave rest wake join leave join"
    );
}

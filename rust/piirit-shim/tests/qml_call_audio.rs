//! Call sound route (`CallAudio.qml`): earpiece for voice, loudspeaker for video, reader's switch
//! over both; sound never moved while a call's mic may be open.
//!
//! Sailfish: moving sound while browser engine's mic is open aborts `PulseAudio`; a few in a row
//! leave phone with no sound. So timing checked first: set had before call page may come up
//! (`ready`); nothing sent while mic may be open (`open`) -- not for switch, pictures, late
//! refusal, or way out. Switch has page shut mic (`micWanted`), moves sound only once watcher says
//! `PulseAudio` has no app recording stream left (`micKnown`, `micOpen`), then lets mic back. Set
//! given back after call the same way, or with no watcher, a while after.
//!
//! Content, in libresource's message layout: naming set registered, never acquired, app's streams
//! named by app id into policy group `call` (low-latency output; route's own group lags through
//! media output); then set of class `aliencall` registered, acquired, with video playback for
//! loudspeaker (policy's call loudspeaker); updated for switch; given back when manager
//! refuses any of it or is absent. After call naming set stays till next one, streams in group
//! `player`: gone, sounds started later are muted. Nothing asked without app id
//! (would hold back call's own streams). One message at a time, each once last is answered, as
//! libresource clients do: manager answers register only after asking bus who sent it, and refuses
//! anything about the set sent before.
//!
//! Ringing: set of class `ringtone` (other apps' music gives way), sound alone, no streams. Given
//! back once ringing stops; for answered call only after call's own set is had, so music doesn't
//! return in between. Not asked again for a ring manager refused.

#![allow(clippy::expect_used, clippy::arithmetic_side_effects)]

use qmetaobject::*;

mod common;
use common::probe::Probe;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        Loader { id: holder }
        property QtObject manager: null
        property QtObject routes: null
        // What the manager has been sent, kept as it is sent: the last of
        // it is sent as the component goes, and goes with it.
        property string log: ''
        function load(url, appId) {
            holder.setSource(url, { appId: appId })
            manager = find('resourceManager')
            routes = find('routes')
            if (manager === null || routes === null) { return 'load-failed' }
            // The manager answers every message at once, and takes it.
            manager.replies = [9, 0, 1, 0, 'OK']
            // Route manager answers with nothing.
            routes.reply = ''
            var watched = manager
            log = watched.called
            watched.calledChanged.connect(function () { note(watched.called) })
            var asked = routes
            asked.calledChanged.connect(function () { note(asked.called) })
            return 'ok'
        }
        // Both managers' messages in order; what route is, left out.
        function note(called) {
            var line = called.trim().split('\n').pop()
            if (line.length > 0 && line.indexOf('ActiveRoutes') !== 0) { log += line + '\n' }
        }
        function deferRoute() { routes.deferred = true; return 'ok' }
        function flushRoute() { routes.deferred = false; routes.answer(); return said() }
        function routeFails() { routes.failure = ['org.freedesktop.DBus.Error.Failed', 'no feature']; return 'ok' }
        function routeWorks() { routes.failure = undefined; routes.replies = undefined; return 'ok' }
        function find(name) {
            var data = holder.item ? holder.item.data : []
            for (var i = 0; i < data.length; i++) {
                if (data[i].objectName === name) { return data[i] }
            }
            return null
        }
        function unload() { holder.source = ''; return said() }
        function set(name, on) { holder.item[name] = on; return said() }
        function choose(loud) { holder.item.choose(loud); return said() }
        // A timer's time is up, as if it had run: stopped, so that it
        // does not come round again.
        function fire(name) {
            var timer = find(name)
            if (timer === null) { return 'missing:' + name }
            timer.stop()
            timer.triggered()
            return said()
        }
        function ringHeld() { return '' + holder.item.ringHeld }
        function running(name) {
            var timer = find(name)
            return timer === null ? 'missing:' + name : '' + timer.running
        }
        function refused() { return '' + holder.item.loanRefused }
        function intervals() {
            return ['settling', 'quieting', 'shutting', 'patience', 'stalled', 'ringOver'].map(function (name) {
                return find(name).interval
            }).join(',')
        }
        // The manager answers every message sent from now on with this
        // status.
        function answer(errcod) {
            manager.replies = [9, holder.item.held, 1, errcod, errcod === 0 ? 'OK' : 'Permission denied']
            return 'ok'
        }
        function fail() {
            manager.failure = ['org.freedesktop.DBus.Error.ServiceUnknown', 'no manager']
            return 'ok'
        }
        function heal() {
            manager.replies = [9, 0, 1, 0, 'OK']
            manager.failure = undefined
            manager.deferred = false
            return 'ok'
        }
        // The manager answers later, when told to: the message that is
        // out, or every message until none is.
        function defer() { manager.deferred = true; return 'ok' }
        function flush() { manager.answer(); return said() }
        function drain() {
            while (manager.held.length > 0) { manager.answer() }
            return said()
        }
        // Where the policy says the sound is: a sink and its route type.
        function route(name, type) {
            routes.replies = [name, type, 'microphone', 6]
            routes.rcAudioRouteChanged(name, type)
            var asked = routes.called
            routes.called = ''
            return asked.split(' ')[0]
        }
        // What was sent since the last look, a message a line: its method
        // and its arguments' values, `register 0 1 1 1 0 0 0 1234 aliencall 0`.
        function said() {
            var lines = log.trim().split('\n').filter(function (line) { return line.length > 0 })
            if (holder.item !== null) { manager.called = '' }
            log = ''
            return lines.map(function (line) {
                var space = line.indexOf(' ')
                var args = JSON.parse(line.substring(space + 1))
                return [line.substring(0, space)].concat(args.map(function (arg) { return arg.value })).join(' ')
            }).join(';')
        }
        // The set held and whether it is the loudspeaker's; the switch;
        // whether the page may be up, a microphone may be open, the page
        // may have it; a switch under way; and whether the reader can
        // switch.
        function state() {
            var item = holder.item
            return [item.held, item.heldLoud ? 'loud' : 'ear', item.speaker ? 'speaker' : 'earpiece',
                    item.ready ? 'ready' : 'held-back', item.open ? 'open' : 'shut',
                    item.micWanted ? 'mic' : 'no-mic', item.switching ? 'switching' : 'still',
                    item.switchable ? 'switchable' : 'fixed'].join('|')
        }
    }
";

/// Naming set's number for call set `id` (`CallAudio.namingBase`).
const NAMING: u32 = 65536;

/// Whole call asked: streams named into group `call` by naming set (registered, never acquired),
/// then call set `id` acquired, loudspeaker or not. Requests numbered from `first`.
fn asked(id: u32, first: u32, loud: bool) -> String {
    let all = if loud { 3 } else { 1 };
    let naming = NAMING + id;
    format!(
        "register 0 {naming} {first} 1 0 0 0 1234 aliencall 0;\
         audio 7 {naming} {} call 1234 media.name 0 *;\
         register 0 {id} {} {all} 0 0 0 1234 aliencall 0;\
         acquire 3 {id} {}",
        first + 1,
        first + 2,
        first + 3
    )
}

/// Whole call asked after call `last`: its naming set goes first.
fn asked_after(last: u32, id: u32, first: u32, loud: bool) -> String {
    format!(
        "{};{}",
        given_back(NAMING + last, first),
        asked(id, first + 2, loud)
    )
}

/// Call over: call set `id` given back, then streams to group `player`, by naming set that stays.
/// Requests numbered from `first`.
fn let_go(id: u32, first: u32) -> String {
    format!(
        "{};audio 7 {} {} player 1234 media.name 0 *",
        given_back(id, first),
        NAMING + id,
        first + 2
    )
}

/// Call set `id` and its naming set given back; request between: streams to `player`, not sent.
fn both_given_back(id: u32, first: u32) -> String {
    format!(
        "{};{}",
        given_back(id, first),
        given_back(NAMING + id, first + 3)
    )
}

/// Ringing set asked: set `id`, requests numbered from `first`. Sound alone, no streams.
fn rung(id: u32, first: u32) -> String {
    format!(
        "register 0 {id} {first} 1 0 0 0 1234 ringtone 0;acquire 3 {id} {}",
        first + 1
    )
}

/// Set switched route: updated, acquired again.
fn changed(id: u32, first: u32, loud: bool) -> String {
    let all = if loud { 3 } else { 1 };
    format!(
        "update 2 {id} {first} {all} 0 0 0 1234 aliencall 0;acquire 3 {id} {}",
        first + 1
    )
}

/// Set given back: set `id`, requests numbered from `first`.
fn given_back(id: u32, first: u32) -> String {
    format!("release 4 {id} {first};unregister 1 {id} {}", first + 1)
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_call_moves_its_sound_only_with_the_microphone_shut() {
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    common::register_dbus_enum();

    let engine = common::engine();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.load_data(QByteArray::from(PROBE_QML));

    let engine_handle = engine.handle();
    let steps = common::Shared::cell(Vec::<(&str, String)>::new());
    let steps_handle = steps.handle();

    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = engine_handle.invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            );
            QString::from_qvariant(result)
                .map(|value| value.to_string())
                .unwrap_or_default()
        }};
    }
    macro_rules! record {
        ($label:expr, $value:expr) => {
            steps_handle.push(($label, $value))
        };
    }
    macro_rules! set {
        ($name:expr, $on:expr) => {
            call!("set", QString::from($name), $on)
        };
    }
    macro_rules! fire {
        ($name:expr) => {
            call!("fire", QString::from($name))
        };
    }
    macro_rules! running {
        ($name:expr) => {
            call!("running", QString::from($name))
        };
    }

    let url = common::component_url("CallAudio.qml");

    let mut plan = common::Plan::default();

    plan.after(0, move || {
        let load = |app: &str| call!("load", QString::from(url.as_str()), QString::from(app));
        record!("load", load("1234"));
        record!("start", call!("said"));
        record!("intervals", call!("intervals"));
        // Watcher connected, no mic open.
        set!("micKnown", true);

        // Voice call, manager answering on command: register alone, then each rest once last is
        // answered; page held back throughout.
        call!("defer");
        record!("voice", set!("talking", true));
        record!("voice-state", call!("state"));
        record!("voice-patience", running!("patience"));
        record!("voice-audio", call!("flush"));
        record!("voice-register", call!("flush"));
        record!("voice-acquire", call!("flush"));
        record!("voice-acquire-settling", running!("settling"));
        record!("voice-had", call!("flush"));
        record!("voice-had-state", call!("state"));
        record!("voice-had-settling", running!("settling"));
        // Policy's moment to move sound; then page comes up and may open mic.
        record!("voice-in", fire!("settling"));
        record!("voice-in-state", call!("state"));
        record!("voice-in-patience", running!("patience"));
        // Page has yet to open mic: that is not a mic shut.
        record!("voice-in-quieting", running!("quieting"));
        call!("heal");
        record!("voice-mic", set!("micOpen", true));

        // Headset: switch dimmed; loudspeaker does not dim it.
        record!(
            "headset",
            call!("route", QString::from("headset"), 1 | 8 | 256 | (1 << 27))
        );
        record!("headset-state", call!("state"));
        record!("headset-tap", call!("choose", true));
        record!(
            "speaker-route",
            call!("route", QString::from("speaker"), 1 | 4 | (1 << 27))
        );
        record!("speaker-route-state", call!("state"));

        // Loudspeaker tapped, mic open: nothing moves; page told to shut mic, switch busy.
        record!("loud-tap", call!("choose", true));
        record!("loud-tap-state", call!("state"));
        record!("loud-tap-stalled", running!("stalled"));
        record!("loud-tap-again", call!("choose", false));
        record!("loud-tap-again-state", call!("state"));
        // Timers: no move, no early mic.
        fire!("settling");
        fire!("shutting");
        fire!("patience");
        record!("loud-early", fire!("quieting"));
        record!("loud-early-state", call!("state"));
        // Shut for a moment, then open again: not shut at all.
        set!("micOpen", false);
        record!("loud-flicker", running!("quieting"));
        set!("micOpen", true);
        record!("loud-flicker-quieting", running!("quieting"));
        record!("loud-flicker-state", call!("state"));
        // `PulseAudio` says shut, still does a moment later: set turned for loudspeaker.
        record!("loud-shut", set!("micOpen", false));
        record!("loud-shut-quieting", running!("quieting"));
        record!("loud-moved", fire!("quieting"));
        record!("loud-moved-state", call!("state"));
        // Policy's moment, and mic back.
        record!("loud-in", fire!("settling"));
        record!("loud-in-state", call!("state"));
        record!("loud-back", set!("micOpen", true));
        record!("loud-back-state", call!("state"));
        record!("loud-back-stalled", running!("stalled"));

        // Over: nothing until mic shut, then given back.
        record!("over", set!("talking", false));
        record!("over-state", call!("state"));
        record!("over-quieting", running!("quieting"));
        set!("micOpen", false);
        record!("over-shut", fire!("quieting"));
        record!("over-shut-state", call!("state"));

        // Video call: loudspeaker from start, video playback in set; switched to earpiece.
        set!("video", true);
        record!("video", set!("talking", true));
        record!("video-state", call!("state"));
        fire!("settling");
        set!("micOpen", true);
        call!("choose", false);
        set!("micOpen", false);
        record!("video-ear", fire!("quieting"));
        fire!("settling");
        set!("micOpen", true);
        // Over with watcher gone: given back a while after.
        set!("talking", false);
        record!("blind-over", set!("micKnown", false));
        // Watcher that can't tell says no mic open.
        set!("micOpen", false);
        record!("blind-over-shutting", running!("shutting"));
        record!("blind-over-quieting", running!("quieting"));
        record!("blind-shut", fire!("shutting"));
        set!("micOpen", false);
        set!("micKnown", true);
        set!("video", false);

        // No watcher, mic open: switch dimmed, and pictures don't move sound either.
        record!("blind", set!("talking", true));
        fire!("settling");
        set!("micOpen", true);
        set!("micKnown", false);
        record!("blind-tap", call!("choose", true));
        record!("blind-state", call!("state"));
        record!("blind-pictures", set!("watching", true));
        record!("blind-pictures-state", call!("state"));
        set!("watching", false);
        set!("micKnown", true);

        // Mic never shuts: given up on, mic back on, sound where it was.
        call!("choose", true);
        record!("stuck", fire!("stalled"));
        record!("stuck-state", call!("state"));
        // Policy doesn't answer switch: given up on, mic back, rest not sent while it's open.
        call!("defer");
        call!("choose", true);
        set!("micOpen", false);
        record!("silent-switch", fire!("quieting"));
        record!("silent-switch-gave-up", fire!("stalled"));
        record!("silent-switch-state", call!("state"));
        record!("silent-switch-late", call!("flush"));
        set!("micOpen", true);
        set!("talking", false);
        set!("micOpen", false);
        record!("silent-switch-over", fire!("quieting"));
        record!("silent-switch-rest", call!("drain"));
        call!("heal");

        // Pictures: loudspeaker unless switched.
        record!("pictures-call", set!("talking", true));
        fire!("settling");
        set!("micOpen", true);
        record!("pictures", set!("watching", true));
        record!("pictures-state", call!("state"));
        set!("micOpen", false);
        record!("pictures-moved", fire!("quieting"));
        fire!("settling");
        set!("micOpen", true);
        set!("watching", false);
        call!("choose", false);
        set!("micOpen", false);
        record!("chosen-moved", fire!("quieting"));
        fire!("settling");
        set!("micOpen", true);
        record!("chosen-pictures", set!("watching", true));
        record!("chosen-pictures-state", call!("state"));
        set!("watching", false);
        set!("talking", false);
        set!("micOpen", false);
        record!("pictures-over", fire!("quieting"));

        // Call starting while last one's mic is still open waits for it to shut; one like it keeps
        // the set.
        record!("first-call", set!("talking", true));
        fire!("settling");
        set!("micOpen", true);
        set!("talking", false);
        record!("next-call", set!("talking", true));
        record!("next-call-state", call!("state"));
        // Tapped meanwhile: nothing of this call's open to shut.
        call!("choose", true);
        record!("next-call-tap", call!("state"));
        call!("choose", false);
        set!("micOpen", false);
        record!("next-call-shut", fire!("quieting"));
        record!("next-call-settling", running!("settling"));
        fire!("settling");
        record!("next-call-state-in", call!("state"));
        set!("micOpen", true);
        set!("talking", false);
        set!("micOpen", false);
        record!("next-call-over", fire!("quieting"));

        // Manager refuses earpiece: rest of set not sent, set given back, call on loudspeaker for
        // good, switch dimmed.
        call!("defer");
        call!("answer", 13);
        record!("refused-sent", set!("talking", true));
        record!("refused", call!("drain"));
        record!("refused-state", call!("state"));
        call!("heal");
        fire!("settling");
        set!("micOpen", true);
        record!("refused-tap", call!("choose", false));
        set!("talking", false);
        set!("micOpen", false);
        record!("refused-over", fire!("quieting"));
        // Refusal was that call's alone. This one, over before mic ever opened: given back
        // once moment is up.
        record!("after-refusal", set!("talking", true));
        fire!("settling");
        set!("talking", false);
        record!("after-refusal-quieting", running!("quieting"));
        record!("after-refusal-over", fire!("quieting"));

        // Refused mid-switch: given back with mic shut, mic back on loudspeaker.
        record!("mid-call", set!("talking", true));
        fire!("settling");
        set!("micOpen", true);
        call!("choose", true);
        set!("micOpen", false);
        call!("defer");
        call!("answer", 13);
        record!("mid-update", fire!("quieting"));
        record!("mid-refused", call!("drain"));
        call!("heal");
        fire!("settling");
        set!("micOpen", true);
        record!("mid-refused-state", call!("state"));
        set!("talking", false);
        set!("micOpen", false);
        record!("mid-over", fire!("quieting"));

        // No manager: let go once known.
        call!("defer");
        call!("fail");
        record!("absent-sent", set!("talking", true));
        record!("absent", call!("drain"));
        record!("absent-state", call!("state"));
        fire!("settling");
        set!("talking", false);
        record!("absent-over", fire!("quieting"));
        call!("heal");

        // Manager never answers call's set: page comes up without it; rest waits for call over and
        // mic shut.
        call!("defer");
        record!("silent-sent", set!("talking", true));
        record!("silent-in", fire!("patience"));
        record!("silent-state", call!("state"));
        record!("silent-late", call!("flush"));
        set!("talking", false);
        record!("silent-over", fire!("quieting"));
        record!("silent-rest", call!("drain"));
        call!("heal");

        // Late refusal, for a call already over: next call's set kept.
        call!("defer");
        set!("talking", true);
        call!("flush");
        // Now its naming set's register is out.
        call!("answer", 13);
        call!("flush");
        set!("talking", false);
        set!("talking", true);
        call!("answer", 0);
        call!("said");
        record!("late", call!("drain"));
        record!("late-state", call!("state"));
        call!("heal");
        fire!("settling");
        set!("talking", false);
        record!("late-over", fire!("quieting"));

        // Ringing: ring's set, given back a moment after ringing stops (declined, missed, or taken
        // elsewhere).
        record!("ring", set!("ringing", true));
        record!("ring-state", call!("state"));
        record!("ring-held", call!("ringHeld"));
        record!("ring-over", set!("ringing", false));
        record!("ring-over-waits", running!("ringOver"));
        record!("ring-gone", fire!("ringOver"));
        record!("ring-gone-held", call!("ringHeld"));

        // Answered, manager on command: not ringing, then carrying sound. Call's set had before
        // ring's goes, one message at a time; page's moment only after both.
        call!("defer");
        record!("answer-ring", set!("ringing", true));
        record!("answer-ring-acquire", call!("flush"));
        record!("answer-ring-had", call!("flush"));
        set!("ringing", false);
        // Looked at in between: ring's set still stays.
        record!("answered-between", set!("speaker", true));
        record!("answered", set!("talking", true));
        record!("answered-turn", fire!("ringOver"));
        record!("answered-rest", call!("drain"));
        record!("answered-state", call!("state"));
        record!("answered-held", call!("ringHeld"));
        call!("heal");
        record!("answered-in", fire!("settling"));
        set!("micOpen", true);
        set!("talking", false);
        set!("micOpen", false);
        record!("answered-over", fire!("quieting"));

        // Other order: carrying sound, then no longer ringing.
        record!("again-ring", set!("ringing", true));
        record!("again-answered", set!("talking", true));
        record!("again-unrung", set!("ringing", false));
        record!("again-ring-gone", fire!("ringOver"));
        record!("again-settling", running!("settling"));
        fire!("settling");
        set!("micOpen", true);
        set!("talking", false);
        set!("micOpen", false);
        record!("again-over", fire!("quieting"));

        // Ring refused: given back, not asked again while that call rings; next call's ring asks
        // anew.
        call!("defer");
        call!("answer", 13);
        record!("ring-refused-sent", set!("ringing", true));
        record!("ring-refused", call!("drain"));
        record!("ring-refused-held", call!("ringHeld"));
        call!("heal");
        record!("ring-refused-again", set!("speaker", true));
        set!("speaker", false);
        set!("ringing", false);
        record!("ring-refused-over", fire!("ringOver"));
        record!("next-ring", set!("ringing", true));
        set!("ringing", false);
        record!("next-ring-over", fire!("ringOver"));

        // Gone mid-call, mic open: nothing sent on way out.
        set!("talking", true);
        fire!("settling");
        set!("micOpen", true);
        call!("said");
        record!("left-open", call!("unload"));

        // Gone with register unanswered, before page could come up: given back on way out, not
        // waiting for an answer that would reach nobody.
        load("1234");
        set!("micKnown", true);
        call!("defer");
        set!("talking", true);
        call!("said");
        record!("left", call!("unload"));

        // Gone while ringing: ring's set given back on way out.
        load("1234");
        set!("ringing", true);
        call!("said");
        record!("left-ringing", call!("unload"));

        // No app id: nothing asked; loudspeaker for good, page needn't wait for policy.
        load("");
        record!("no-id-ring", set!("ringing", true));
        set!("ringing", false);
        record!("no-id", set!("talking", true));
        record!("no-id-settling", running!("settling"));
        fire!("settling");
        record!("no-id-state", call!("state"));
        engine_handle.quit();
    });

    plan.run();
    engine.exec();
    let steps = steps.take();

    let value = |label: &str| {
        steps
            .iter()
            .find(|(name, _)| *name == label)
            .map(|(_, value)| value.clone())
            .unwrap_or_default()
    };
    let context = format!("steps: {steps:?}");

    let expected: Vec<(&str, String, &str)> = vec![
        ("load", "ok".into(), "the component did not load"),
        ("start", String::new(), "a fresh start sent something"),
        (
            "intervals",
            "500,300,3000,5000,5000,0".into(),
            "a wait changed: the sound's moment, the microphone staying shut, a microphone \
             taken as shut without the watcher, the policy at the start, a switch, the ring's \
             end looked at once the call's state has settled",
        ),
        (
            "voice",
            "register 0 65537 1 1 0 0 0 1234 aliencall 0".into(),
            "more than the naming set's register went out before the manager answered it",
        ),
        (
            "voice-state",
            "1|ear|earpiece|held-back|shut|no-mic|still|switchable".into(),
            "a voice call is not meant for the earpiece, or its page is let up before its set is had",
        ),
        ("voice-patience", "true".into(), "the call does not keep time on the policy"),
        (
            "voice-audio",
            "audio 7 65537 2 call 1234 media.name 0 *".into(),
            "the app's streams were not named into group call (low-latency output) by a set of \
             their own, once it was registered: named by the call's set, alarms go silent; \
             unnamed or named aliencall, sound lags through the media output",
        ),
        (
            "voice-register",
            "register 0 1 3 1 0 0 0 1234 aliencall 0".into(),
            "the call's set was not registered once the streams were named",
        ),
        ("voice-acquire", "acquire 3 1 4".into(), "the set was not acquired"),
        ("voice-acquire-settling", "false".into(), "the page's moment came with the acquire still out"),
        ("voice-had", String::new(), "something went out after the acquire"),
        (
            "voice-had-state",
            "1|ear|earpiece|held-back|shut|no-mic|still|switchable".into(),
            "the page is let up the moment the set is had, before the policy moves the sound",
        ),
        ("voice-had-settling", "true".into(), "the page is not given its moment once the set is had"),
        ("voice-in", String::new(), "something went out as the page was let up"),
        (
            "voice-in-state",
            "1|ear|earpiece|ready|open|mic|still|switchable".into(),
            "the page was not let up, or not let have the microphone",
        ),
        ("voice-in-patience", "false".into(), "the call still waits on the policy once its page is up"),
        (
            "voice-in-quieting",
            "false".into(),
            "a microphone the page has yet to open is taken as one shut",
        ),
        ("voice-mic", String::new(), "the microphone opening sent something"),
        ("headset", "ActiveRoutes".into(), "a route change was not looked at"),
        (
            "headset-state",
            "1|ear|earpiece|ready|open|mic|still|fixed".into(),
            "a headset does not dim the switch",
        ),
        ("headset-tap", String::new(), "a dimmed switch did something"),
        ("speaker-route", "ActiveRoutes".into(), "{context}"),
        ("speaker-route-state", "1|ear|earpiece|ready|open|mic|still|switchable".into(), "{context}"),
        (
            "loud-tap",
            String::new(),
            "the sound was moved with the microphone open",
        ),
        (
            "loud-tap-state",
            "1|ear|speaker|ready|open|no-mic|switching|fixed".into(),
            "the page was not told to shut the microphone, or the switch is not busy",
        ),
        ("loud-tap-stalled", "true".into(), "a switch does not keep time"),
        ("loud-tap-again", String::new(), "a busy switch did something"),
        (
            "loud-tap-again-state",
            "1|ear|speaker|ready|open|no-mic|switching|fixed".into(),
            "a busy switch was turned back",
        ),
        ("loud-early", String::new(), "a timer moved the sound with the microphone open"),
        (
            "loud-early-state",
            "1|ear|speaker|ready|open|no-mic|switching|fixed".into(),
            "a timer let the microphone back, or took it as shut, mid-switch",
        ),
        ("loud-flicker", "true".into(), "{context}"),
        (
            "loud-flicker-quieting",
            "false".into(),
            "a microphone open again is still waited on as shut",
        ),
        (
            "loud-flicker-state",
            "1|ear|speaker|ready|open|no-mic|switching|fixed".into(),
            "a microphone open again, before the sound moved, ended the switch",
        ),
        ("loud-shut", String::new(), "the sound moved the moment the watcher spoke, not a moment after"),
        ("loud-shut-quieting", "true".into(), "the microphone shutting is not waited on"),
        (
            "loud-moved",
            changed(1, 5, true),
            "with the microphone shut, the set was not turned for the loudspeaker",
        ),
        (
            "loud-moved-state",
            "1|loud|speaker|ready|shut|no-mic|switching|fixed".into(),
            "{context}",
        ),
        ("loud-in", String::new(), "{context}"),
        (
            "loud-in-state",
            "1|loud|speaker|ready|open|mic|switching|fixed".into(),
            "the microphone was not let back once the sound had moved",
        ),
        ("loud-back", String::new(), "{context}"),
        (
            "loud-back-state",
            "1|loud|speaker|ready|open|mic|still|switchable".into(),
            "the switch is still busy with the microphone back",
        ),
        ("loud-back-stalled", "false".into(), "a finished switch still keeps time"),
        (
            "over",
            String::new(),
            "the set was given back with the call's microphone still open",
        ),
        (
            "over-state",
            "1|loud|speaker|held-back|open|no-mic|still|fixed".into(),
            "a call that is over still lets its page up, or forgot its microphone is open",
        ),
        ("over-quieting", "false".into(), "a microphone still open is taken as shut"),
        ("over-shut", let_go(1, 7), "once the microphone shut, the set was not given back"),
        (
            "over-shut-state",
            "0|loud|speaker|held-back|shut|no-mic|still|fixed".into(),
            "{context}",
        ),
        (
            "video",
            asked_after(1, 2, 10, true),
            "a video call does not ask for video playback with its sound: the loudspeaker",
        ),
        (
            "video-state",
            "2|loud|speaker|held-back|shut|no-mic|still|switchable".into(),
            "{context}",
        ),
        ("video-ear", changed(2, 16, false), "a video call was not switched to the earpiece"),
        ("blind-over", String::new(), "{context}"),
        ("blind-over-shutting", "true".into(), "without the watcher, nothing waits for the microphone"),
        ("blind-over-quieting", "false".into(), "{context}"),
        (
            "blind-shut",
            let_go(2, 18),
            "without the watcher, the set was not given back a while after the call",
        ),
        ("blind", asked_after(2, 3, 21, false), "{context}"),
        ("blind-tap", String::new(), "without the watcher, the switch moved the sound"),
        (
            "blind-state",
            "3|ear|earpiece|ready|open|mic|still|fixed".into(),
            "without the watcher, the switch is not dimmed",
        ),
        ("blind-pictures", String::new(), "without the watcher, pictures moved the sound"),
        (
            "blind-pictures-state",
            "3|ear|earpiece|ready|open|mic|still|fixed".into(),
            "without the watcher, pictures left the switch saying the loudspeaker",
        ),
        ("stuck", String::new(), "{context}"),
        (
            "stuck-state",
            "3|ear|earpiece|ready|open|mic|still|switchable".into(),
            "a switch given up on did not put the microphone back, or the switch as the sound is",
        ),
        ("silent-switch", "update 2 3 27 3 0 0 0 1234 aliencall 0".into(), "{context}"),
        ("silent-switch-gave-up", String::new(), "{context}"),
        (
            "silent-switch-state",
            "3|loud|speaker|ready|open|mic|still|switchable".into(),
            "a switch the policy did not answer left the microphone shut",
        ),
        (
            "silent-switch-late",
            String::new(),
            "the rest of the switch went out with the microphone back",
        ),
        ("silent-switch-over", "release 4 3 29".into(), "{context}"),
        (
            "silent-switch-rest",
            "unregister 1 3 30;audio 7 65539 31 player 1234 media.name 0 *".into(),
            "{context}",
        ),
        ("pictures-call", asked_after(3, 4, 32, false), "{context}"),
        ("pictures", String::new(), "pictures moved the sound with the microphone open"),
        (
            "pictures-state",
            "4|ear|speaker|ready|open|no-mic|switching|fixed".into(),
            "pictures did not start a switch to the loudspeaker",
        ),
        ("pictures-moved", changed(4, 38, true), "{context}"),
        ("chosen-moved", changed(4, 40, false), "{context}"),
        ("chosen-pictures", String::new(), "pictures overrode the reader's choice"),
        (
            "chosen-pictures-state",
            "4|ear|earpiece|ready|open|mic|still|switchable".into(),
            "pictures overrode the reader's choice",
        ),
        ("pictures-over", let_go(4, 42), "{context}"),
        ("first-call", asked_after(4, 5, 45, false), "{context}"),
        (
            "next-call",
            String::new(),
            "a call asked the policy for something with the last call's microphone open",
        ),
        (
            "next-call-state",
            "5|ear|earpiece|held-back|open|no-mic|still|switchable".into(),
            "a new call let its page up with the last call's microphone open",
        ),
        (
            "next-call-tap",
            "5|ear|speaker|held-back|open|no-mic|still|switchable".into(),
            "a call not yet let up waits on a switch of its own",
        ),
        ("next-call-shut", String::new(), "a set like the one held was given back and asked for again"),
        ("next-call-settling", "true".into(), "the new call's page is not given its moment"),
        (
            "next-call-state-in",
            "5|ear|earpiece|ready|open|mic|still|switchable".into(),
            "{context}",
        ),
        ("next-call-over", let_go(5, 51), "{context}"),
        ("refused-sent", "release 4 65541 54".into(), "{context}"),
        (
            "refused",
            format!(
                "unregister 1 65541 55;register 0 65542 56 1 0 0 0 1234 aliencall 0;{}",
                both_given_back(6, 60)
            ),
            "a set the manager refused was not given back, or acquired anyway",
        ),
        (
            "refused-state",
            "0|ear|speaker|held-back|shut|no-mic|still|fixed".into(),
            "refused, the call is not on the loudspeaker, or the switch is not dimmed",
        ),
        ("refused-tap", String::new(), "refused once, the switch asked again"),
        ("refused-over", String::new(), "a set already given back was given back again"),
        ("after-refusal", asked(7, 65, false), "a refusal outlived its call"),
        (
            "after-refusal-quieting",
            "true".into(),
            "a page let up and gone is not waited out before the set goes",
        ),
        ("after-refusal-over", let_go(7, 69), "{context}"),
        ("mid-call", asked_after(7, 8, 72, false), "{context}"),
        ("mid-update", "update 2 8 78 3 0 0 0 1234 aliencall 0".into(), "{context}"),
        (
            "mid-refused",
            let_go(8, 80),
            "an update the manager refused did not give the set back",
        ),
        (
            "mid-refused-state",
            "0|loud|speaker|ready|open|mic|still|fixed".into(),
            "refused mid-switch, the microphone did not come back, or the switch is not dimmed",
        ),
        ("mid-over", String::new(), "{context}"),
        ("absent-sent", "release 4 65544 83".into(), "{context}"),
        (
            "absent",
            format!(
                "unregister 1 65544 84;register 0 65545 85 1 0 0 0 1234 aliencall 0;{}",
                both_given_back(9, 89)
            ),
            "with no manager there, the set was not let go of at once",
        ),
        (
            "absent-state",
            "0|ear|speaker|held-back|shut|no-mic|still|fixed".into(),
            "{context}",
        ),
        ("absent-over", String::new(), "{context}"),
        ("silent-sent", "register 0 65546 94 1 0 0 0 1234 aliencall 0".into(), "{context}"),
        ("silent-in", String::new(), "{context}"),
        (
            "silent-state",
            "10|ear|earpiece|ready|open|mic|still|switchable".into(),
            "a manager that does not answer keeps the call's page back for good",
        ),
        (
            "silent-late",
            String::new(),
            "the rest of the set went out with the page up",
        ),
        (
            "silent-over",
            "release 4 10 98".into(),
            "what was not sent was sent after all, or the set not given back",
        ),
        (
            "silent-rest",
            "unregister 1 10 99;audio 7 65546 100 player 1234 media.name 0 *".into(),
            "{context}",
        ),
        (
            "late",
            format!("{};{}", both_given_back(11, 107), asked(12, 112, false)),
            "a late refusal for a call that is over gave back the next one's set",
        ),
        (
            "late-state",
            "12|ear|earpiece|held-back|shut|no-mic|still|switchable".into(),
            "{context}",
        ),
        ("late-over", let_go(12, 116), "{context}"),
        (
            "ring",
            rung(13, 119),
            "a ringing call did not ask for the ring's set, or asked for more than sound",
        ),
        (
            "ring-state",
            "0|ear|earpiece|held-back|shut|no-mic|still|fixed".into(),
            "a ringing call let the page up, or asked for the call's own set",
        ),
        ("ring-held", "13".into(), "{context}"),
        ("ring-over", String::new(), "the ring's set went before the call's state had settled"),
        ("ring-over-waits", "true".into(), "{context}"),
        ("ring-gone", given_back(13, 121), "the ring's set was not given back once it stopped ringing"),
        ("ring-gone-held", "0".into(), "{context}"),
        (
            "answer-ring",
            "register 0 14 123 1 0 0 0 1234 ringtone 0".into(),
            "more than the ring's register went out before it was answered",
        ),
        ("answer-ring-acquire", "acquire 3 14 124".into(), "{context}"),
        ("answer-ring-had", String::new(), "{context}"),
        (
            "answered-between",
            String::new(),
            "the ring's set went before the call's state had settled",
        ),
        (
            "answered",
            "release 4 65548 125".into(),
            "an answered call did not ask for its own set, or the ring's went first",
        ),
        ("answered-turn", String::new(), "something went out with a message still unanswered"),
        (
            "answered-rest",
            format!(
                "unregister 1 65548 126;{};{}",
                asked(15, 127, false),
                given_back(14, 131)
            ),
            "the ring's set went before the call's own was had: the music would come back",
        ),
        (
            "answered-state",
            "15|ear|earpiece|held-back|shut|no-mic|still|switchable".into(),
            "{context}",
        ),
        ("answered-held", "0".into(), "{context}"),
        ("answered-in", String::new(), "{context}"),
        ("answered-over", let_go(15, 133), "{context}"),
        ("again-ring", rung(16, 136), "{context}"),
        ("again-answered", asked_after(15, 17, 138, false), "{context}"),
        ("again-unrung", String::new(), "{context}"),
        ("again-ring-gone", given_back(16, 144), "{context}"),
        ("again-settling", "true".into(), "{context}"),
        ("again-over", let_go(17, 146), "{context}"),
        (
            "ring-refused-sent",
            "register 0 18 149 1 0 0 0 1234 ringtone 0".into(),
            "{context}",
        ),
        (
            "ring-refused",
            given_back(18, 151),
            "a ring's set the manager refused was not given back, or acquired anyway",
        ),
        ("ring-refused-held", "0".into(), "{context}"),
        (
            "ring-refused-again",
            String::new(),
            "a ring's set refused was asked for again while the call rang",
        ),
        ("ring-refused-over", String::new(), "a ring's set already given back was given back again"),
        ("next-ring", rung(19, 153), "a refusal outlived the ring it was for"),
        ("next-ring-over", given_back(19, 155), "{context}"),
        (
            "left-open",
            String::new(),
            "the set was given back on the way out with the microphone open",
        ),
        (
            "left",
            both_given_back(1, 5),
            "a set held on the way out, the page not yet up, was not given back",
        ),
        (
            "left-ringing",
            given_back(1, 3),
            "the ring's set was not given back on the way out",
        ),
        ("no-id-ring", String::new(), "a ring's set was asked for without the app's id"),
        ("no-id", String::new(), "a set was asked for without the app's id"),
        ("no-id-settling", "true".into(), "{context}"),
        (
            "no-id-state",
            "0|ear|speaker|ready|open|mic|still|fixed".into(),
            "without the app's id, the call is not on the loudspeaker for good",
        ),
    ];
    for (label, want, why) in expected {
        assert_eq!(value(label), want, "{label}: {why}. {context}");
    }
}

/// Platform gives a page's camera nothing while call has video playback: lent to the page, mic
/// open, route manager keeping the loudspeaker; taken back before it lets go.
#[test]
#[allow(clippy::too_many_lines)]
fn the_loudspeaker_stays_on_while_a_page_has_the_camera() {
    use common::probe::call;
    common::register_dbus_enum();
    let mut probe = Probe::new("call-audio-camera")
        .core()
        .stubs()
        .start()
        .load(PROBE_QML);
    probe.after(0, |qml| {
        let url = common::component_url("CallAudio.qml");
        call!(qml, "load", QString::from(url.as_str()), "1234");
        let set = |name: &str, on: bool| call!(qml, "set", name, on);
        let moved = || {
            set("micOpen", false);
            let messages = call!(qml, "fire", "quieting");
            call!(qml, "fire", "settling");
            set("micOpen", true);
            messages
        };
        set("micKnown", true);
        set("talking", true);
        call!(qml, "fire", "settling");
        set("micOpen", true);
        // Earpiece: camera has what it needs.
        qml.record("ear", set("cameraAside", true));
        // Pictures come on meanwhile: never video playback in between.
        set("watching", true);
        qml.record("pictures", moved());
        qml.record("pictures-state", call!(qml, "state"));
        qml.record("pictures-gone", set("cameraAside", false));

        // Loudspeaker, mic open: one after the other, switch dimmed.
        call!(qml, "defer");
        call!(qml, "deferRoute");
        qml.record("lent", set("cameraAside", true));
        qml.record("lent-route", call!(qml, "flushRoute"));
        qml.record("lent-update", call!(qml, "flush"));
        qml.record("lent-acquire", call!(qml, "flush"));
        qml.record("lent-state", call!(qml, "state"));
        call!(qml, "heal");
        qml.record("back", set("cameraAside", false));
        qml.record("back-state", call!(qml, "state"));

        // Call over on the page: route manager let go as well, once mic is shut.
        set("cameraAside", true);
        qml.record("over", set("talking", false));
        set("micOpen", false);
        qml.record("over-shut", call!(qml, "fire", "quieting"));
        set("cameraAside", false);

        // Headset: lent without the loudspeaker.
        set("talking", true);
        call!(qml, "fire", "settling");
        set("micOpen", true);
        call!(qml, "route", "headset", 1 | 8);
        call!(qml, "said");
        qml.record("headset", set("cameraAside", true));
        call!(qml, "route", "speaker", 1 | 4);
        qml.record("headset-gone", set("cameraAside", false));

        // No `speaker` there: set stays as it is, sound too.
        call!(qml, "routeFails");
        call!(qml, "said");
        qml.record("none", set("cameraAside", true));
        qml.record("none-state", call!(qml, "state"));
        qml.record("none-refused", call!(qml, "refused"));
        qml.record("none-gone", set("cameraAside", false));
        qml.record("none-gone-refused", call!(qml, "refused"));
        // Switch to loudspeaker under way meanwhile: done, without the loan.
        call!(qml, "choose", false);
        moved();
        set("cameraAside", true);
        set("speaker", true);
        qml.record("none-switch", moved());
        qml.record("none-switch-refused", call!(qml, "refused"));
        qml.record("none-switch-gone", set("cameraAside", false));
        // Switched to earpiece before the answer: nothing to lend, camera is free.
        call!(qml, "deferRoute");
        call!(qml, "choose", false);
        set("cameraAside", true);
        set("micOpen", false);
        call!(qml, "fire", "quieting");
        call!(qml, "flushRoute");
        qml.record("none-ear", call!(qml, "refused") + &call!(qml, "state"));

        // Call starts with the page still up.
        set("talking", false);
        set("micOpen", false);
        call!(qml, "fire", "quieting");
        call!(qml, "routeWorks");
        set("cameraAside", true);
        qml.record("start", set("talking", true));
        qml.record("start-refused", call!(qml, "refused"));

        // Said only once page is gone, or call over: camera is its own again.
        set("cameraAside", false);
        call!(qml, "routeFails");
        call!(qml, "deferRoute");
        set("cameraAside", true);
        set("cameraAside", false);
        call!(qml, "flushRoute");
        qml.record("late-refused", call!(qml, "refused"));
        call!(qml, "deferRoute");
        set("cameraAside", true);
        let over = || {
            set("talking", false);
            set("micOpen", false);
            call!(qml, "fire", "quieting");
        };
        over();
        call!(qml, "flushRoute");
        qml.record("over-refused", call!(qml, "refused"));
        set("talking", true);
        qml.record("next-refused", call!(qml, "refused"));
        over();
        qml.record("next-over-refused", call!(qml, "refused"));
    });
    probe.run();
    let route = |method: &str| format!("{method} speaker");
    let lent = "1|loud|speaker|ready|open|mic|still|fixed";
    let back = "1|loud|speaker|ready|open|mic|still|switchable";
    for (label, want) in [
        ("ear", String::new()),
        (
            "pictures",
            format!("{};{}", route("Enable"), changed(1, 5, false)),
        ),
        ("pictures-state", lent.into()),
        (
            "pictures-gone",
            format!("{};{}", changed(1, 7, true), route("Disable")),
        ),
        ("lent", route("Enable")),
        ("lent-route", "update 2 1 9 1 0 0 0 1234 aliencall 0".into()),
        ("lent-update", "acquire 3 1 10".into()),
        ("lent-acquire", String::new()),
        ("lent-state", lent.into()),
        (
            "back",
            format!("{};{}", changed(1, 11, true), route("Disable")),
        ),
        ("back-state", back.into()),
        ("over", String::new()),
        (
            "over-shut",
            let_go(1, 15).replace(";audio", ";Disable speaker;audio"),
        ),
        ("headset", changed(2, 24, false)),
        ("headset-gone", changed(2, 26, true)),
        ("none", route("Enable")),
        ("none-state", lent.replacen('1', "2", 1)),
        ("none-refused", "true".into()),
        ("none-gone", String::new()),
        ("none-gone-refused", "false".into()),
        (
            "none-switch",
            format!("{};{}", route("Enable"), changed(2, 34, true)),
        ),
        ("none-switch-refused", "true".into()),
        ("none-switch-gone", String::new()),
        (
            "none-ear",
            "false2|ear|earpiece|ready|shut|no-mic|switching|fixed".into(),
        ),
        (
            "start",
            format!(
                "{};{};{}",
                asked_after(2, 3, 45, true),
                route("Enable"),
                changed(3, 51, false)
            ),
        ),
        ("start-refused", "false".into()),
        ("late-refused", "false".into()),
        ("over-refused", "false".into()),
        ("next-refused", "true".into()),
        ("next-over-refused", "false".into()),
    ] {
        assert_eq!(probe.value(label), want, "{label}: {:?}", probe.steps());
    }
}

//! Voice message as drawn: loudness as bars, played ones lit, tap and drag that move playback,
//! length and not-heard mark beside it, and the shared player's side of a jump.
//!
//! Stub `Audio` and `Slider`: that a sideways drag wins over page and list, and how it looks,
//! only a phone shows.

// Qt harness: see qml_pages.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        id: probe
        width: 540; height: 960
        property string heard: ''

        QtObject {
            id: facts
            signal known(int account_id, int message_id, string bars, int duration_ms, bool heard)
            signal gone(int account_id, int message_id)
            function look(accountId, messageId, path, sent) {
                probe.heard += 'look:' + accountId + '/' + messageId + ':' + path + ':' + sent + ';'
            }
            function mark_heard(accountId, messageId) {
                probe.heard += 'mark:' + accountId + '/' + messageId + ';'
            }
        }
        QtObject {
            id: transcript
            property int state: 3
            property bool manual: false
            property int permille: 0
            property string text: 'So <b> & you'
            property string words: '[[0, 0], [3, 2000], [7, 2500], [9, 4000]]'
            property string language: 'en'
        }
        Item { id: list }
        Loader { id: sounds }
        Loader { id: wave }
        Loader { id: message }
        Connections {
            target: wave.item
            onJumped: probe.heard += 'jump:' + share.toFixed(2) + ';'
            onMoved: probe.heard += 'move:' + share.toFixed(2) + ';'
            onMenuRequested: probe.heard += 'menu;'
        }

        function find(node, name) {
            if (!node || node.objectName === name) { return node }
            for (var i = 0; node.children && i < node.children.length; i++) {
                var hit = find(node.children[i], name)
                if (hit) { return hit }
            }
            return null
        }
        function all(node, name, out) {
            for (var i = 0; node.children && i < node.children.length; i++) {
                if (node.children[i].objectName === name) { out.push(node.children[i]) }
                all(node.children[i], name, out)
            }
            return out
        }
        function said() { var was = heard; heard = ''; return was }
        function run(script) { return '' + eval(script) }

        // Waveform alone.
        function rest() { return find(wave.item, 'waveRest') }
        /// Picture's part of address.
        function asked(image, name) {
            return decodeURIComponent(('' + image.source).split(name + '=')[1].split('&')[0])
        }
        function litShare() {
            var lit = find(wave.item, 'waveLit')
            return lit ? (lit.width / wave.item.width).toFixed(1) : 'none'
        }
        function grip() { return find(wave.item, 'waveGrip') }
        function press(x) { grip().mouseX = x; grip().pressed({ x: x }) }
        function move(x) {
            grip().mouseX = x
            grip().drag.active = true
            grip().positionChanged({ x: x })
        }
        function cancel() { grip().canceled(); grip().drag.active = false }
        function release(x) {
            grip().released()
            grip().drag.active = false
        }

        // One message with sound.
        function shown() {
            var it = message.item
            return find(it, 'audioTime').text + '|' + (find(it, 'unheardDot').visible ? 'dot' : '-')
                   + '|' + (find(it, 'audioPlayButton').icon.source + '').split('-').pop()
                   + '|' + it.bars.length
        }
        function audio() { return sounds.item.player }
        function state() {
            return !audio() ? 'nothing'
                   : ['stopped', 'playing', 'paused'][audio().playbackState] + ' at '
                     + sounds.item.position + ', file at ' + audio().position
        }
    }
";

struct Probe(QmlEngine);

impl Probe {
    fn new() -> Self {
        // SAFETY: single thread; pre-Qt.
        unsafe { std::env::set_var("QT_QPA_PLATFORM", "offscreen") };
        let mut engine = QmlEngine::new();
        engine.add_import_path(QString::from(
            common::stubs_dir().to_string_lossy().into_owned(),
        ));
        piirit_shim::install_pictures(&engine);
        engine.load_data(QByteArray::from(PROBE_QML));
        Self(engine)
    }

    /// Value of a script run in the probe, as text.
    fn run(&mut self, script: &str) -> String {
        let answer = self
            .0
            .invoke_method("run".into(), &[QString::from(script).into()]);
        QString::from_qvariant(answer)
            .unwrap_or_default()
            .to_string()
    }

    fn with_wave(width: u32) -> Self {
        let mut probe = Self::new();
        let url = common::component_url("Waveform.qml");
        probe.run(&format!(
            "wave.setSource('{url}', {{ width: {width}, height: 100 }})"
        ));
        probe
    }

    /// Voice message 7 of profile 1, received at 1800000000.
    fn with_message(more: &str) -> Self {
        let mut probe = Self::new();
        let player = common::component_url("SoundPlayer.qml");
        let message = common::component_url("SoundAttachment.qml");
        probe.run(&format!(
            "sounds.setSource('{player}', {{ facts: facts }});
             message.setSource('{message}', {{ width: 400, accountId: 1, messageId: 7,
                filePath: '/a/7.aac', fileUrl: 'file:///a/7.aac', isVoice: true, ownLine: true,
                sentAt: 1800000000, player: sounds.item, owner: list }});
             {more}"
        ));
        probe
    }
}

#[test]
fn bars_are_one_picture_of_the_loudness_kept() {
    let mut probe = Probe::with_wave(400);
    assert_eq!(probe.run("asked(rest(), 'bars')"), "", "not a flat line");
    // 1: `Image.Ready`.
    assert_eq!(probe.run("rest().status"), "1");
    // Every character a bar may have gets through the address.
    let all: String = ('0'..='o').collect();
    probe.run(&format!("wave.item.bars = '{}'", all.replace('\\', r"\\")));
    assert_eq!(probe.run("asked(rest(), 'bars')"), all);
    assert_eq!(probe.run("rest().status"), "1");
    assert_eq!(
        probe.run("[rest().width, rest().height === wave.item.tall, rest().y * 2 + rest().height]"),
        "400,true,100",
        "not across, or not in the middle"
    );
    // Bubble's width has a fraction: no bar more than `count`.
    assert_eq!(probe.run("wave.item.width = 437.6; rest().width"), "437");
    assert_eq!(
        probe.run("wave.item.width = 0; rest().source"),
        "",
        "drawn before it has a size"
    );
}

#[test]
fn played_part_is_lit() {
    let mut probe = Probe::with_wave(400);
    assert_eq!(probe.run("litShare()"), "none", "costs something at rest");
    probe.run("wave.item.bars = '0Oo'; wave.item.draggable = true; wave.item.played = 0.5");
    assert_eq!(probe.run("litShare()"), "0.5");
    assert_eq!(
        probe.run(
            "var lit = find(wave.item, 'waveLit'); var over = lit.children[0];
             [lit.clip, lit.y === rest().y, over.width === rest().width, over.status,
              asked(over, 'bars'), asked(over, 'colour') !== asked(rest(), 'colour'),
              lit.width % wave.item.step]"
        ),
        "true,true,true,1,0Oo,true,0",
        "not the same bars in another colour, cut between two"
    );
}

#[test]
fn a_tap_jumps_and_only_a_playing_message_can_be_dragged() {
    let mut probe = Probe::with_wave(400);
    // At rest a sideways move is the page's: nothing here grabs it.
    assert_eq!(probe.run("grip() === null"), "true");
    assert_eq!(
        probe.run("wave.item.tap(100); wave.item.tap(900); said()"),
        "jump:0.25;jump:1.00;"
    );

    probe.run("wave.item.draggable = true; wave.item.played = 0.5");
    // Room to go on outwards from either end: relative drag starts anywhere.
    assert_eq!(
        probe.run("grip().drag.minimumX <= -400 && grip().drag.maximumX >= 800"),
        "true"
    );
    // Relative: grabbed far from the played end, moved by a quarter.
    assert_eq!(
        probe.run("press(20); move(20); move(120); wave.item.at.toFixed(2)"),
        "0.75"
    );
    assert_eq!(probe.run("said()"), "", "jumped under the finger");
    assert_eq!(
        probe.run("Math.abs(litShare() - 0.75) < 0.06"),
        "true",
        "bars do not follow the finger"
    );
    // A drag is no tap, whatever the slider reports.
    assert_eq!(
        probe.run("release(); grip().clicked({ x: 120 }); said()"),
        "move:0.75;"
    );
    // Plain tap on the playing one.
    assert_eq!(
        probe.run("press(100); release(); grip().clicked({ x: 100 }); said()"),
        "jump:0.25;"
    );
    // Taken away (scroll), or message ends under the finger: stays where it was.
    assert_eq!(
        probe.run("press(20); move(20); move(90); cancel(); said() + wave.item.dragging"),
        "false"
    );
    probe.run("press(20); move(20); move(90); wave.item.draggable = false");
    assert_eq!(probe.run("said() + wave.item.dragging"), "false");
    assert_eq!(
        probe.run("wave.item.draggable = true; grip().pressAndHold({ x: 1 }); said()"),
        "menu;"
    );
}

#[test]
fn length_and_not_heard_mark_follow_what_is_known() {
    let mut probe = Probe::with_message("");
    assert_eq!(probe.run("said()"), "look:1/7:/a/7.aac:1800000000;");
    assert_eq!(
        probe.run("shown()"),
        "|-|play|0",
        "marked before anyone asked"
    );
    // Another message's, another profile's.
    probe.run("facts.known(1, 8, 'oo', 5000, false); facts.known(2, 7, 'oo', 5000, false)");
    assert_eq!(probe.run("shown()"), "|-|play|0");
    probe.run("facts.known(1, 7, '0oo', 14200, false)");
    assert_eq!(probe.run("shown()"), "0:14|dot|play|3");

    // Own message, or a sound file: never marked.
    assert_eq!(
        probe.run("message.item.isOutgoing = true; shown()"),
        "0:14|-|play|3"
    );
    assert_eq!(
        probe.run("message.item.isOutgoing = false; message.item.isVoice = false; shown()"),
        "0:14|-|play|3"
    );
    probe.run("message.item.isVoice = true; facts.known(1, 7, '0oo', 14200, true)");
    assert_eq!(probe.run("shown()"), "0:14|-|play|3");

    // Row shows another message now: nothing of the last one stays.
    assert_eq!(
        probe.run("said(); message.item.messageId = 9; shown() + said()"),
        "|-|play|0look:1/9:/a/7.aac:1800000000;"
    );
    // Audio list fills its rows one role at a time: not asked before all is there.
    probe.run("message.item.sentAt = 0; message.item.messageId = 10");
    assert_eq!(probe.run("said()"), "");
    assert_eq!(
        probe.run("message.item.sentAt = 1800000300; said()"),
        "look:1/10:/a/7.aac:1800000300;"
    );
    // Not measurable: core's length.
    assert_eq!(
        probe.run("message.item.durationMs = 61000; shown()"),
        "1:01|-|play|0"
    );
}

#[test]
fn playing_moves_the_message_and_marks_it_heard() {
    let mut probe = Probe::with_message("facts.known(1, 7, '0oo', 14200, false); said()");
    let grip = "find(message.item, 'waveGrip') !== null";
    assert_eq!(
        probe.run(grip),
        "false",
        "page can't be swiped on it at rest"
    );
    probe.run("find(message.item, 'audioPlayButton').clicked()");
    assert_eq!(probe.run(grip), "true");
    assert_eq!(probe.run("said()"), "", "not heard yet: file loads");
    assert_eq!(probe.run("shown()"), "0:00 / 0:14|dot|pause|3");
    probe.run("audio().position = 6400; sounds.item.follow()");
    assert_eq!(probe.run("said()"), "mark:1/7;");
    assert_eq!(probe.run("shown()"), "0:06 / 0:14|dot|pause|3");
    assert_eq!(
        probe.run("Math.abs(message.item.position / 14200 - find(message.item, 'audioWave').played) < 0.001"),
        "true"
    );
    // Pausing is not hearing it again.
    probe.run("find(message.item, 'audioPlayButton').clicked()");
    assert_eq!(probe.run("said() + shown()"), "0:06 / 0:14|dot|play|3");
    // Time follows the finger.
    probe.run(
        "var w = find(message.item, 'audioWave'); w.grab(0);
         w.follow(w.width); shown()",
    );
    assert_eq!(probe.run("shown()"), "0:14 / 0:14|dot|play|3");
}

#[test]
fn only_sound_that_came_out_counts_as_heard() {
    let mut probe = Probe::with_message("facts.known(1, 7, '0oo', 14200, false); said()");
    let play = "sounds.item.stop(); find(message.item, 'audioPlayButton').clicked()";
    // App away: `Audio`'s own report. Or over before one.
    probe.run("sounds.item.watched = false");
    for heard in ["audio().position = 1000", "audio().status = 7"] {
        probe.run(play);
        assert_eq!(probe.run("said()"), "", "before {heard}");
        assert_eq!(
            probe.run(&format!("{heard}; said()")),
            "mark:1/7;",
            "{heard}"
        );
    }
    // Seen sooner than told: `Audio` reports about once a second.
    probe.run(&format!(
        "{play}; sounds.item.from = 900; audio().position = 300; sounds.item.from = 0"
    ));
    assert_eq!(probe.run("said()"), "");
    assert_eq!(probe.run("sounds.item.follow(); said()"), "mark:1/7;");
    // Damaged; on to another before it loaded, by tap or by a list's end.
    for unheard in [
        "audio().positionChanged(); audio().status = 8",
        "sounds.item.toggle(1, 8, 'file:///a/8.aac', list)",
        "sounds.item.release(list)",
    ] {
        probe.run(play);
        assert_eq!(probe.run(&format!("{unheard}; said()")), "", "{unheard}");
    }
    // Next one has its own mark.
    probe.run(&format!("{play}; audio().position = 900"));
    probe.run("sounds.item.toggle(1, 8, 'file:///a/8.aac', list); audio().position = 900");
    assert_eq!(probe.run("said()"), "mark:1/7;mark:1/8;");
    // Jump waits for the file too, and is no sound itself.
    probe.run("sounds.item.stop(); find(message.item, 'audioWave').jumped(0.5)");
    assert_eq!(probe.run("sounds.item.follow(); said()"), "");
    probe.run("audio().seekable = true");
    assert_eq!(probe.run("state()"), "playing at 7100, file at 7100");
    assert_eq!(probe.run("said()"), "");
    probe.run("sounds.item.toggle(1, 8, 'file:///a/8.aac', list); audio().position = 900");
    assert_eq!(probe.run("said()"), "mark:1/8;");
    probe.run("sounds.item.stop(); find(message.item, 'audioWave').jumped(0.5)");
    probe.run("audio().seekable = true; audio().position = 7200; audio().position = 7300");
    assert_eq!(probe.run("said()"), "mark:1/7;");
}

#[test]
fn nothing_starts_while_blocked() {
    let mut probe = Probe::with_message("sounds.item.blocked = true");
    probe.run("find(message.item, 'audioWave').jumped(0.5)");
    assert_eq!(probe.run("state()"), "nothing");
}

#[test]
fn a_jump_from_rest_waits_for_the_file() {
    let mut probe = Probe::with_message("facts.known(1, 7, '0oo', 10000, true); said()");
    probe.run("find(message.item, 'audioWave').jumped(0.5)");
    // Loading: shown there already, sound's own word does not pull it back.
    assert_eq!(probe.run("state()"), "playing at 5000, file at 0");
    assert_eq!(
        probe.run("audio().position = 90; sounds.item.follow(); state()"),
        "playing at 5000, file at 90"
    );
    probe.run("audio().seekable = true");
    assert_eq!(
        probe.run("sounds.item.follow(); state()"),
        "playing at 5000, file at 5000"
    );
    // Once: sound goes on from there.
    assert_eq!(
        probe.run("audio().position = 5400; sounds.item.follow(); state()"),
        "playing at 5400, file at 5400"
    );
    // Loaded: at once, also from pause.
    probe.run("audio().pause(); find(message.item, 'audioWave').jumped(0.1)");
    assert_eq!(probe.run("state()"), "playing at 1000, file at 1000");
}

#[test]
fn a_file_that_fails_at_once_leaves_nothing_behind() {
    let mut probe = Probe::with_message("facts.known(1, 7, '0oo', 10000, true)");
    probe.run(
        "sounds.item.playingChanged.connect(function() {
             if (sounds.item.playing) { audio().status = 8 } });
         sounds.item.playFrom(1, 7, 'file:///a/7.aac', list, 5000)",
    );
    assert_eq!(probe.run("state() + sounds.item.position"), "nothing0");
}

#[test]
fn a_jump_the_file_lost_is_asked_for_again() {
    let mut probe = Probe::with_message("facts.known(1, 7, '0oo', 10000, true)");
    probe.run("find(message.item, 'audioWave').jumped(0.5); audio().seekable = true");
    // MP3 on a phone: player's word first, then plays on from its start.
    probe.run("sounds.item.follow()");
    let plays_at = |at: u32| format!("audio().position = {at}; sounds.item.follow(); state()");
    assert_eq!(
        probe.run(&plays_at(80)),
        "playing at 5000, file at 80",
        "may still be on its way"
    );
    assert_eq!(
        probe.run("sounds.item.follow(); state()"),
        "playing at 5000, file at 80",
        "stands still: may still be on its way"
    );
    assert_eq!(probe.run(&plays_at(180)), "playing at 5000, file at 5000");
    // Once: a file that lands elsewhere is not pulled back for ever.
    probe.run(&plays_at(3000));
    assert_eq!(probe.run(&plays_at(3100)), "playing at 3100, file at 3100");
    // Next jump waits anew.
    probe.run("find(message.item, 'audioWave').jumped(0.6)");
    probe.run(&plays_at(70));
    probe.run("find(message.item, 'audioWave').jumped(0.7)");
    assert_eq!(probe.run(&plays_at(90)), "playing at 7000, file at 90");
    // One that arrived is left alone, wherever it goes on.
    probe.run("find(message.item, 'audioWave').jumped(0.8)");
    probe.run(&plays_at(7900));
    probe.run(&plays_at(200));
    assert_eq!(probe.run(&plays_at(300)), "playing at 300, file at 300");
}

#[test]
fn a_drag_moves_a_paused_message_and_leaves_it_paused() {
    let mut probe = Probe::with_message("facts.known(1, 7, '0oo', 10000, true)");
    probe.run("find(message.item, 'audioPlayButton').clicked(); audio().seekable = true");
    let drag = |share: f64| {
        format!(
            "var w = find(message.item, 'audioWave'); w.grab(0);
             w.follow(({share} - w.played) * w.width); w.letGo(); state()"
        )
    };
    assert_eq!(probe.run(&drag(0.5)), "playing at 5000, file at 5000");
    probe.run("audio().pause()");
    assert_eq!(probe.run(&drag(0.2)), "paused at 2000, file at 2000");
    assert_eq!(
        probe.run("find(message.item, 'audioPlayButton').clicked(); state()"),
        "playing at 2000, file at 2000"
    );
}

#[test]
fn a_tap_before_the_length_is_known_plays_from_the_start() {
    let mut probe = Probe::with_message("");
    probe.run("find(message.item, 'audioWave').tap(200)");
    assert_eq!(probe.run("state()"), "playing at 0, file at 0");
}

#[test]
fn another_message_starts_at_its_own_beginning() {
    let mut probe = Probe::with_message("facts.known(1, 7, '0oo', 10000, true)");
    probe.run("find(message.item, 'audioWave').jumped(0.5)");
    assert_eq!(
        probe.run("sounds.item.toggle(1, 77, 'file:///a/77.aac', list); state()"),
        "playing at 0, file at 0"
    );
    assert_eq!(
        probe.run("audio().seekable = true; state()"),
        "playing at 0, file at 0",
        "the first one's jump was still waiting"
    );
    // 7 deleted: not 77.
    assert_eq!(
        probe.run("facts.gone(1, 7); state()"),
        "playing at 0, file at 0"
    );
}

#[test]
fn a_file_that_cannot_jump_plays_from_its_start() {
    let mut probe = Probe::with_message("facts.known(1, 7, '0oo', 10000, true)");
    probe.run("find(message.item, 'audioWave').jumped(0.5); audio().position = 1100");
    assert_eq!(
        probe.run("sounds.item.follow(); state()"),
        "playing at 1100, file at 1100"
    );
}

#[test]
fn a_sound_that_ended_or_was_deleted_leaves_the_row_at_rest() {
    for ends in [
        "audio().status = 7",
        "audio().status = 8",
        "facts.gone(1, 7)",
    ] {
        let mut probe = Probe::with_message("facts.known(1, 7, '0oo', 14200, true)");
        probe.run("find(message.item, 'audioPlayButton').clicked()");
        // Others' end is not this one's; nor is a buffered file.
        probe.run("audio().status = 6; facts.gone(1, 77); facts.gone(2, 7); facts.gone(11, 7)");
        assert_eq!(probe.run("shown()"), "0:00 / 0:14|-|pause|3");
        probe.run(ends);
        assert_eq!(
            probe.run("shown() + ' ' + state()"),
            "0:14|-|play|3 nothing",
            "after {ends}"
        );
    }
}

#[test]
fn position_is_followed_only_while_seen_playing() {
    let mut probe = Probe::with_message("");
    let ticking = "var on = false; var kids = sounds.item.data;
        for (var i = 0; i < kids.length; i++) {
            if (kids[i].interval !== undefined) { on = kids[i].running } } on";
    probe.run("sounds.item.watched = true");
    assert_eq!(probe.run(ticking), "false", "at rest");
    probe.run("find(message.item, 'audioPlayButton').clicked()");
    assert_eq!(probe.run(ticking), "true", "playing");
    assert_eq!(
        probe.run(&format!("sounds.item.watched = false; {ticking}")),
        "false",
        "app in background"
    );
    probe.run("sounds.item.watched = true; audio().pause()");
    assert_eq!(probe.run(ticking), "false", "paused");
    // Phone paused it later on, app away.
    probe.run("sounds.item.watched = false; audio().position = 4200; sounds.item.watched = true");
    assert_eq!(probe.run("sounds.item.position"), "4200");
}

#[test]
fn words_said_so_far_are_lit() {
    let mut probe = Probe::with_message(
        "message.item.transcript = transcript; facts.known(1, 7, '0oo', 10000, true);
         sounds.item.watched = true",
    );
    // Label's markup, highlight colour as `[`: any other stays as it is.
    let text = "var label = find(message.item, 'transcriptText');
        (label.textFormat === Text.StyledText ? '' : 'raw ')
        + label.text.replace('<font color=\"#80c0ff\">', '[').replace('</font>', ']')";
    let at = |ms: u32| format!("audio().position = {ms}; sounds.item.follow(); {text}");
    // Sender's words stay words: escaped.
    let plain = "So &lt;b&gt; &amp; you";
    assert_eq!(probe.run(text), plain, "at rest");
    probe.run("sounds.item.toggle(1, 8, 'file:///a/8.aac', list)");
    assert_eq!(probe.run(&at(2100)), plain, "another one plays");
    probe.run("find(message.item, 'audioPlayButton').clicked()");
    for (ms, shown) in [
        (0, "[So ]&lt;b&gt; &amp; you"),
        (1999, "[So ]&lt;b&gt; &amp; you"),
        (2000, "[So &lt;b&gt; ]&amp; you"),
        (3999, "[So &lt;b&gt; &amp; ]you"),
        (9000, "[So &lt;b&gt; &amp; you]"),
    ] {
        assert_eq!(probe.run(&at(ms)), shown, "at {ms} ms");
    }
    let shown = probe.run(&at(2100));
    assert_eq!(
        probe.run(&format!("audio().pause(); {text}")),
        shown,
        "paused: where it stopped"
    );
    // Not done yet, or transcribed by an older version.
    for off in [
        "transcript.state = 2",
        "transcript.state = 3; transcript.words = ''",
    ] {
        assert_eq!(probe.run(&format!("{off}; {text}")), plain, "{off}");
    }
    probe.run("transcript.words = '[[0, 0]]'");
    assert_eq!(probe.run(text), "[So &lt;b&gt; &amp; you]");
    assert_eq!(probe.run(&format!("sounds.item.stop(); {text}")), plain);
}

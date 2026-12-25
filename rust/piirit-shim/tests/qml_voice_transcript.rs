//! Voice message transcript under its waveform: text, or why there is none, and one word that
//! acts on it, for every state. Refused ones have a second word; long ones fold.
//!
//! `VoiceTranscript.qml` alone vs stub Silica, driven by its plain properties. Wiring to
//! `Transcript`: `qml_transcript_wiring.rs`.

// Qt harness: see qml_pages.rs.
#![allow(unsafe_code, unused_unsafe, clippy::borrow_as_ptr, clippy::expect_used)]

use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    Item {
        width: 400
        height: 900
        property string asked: ''
        Loader { id: loader; width: 300 }

        function load(url) {
            loader.setSource(url, { width: 300 })
            if (loader.status !== Loader.Ready) { return 'load-failed' }
            loader.item.transcribeRequested.connect(function (anyLanguage) {
                asked += 'transcribe:' + anyLanguage + ';'
            })
            loader.item.transcribeSelectedRequested.connect(function () {
                asked += 'selected;'
            })
            loader.item.modelRequested.connect(function () { asked += 'model;' })
            loader.item.stopRequested.connect(function () { asked += 'stop;' })
            return 'ok'
        }
        // Fresh state, then the case's own values.
        function show(json) {
            var item = loader.item
            var base = {
                transcriptState: 0, manual: false, permille: 0, text: '',
                language: '', hasFile: true, modelState: 2, modelPermille: 0, selected: 'de',
                compact: false, unfolded: false,
                words: '', position: -1
            }
            var own = JSON.parse(json)
            for (var key in base) {
                item[key] = own[key] !== undefined ? own[key] : base[key]
            }
            item.actedAt = 0
            asked = ''
            return 'ok'
        }
        function findIn(node, name) {
            if (!node) { return null }
            if (node.objectName === name) { return node }
            var kids = node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = findIn(kids[i], name)
                if (hit) { return hit }
            }
            return null
        }
        function shownText(name) {
            var node = findIn(loader.item, name)
            if (!node) { return 'missing:' + name }
            return node.visible && node.height > 0 ? '' + node.text : '-'
        }
        function shown(name) {
            var node = findIn(loader.item, name)
            if (!node) { return 'missing:' + name }
            return node.visible && node.height > 0 ? 'yes' : 'no'
        }
        // Words drawn by anything but state line, transcript.
        function otherWords(node) {
            var known = ['transcriptStatus', 'transcriptText']
            var words = ''
            var kids = node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var kid = kids[i]
                if (known.indexOf(kid.objectName) < 0 && kid.visible && kid.height > 0
                        && typeof kid.text === 'string' && kid.text.length > 0) {
                    words += kid.text + ';'
                }
                words += otherWords(kid)
            }
            return words
        }
        // What the bubble says: drawn state, line, word, text, other words, Show all, any height.
        function drawn() {
            var item = loader.item
            return [item.drawn, shownText('transcriptStatus'),
                    item.actionText || '-', shownText('transcriptText'),
                    otherWords(item) || '-', shown('transcriptShowAll'), item.height > 0 ? 'high' : 'flat']
                .join('|')
        }
        function click(name) {
            var node = findIn(loader.item, name)
            if (!node) { return 'missing:' + name }
            node.clicked()
            return 'ok'
        }
        function act() { loader.item.act(); return 'ok' }
        function doubleTap() {
            show('{}')
            loader.item.act()
            loader.item.transcriptState = 1
            loader.item.manual = true
            loader.item.act()
            var twice = asked
            loader.item.actedAt -= 1000
            loader.item.act()
            return twice + '|' + asked
        }
        // Item as high as its last word's end, that one below state line.
        function selectedInside() {
            var button = findIn(loader.item, 'transcriptSelected')
            var line = findIn(loader.item, 'transcriptStatus')
            return '' + (button.y >= line.y + line.height
                         && button.y + button.height <= loader.item.height)
        }
        function tappable(name) { return '' + findIn(loader.item, name).enabled }
        function heard() { return asked }
        // Half of it said: same lines, same height.
        function lit() {
            var item = loader.item
            var before = fold() + ':' + item.height
            item.words = '[[0, 0], [' + item.text.indexOf('gas stove') + ', 1000]]'
            item.position = 500
            var label = findIn(item, 'transcriptText')
            return label.text.indexOf('</font>gas stove') > 0
                   ? (fold() + ':' + item.height === before ? 'same' : 'moved') : label.text
        }
        // Lines drawn, and whether more were cut.
        function fold() {
            var label = findIn(loader.item, 'transcriptText')
            return label.lineCount + ':' + label.truncated
        }
    }
";

const LONG: &str = "So the plan for the weekend is that we meet at the harbour at half past \
    seven, Bob brings the tent and the gas stove, Carol said she can take the car but only one \
    way, so somebody has to figure out how we get back on Sunday evening, and if it rains we go \
    to the museum instead, which opens at ten and has a café, and after that we can still take \
    the late ferry home if everyone agrees, otherwise we stay one more night at the camp site.";

#[test]
#[allow(clippy::too_many_lines)]
fn each_state_shows_its_line_and_its_button() {
    // SAFETY: single thread; pre-Qt.
    unsafe {
        std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    }

    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.load_data(QByteArray::from(PROBE_QML));

    let engine_ptr = std::ptr::addr_of_mut!(engine);
    let steps: common::Steps = common::Steps::default();

    macro_rules! call {
        ($name:expr $(, $arg:expr)*) => {{
            let result = (*engine_ptr).invoke_method(
                $name.into(),
                &[$(QVariant::from($arg)),*],
            );
            QString::from_qvariant(result).unwrap_or_default()
        }};
    }
    macro_rules! show {
        ($json:expr) => {
            call!("show", QString::from($json))
        };
    }

    let mut plan = common::Plan::default();

    let s = steps.clone();
    plan.after(1, move || unsafe {
        let url = QString::from(common::component_url("VoiceTranscript.qml"));
        common::record(&s, "load", call!("load", url));

        show!(r#"{"transcriptState": 0}"#);
        common::record(&s, "1-ready", call!("drawn"));
        call!("act");
        common::record(&s, "1-asked", call!("heard"));

        // Queued on its own, model there or not: tap runs it now.
        show!(r#"{"transcriptState": 1}"#);
        common::record(&s, "2-queued", call!("drawn"));
        call!("act");
        common::record(&s, "2-asked", call!("heard"));
        show!(r#"{"transcriptState": 1, "modelState": 3}"#);
        common::record(&s, "2-nomodel", call!("drawn"));

        show!(r#"{"transcriptState": 1, "manual": true}"#);
        common::record(&s, "4-manual", call!("drawn"));
        call!("act");
        common::record(&s, "4-asked", call!("heard"));
        show!(r#"{"transcriptState": 1, "manual": true, "modelState": 1, "modelPermille": 345}"#);
        common::record(&s, "5-model", call!("drawn"));

        show!(r#"{"transcriptState": 1, "manual": true, "modelState": 3}"#);
        common::record(&s, "5-nomodel", call!("drawn"));
        call!("act");
        common::record(&s, "5-asked", call!("heard"));

        show!(r#"{"transcriptState": 2, "permille": 0}"#);
        common::record(&s, "6-starting", call!("drawn"));
        // Engine's encoder steps before first words.
        show!(r#"{"transcriptState": 2, "permille": 9}"#);
        common::record(&s, "6-under-one", call!("drawn"));
        show!(r#"{"transcriptState": 2, "permille": 10}"#);
        common::record(&s, "6-one", call!("drawn"));
        show!(r#"{"transcriptState": 2, "permille": 404, "text": "Okay so about Saturday"}"#);
        common::record(&s, "6-running", call!("drawn"));
        call!("act");
        common::record(&s, "6-asked", call!("heard"));

        show!(r#"{"transcriptState": 3, "text": "Moi! Tuletko saunaan?", "language": "fi"}"#);
        common::record(&s, "7-done", call!("drawn"));
        show!(r#"{"transcriptState": 3, "text": "Running late.", "language": "en"}"#);
        common::record(&s, "7-done-own", call!("drawn"));

        show!(format!(
            r#"{{"transcriptState": 3, "text": "{LONG}", "language": "en"}}"#
        ));
        common::record(&s, "8-long", call!("drawn"));
        common::record(&s, "8-fold", call!("fold"));
        common::record(&s, "8-lit", call!("lit"));
        common::record(
            &s,
            "8-unfold",
            call!("click", QString::from("transcriptShowAll")),
        );
        common::record(&s, "8-unfolded", call!("drawn"));
        common::record(&s, "8-unfold-lines", call!("fold"));

        show!(r#"{"transcriptState": 5, "language": "es"}"#);
        common::record(&s, "9-other", call!("drawn"));
        common::record(&s, "9-inside", call!("selectedInside"));
        call!("act");
        common::record(&s, "9-asked", call!("heard"));
        common::record(
            &s,
            "9-selected-tap",
            call!("click", QString::from("transcriptSelected")),
        );
        common::record(&s, "9-selected-asked", call!("heard"));
        show!(r#"{"transcriptState": 5, "language": "es", "selected": "en,de"}"#);
        common::record(&s, "9-several", call!("drawn"));
        show!(r#"{"transcriptState": 5, "language": "es", "selected": "en,de,fi"}"#);
        common::record(&s, "9-many", call!("drawn"));
        // Greyed language: read badly, so only in selected one.
        show!(r#"{"transcriptState": 5, "language": "lt"}"#);
        common::record(&s, "9-greyed", call!("drawn"));
        call!("act");
        common::record(&s, "9-greyed-asked", call!("heard"));

        common::record(&s, "double-tap", call!("doubleTap"));
        show!(r#"{"transcriptState": 4}"#);
        common::record(&s, "10-nospeech", call!("drawn"));

        show!(r#"{"transcriptState": 6}"#);
        common::record(&s, "11-failed", call!("drawn"));
        call!("act");
        common::record(&s, "11-asked", call!("heard"));

        show!(r#"{"transcriptState": 3, "text": "Hidden.", "hasFile": false}"#);
        common::record(&s, "12-no-file", call!("drawn"));

        // Audio list: three lines, no "Show all", tap on text unfolds.
        show!(format!(
            r#"{{"transcriptState": 3, "text": "{LONG}", "language": "en", "compact": true}}"#
        ));
        common::record(&s, "list-long", call!("drawn"));
        common::record(&s, "list-fold", call!("fold"));
        common::record(
            &s,
            "list-tappable",
            call!("tappable", QString::from("transcriptTextArea")),
        );
        common::record(
            &s,
            "list-tap",
            call!("click", QString::from("transcriptTextArea")),
        );
        common::record(&s, "list-unfolded", call!("fold"));
        (*engine_ptr).quit();
    });

    plan.run();
    engine.exec();

    let steps = steps.borrow();
    let value = |label: &str| common::value_of(&steps, label).to_string();
    let context = format!("steps: {steps:?}");

    assert_eq!(
        value("load"),
        "ok",
        "the transcript did not load. {context}"
    );

    let cases = [
        ("1-ready", "ready|-|Transcribe|-|-|no|flat"),
        ("2-queued", "ready|-|Transcribe|-|-|no|flat"),
        ("2-nomodel", "ready|-|Transcribe|-|-|no|flat"),
        ("4-manual", "waiting|-|Waiting…|-|-|no|flat"),
        (
            "5-model",
            "waiting|Downloading the speech model… 34%|Waiting…|-|-|no|high",
        ),
        // #592: failed download.
        (
            "5-nomodel",
            "nomodel|The speech model could not be downloaded.|Try again|-|-|no|high",
        ),
        // #325: up to 30 s of sound, engine says 0 till it is done.
        ("6-starting", "running|-|Transcribing…|-|-|no|flat"),
        ("6-under-one", "running|-|Transcribing…|-|-|no|flat"),
        ("6-one", "running|-|Transcribing… 1%|-|-|no|flat"),
        (
            "6-running",
            "running|-|Transcribing… 40%|Okay so about Saturday|-|no|high",
        ),
        ("7-done", "done|-|-|Moi! Tuletko saunaan?|-|no|high"),
        ("7-done-own", "done|-|-|Running late.|-|no|high"),
        (
            "9-other",
            "other|This voice message seems to be in Español, which is not selected.|\
             Transcribe in Español|-|Transcribe in Deutsch;|no|high",
        ),
        (
            "9-several",
            "other|This voice message seems to be in Español, which is not selected.|\
             Transcribe in Español|-|Transcribe in English, Deutsch;|no|high",
        ),
        (
            "9-many",
            "other|This voice message seems to be in Español, which is not selected.|\
             Transcribe in Español|-|Transcribe in a selected language;|no|high",
        ),
        (
            "9-greyed",
            "other|This voice message seems to be in Lietuvių, which is not selected.|\
             Transcribe in Deutsch|-|-|no|high",
        ),
        (
            "10-nospeech",
            "nospeech|No speech was found in this voice message.|-|-|-|no|high",
        ),
        (
            "11-failed",
            "failed|This voice message could not be transcribed.|Try again|-|-|no|high",
        ),
        ("12-no-file", "hidden|-|-|-|-|no|flat"),
    ];
    for (label, expected) in cases {
        assert_eq!(
            value(label),
            expected,
            "state {label} does not draw as agreed \
             (drawn|line|word|text|other words|show all|height). {context}"
        );
    }

    assert_eq!(
        value("1-asked"),
        "transcribe:false;",
        "Transcribe did not ask for a transcription in the chosen languages. {context}"
    );
    assert_eq!(
        (value("2-asked"), value("4-asked"), value("6-asked")),
        (
            "transcribe:false;".to_string(),
            "stop;".to_string(),
            "stop;".to_string()
        ),
        "one queued on its own does not run now, or a tapped or running one does not stop. \
         {context}"
    );
    assert_eq!(
        value("5-asked"),
        "model;",
        "Try again did not ask for the model. {context}"
    );
    assert_eq!(
        (value("9-asked"), value("9-selected-asked")),
        (
            "transcribe:true;".to_string(),
            "transcribe:true;selected;".to_string()
        ),
        "the word did not skip the language check, or the line did not ask for the selected \
         language. {context}"
    );
    assert_eq!(
        value("9-inside"),
        "true",
        "the selected language covers the line above, or sticks out of the bubble. {context}"
    );
    assert_eq!(
        value("9-greyed-asked"),
        "selected;",
        "a badly read language is not transcribed in the selected one. {context}"
    );
    assert_eq!(
        value("11-asked"),
        "transcribe:false;",
        "Try again did not ask again. {context}"
    );

    let long = value("8-long");
    assert!(
        long.starts_with("done|-|-|") && long.ends_with("|yes|high"),
        "a long transcript in chat does not fold with Show all: {long}. {context}"
    );
    assert_eq!(
        value("8-fold"),
        "6:true",
        "a long transcript in chat is not cut at six lines. {context}"
    );
    assert_eq!(
        value("8-lit"),
        "same",
        "lit words change the size of the transcript. {context}"
    );
    assert_eq!(
        value("double-tap"),
        "transcribe:false;|transcribe:false;stop;",
        "a double tap on Transcribe takes it back, or a later tap does not. {context}"
    );
    let unfolded = value("8-unfolded");
    assert!(
        unfolded.ends_with("|no|high") && value("8-unfold-lines").ends_with(":false"),
        "Show all did not open the whole transcript in place: {unfolded}, {}. {context}",
        value("8-unfold-lines")
    );
    assert!(
        value("list-long").ends_with("|no|high"),
        "the Audio list offers Show all instead of a tap. {context}"
    );
    assert_eq!(
        value("list-fold"),
        "3:true",
        "a long transcript in the Audio list is not cut at three lines. {context}"
    );
    assert_eq!(
        value("list-tappable"),
        "true",
        "a folded transcript in the Audio list does not unfold on tap. {context}"
    );
    assert_eq!(
        value("list-tap"),
        "ok",
        "the Audio list's transcript could not be tapped. {context}"
    );
    assert!(
        value("list-unfolded").ends_with(":false"),
        "tapping a folded transcript in the Audio list did not unfold it. {context}"
    );
}

//! Sending a sticker: kept from a message, attach bar's icon once there is one, page of them, tap sends
//! as `Sticker`, hold deletes.
//!
//! Unseen: what Silica draws, hold on a real tile, icon's look.

#![allow(clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

mod common;

use common::probe::{call, Probe, Qml};

const PROBE_QML: &str = r"
    import QtQuick 2.4
    import Sailfish.Silica 1.0
    import Piirit 1.0
    Item {
        id: probe
        property string pickedPaths: ''
        property QtObject pageStack: QtObject {
            property string log: ''
            property var currentPage: null
            function push(page, properties) {
                log += 'push:' + ('' + page).split('/').pop() + '|'
                probe.pushed = properties || null
                return probe.picker
            }
            function pushAttached() { return null }
            function nextPage() { return null }
            function previousPage() { return null }
            function pop() { log += 'pop|' }
        }
        property var pushed: null
        property QtObject picker: QtObject { signal picked(string path) }
        StickerCollection { id: collection; account_id: 1 }
        Loader { id: loader }
        function loadPage(url, chat) {
            loader.setSource(url, { accountId: 1, chatId: chat, status: PageStatus.Activating })
            if (loader.status !== Loader.Ready) { return 'load-failed' }
            loader.item.status = PageStatus.Active
            return 'ok'
        }
        function loadStickers(url) {
            loader.setSource(url, { stickers: collection })
            if (loader.status !== Loader.Ready) { return 'load-failed' }
            loader.item.picked.connect(function (path) { pickedPaths += path + '|' })
            return 'ok'
        }
        function loadPicture(url, file, kept) {
            loader.setSource(url, kept ? { fileUrl: file, stickers: collection } : { fileUrl: file })
            return loader.status === Loader.Ready ? 'ok' : 'load-failed'
        }
        function findAll(node, name, out) {
            if (!node) { return out }
            if (node.objectName === name && out.indexOf(node) === -1) { out.push(node) }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) { findAll(kids[i], name, out) }
            if (node.contentItem && node.contentItem !== node) {
                findAll(node.contentItem, name, out)
            }
            if (node.pullDownMenu) { findAll(node.pullDownMenu, name, out) }
            return out
        }
        function find(name) { return findAll(loader.item, name, [])[0] || null }
        function get(name, property) {
            var item = find(name)
            return item ? '' + item[property] : 'missing:' + name
        }
        function tap(name) {
            var item = find(name)
            if (!item) { return 'missing:' + name }
            item.clicked()
            return 'ok'
        }
        function pickFromBar() { find('attachBar').picked('sticker'); return 'ok' }
        function reload() { collection.reload(); return 'ok' }
        function kept() { return '' + collection.count }
        function keep(url) { find('messageList').stickerRequested(url); return 'ok' }
        function pick(path) { picker.picked(path); return 'ok' }
        function type(text) { find('messageField').text = text; return 'ok' }
        // Shared video still shrinking, goes out once done; then given up.
        function offeredWhileWaiting() {
            loader.item.sendWhenReady = true
            var seen = find('attachBar').stickersAvailable
            loader.item.sendWhenReady = false
            return seen + ':' + find('attachBar').stickersAvailable
        }
        function send() { loader.item.sendCurrentText(); return 'ok' }
        function quote(id) { find('messages').quoted_message_id = id; return 'ok' }
        function own(property) { return '' + loader.item[property] }
        function handed() { return '' + (probe.pushed.stickers === find('stickers')) }
        function openPicture(url, kind) {
            loader.item.openAttachment(url, 'a.png', kind, 0)
            return '' + (probe.pushed.stickers === find('stickers'))
        }
        function stackLog() { var was = pageStack.log; pageStack.log = ''; return was }
        function pickedSoFar() { return pickedPaths }

        // Tiles by place; `delegate` order is Qt's own. No window: nothing else lays grid out.
        function tiles() {
            find('stickerGrid').forceLayout()
            var found = findAll(loader.item, 'sticker', [])
            found.sort(function (a, b) { return a.y - b.y || a.x - b.x })
            return found
        }
        function drawn() {
            return tiles().map(function (tile) {
                var picture = findAll(tile, 'stickerPicture', [])[0]
                return ('' + picture.source).split('/').pop() + ':'
                       + (picture.status === Image.Ready)
            }).join(' ')
        }
        function tapTile(at) { tiles()[at].clicked(); return 'ok' }
        function deleteTile(at) {
            findAll(tiles()[at].menu, 'deleteSticker', [])[0].clicked()
            return 'ok'
        }
        function spareTile(at) { findAll(tiles()[at], 'stickerRemorse', [])[0].tap(); return 'ok' }
        function countdown(at) {
            var remorse = findAll(tiles()[at], 'stickerRemorse', [])[0]
            return '' + (remorse !== undefined && remorse.active)
        }
        // Countdown covers whole tile; words on one line (two don't fit, seen on a phone), or icon.
        function countdownBox(at) {
            var remorse = findAll(tiles()[at], 'stickerRemorse', [])[0]
            return (remorse.width === tiles()[at].contentWidth) + ':' + remorse.text
                   + ':' + (remorse.horizontalAlignment === Text.AlignLeft)
                   + ':' + (findAll(remorse, 'wordlessCountdown', [])[0].visible ? 'icon' : '')
                   + ':' + remorse.cancelText
        }
        TextMetrics { id: undo; font.pixelSize: Theme.fontSizeExtraSmall; text: 'Undo' }
        // New tiles, as after scrolling away and back, `spare` px wider than short words need.
        function rebuild(spare) {
            var grid = find('stickerGrid')
            loader.item.width = 4 * (Math.ceil(undo.advanceWidth) + 4 * Theme.paddingMedium
                                     - Theme.horizontalPageMargin + spare)
            var rows = grid.model
            grid.model = null
            grid.model = rows
            return 'ok'
        }
        function setDelay(ms) { find('doomedStickers').delay = ms; return 'ok' }
        function status(value) { loader.item.status = value; return 'ok' }
        function leaving() { return PageStatus.Deactivating }
        function onScreen() { return PageStatus.Active }
        property var marked: null
        function mark(at) { marked = tiles()[at]; return 'ok' }
        function stillThere(at) { return '' + (marked === tiles()[at]) }
    }
";

/// Sticker file, `age` seconds old.
fn sticker(folder: &Path, name: &str, shade: u8, age: u64) -> PathBuf {
    std::fs::create_dir_all(folder).expect("create pack");
    let path = folder.join(name);
    std::fs::write(&path, common::bmp(4, 3, |_, _| (shade, 40, 40))).expect("write sticker");
    let made = SystemTime::now()
        .checked_sub(Duration::from_secs(age))
        .expect("a time");
    std::fs::File::options()
        .write(true)
        .open(&path)
        .and_then(|file| file.set_modified(made))
        .expect("age sticker");
    path
}

/// Until `done`; running out of tries fails here, not at a later assert.
#[track_caller]
fn wait(probe: &mut Probe, done: impl Fn(&Qml) -> bool + 'static) {
    let line = std::panic::Location::caller().line();
    probe.until(1, 20, move |qml, last| {
        let there = done(qml);
        assert!(there || !last, "line {line}: never came");
        there
    });
}

fn files_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// What `send_msg` was given, null fields left out.
fn sends(probe: &Probe) -> Vec<Value> {
    probe
        .calls()
        .into_iter()
        .filter(|(method, _)| method == "send_msg" || method == "misc_send_msg")
        .map(|(_, params)| params)
        .collect()
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_kept_sticker_is_sent_from_the_bar_and_leaves_the_typed_text() {
    let mut probe = Probe::new("stickers-send");
    let temp = probe.temp().to_owned();
    let gate = temp.join("send-gate");
    probe = probe
        .env("PIIRIT_FAKE_SEND_GATE", &gate)
        .env("XDG_CACHE_HOME", temp.join("cache"))
        .core()
        .stubs()
        .load(PROBE_QML)
        .start();
    let tree = common::qml_tree_without_enter_key();
    let page = common::page_url_in(&tree, "ConversationPage.qml");
    let source = sticker(&temp.join("blobs"), "cat face.jpg", 200, 0);
    let url = format!("file://{}", source.display());
    let pack = temp.join("accounts/1/stickers/saved");
    let kept = pack.join("cat face.jpg").display().to_string();

    wait(&mut probe, |qml| common::ready(qml.core()));
    probe.after(0, move |qml| {
        qml.record("load", call!(qml, "loadPage", page, 1));
    });
    let keep = url.clone();
    probe.after(1, move |qml| {
        qml.record(
            "bar-before",
            call!(qml, "get", "attachBar", "stickersAvailable"),
        );
        call!(qml, "keep", keep.as_str());
    });
    wait(&mut probe, |qml| {
        call!(qml, "get", "attachBar", "stickersAvailable") == "true"
    });
    let again = url.clone();
    probe.after(0, move |qml| {
        qml.record("said", call!(qml, "get", "notice", "text"));
        call!(qml, "keep", again.as_str());
    });
    let listed = pack.clone();
    probe.after(1, move |qml| {
        qml.record("kept-twice", files_in(&listed).join(" "));
        qml.record("error", call!(qml, "own", "errorMessage"));
        call!(qml, "type", "half a thought");
        call!(qml, "quote", 7);
        qml.record("tap", call!(qml, "pickFromBar"));
        qml.record("pushed", call!(qml, "stackLog"));
        qml.record("handed", call!(qml, "handed"));
    });
    let path = kept.clone();
    probe.after(0, move |qml| {
        // Page below the picker.
        let leaving = qml.ask("leaving", &[]);
        call!(qml, "status", leaving);
        call!(qml, "pick", path.as_str());
    });
    wait(&mut probe, |qml| {
        call!(qml, "get", "messages", "sending") == "false"
    });
    let other = pack;
    probe.after(1, move |qml| {
        qml.record("bar-while-waiting", call!(qml, "offeredWhileWaiting"));
        qml.record("newest", call!(qml, "own", "newestWanted"));
        qml.record("field", call!(qml, "get", "messageField", "text"));
        qml.record("quote", call!(qml, "get", "messages", "quoted_message_id"));
        // Another chat adds one, this page comes back.
        sticker(&other, "other.png", 9, 0);
        let active = qml.ask("onScreen", &[]);
        call!(qml, "status", active);
        std::fs::write(&gate, b"").expect("shut gate");
        call!(qml, "send");
        qml.record(
            "bar-while-sending",
            call!(qml, "get", "attachBar", "stickersAvailable"),
        );
        std::fs::remove_file(&gate).expect("open gate");
    });
    wait(&mut probe, |qml| {
        call!(qml, "get", "attachBar", "stickersAvailable") == "true"
    });
    wait(&mut probe, |qml| {
        call!(qml, "get", "stickers", "count") == "2"
    });
    let opened = url;
    probe.after(0, move |qml| {
        qml.record(
            "sticker-page",
            call!(qml, "openPicture", opened.as_str(), "Sticker"),
        );
    });
    probe.run();

    for (label, expected, why) in [
        ("load", "ok", "chat page does not load"),
        ("bar-before", "false", "bar offers stickers, none kept"),
        ("said", "Saved", "keeping a sticker says nothing"),
        ("kept-twice", "cat face.jpg", "same sticker is there twice"),
        ("error", "", "keeping it twice is an error"),
        ("tap", "ok", "page has no attach bar"),
        (
            "pushed",
            "push:StickersPage.qml|",
            "bar's sticker opens another page",
        ),
        ("handed", "true", "page shows another collection"),
        ("field", "half a thought", "sticker took the typed text"),
        ("quote", "0", "reply stays on after the sticker took it"),
        ("newest", "true", "sent sticker may be out of sight"),
        (
            "bar-while-waiting",
            "false:true",
            "a shared video may go out while a sticker is picked, and the sticker be lost",
        ),
        (
            "bar-while-sending",
            "false",
            "sticker picked while a message is going out would be lost",
        ),
        ("sticker-page", "true", "large view can't keep the sticker"),
    ] {
        assert_eq!(probe.value(label), expected, "{label}: {why}");
    }
    let sent = sends(&probe);
    assert_eq!(sent.len(), 2, "sticker, then text: {sent:?}");
    let message = sent
        .first()
        .and_then(|params| params.get(2))
        .expect("a message");
    for (field, expected) in [
        ("viewtype", json!("Sticker")),
        ("file", json!(kept)),
        ("filename", json!("cat face.jpg")),
        ("quotedMessageId", json!(7)),
    ] {
        assert_eq!(message.get(field), Some(&expected), "{field}: {message}");
    }
    assert!(
        message.get("text").map_or(true, Value::is_null),
        "typed text went along: {message}"
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn the_page_shows_every_kind_newest_first_picks_once_and_deletes() {
    let mut probe = Probe::new("stickers-page").core().stubs().load(PROBE_QML);
    let folder = probe.temp().join("accounts/1/stickers");
    // Pack of another client, kind core's own listing leaves out.
    sticker(&folder.join("Cats"), "old #1.jpg", 10, 300);
    sticker(&folder.join("saved"), "b.webp", 20, 200);
    let newest = sticker(&folder.join("saved"), "c.png", 30, 100);
    probe = probe.start();
    let page = common::page_url("StickersPage.qml");

    wait(&mut probe, |qml| common::ready(qml.core()));
    probe.after(0, |qml| {
        call!(qml, "reload");
    });
    wait(&mut probe, |qml| call!(qml, "kept") == "3");
    probe.after(0, move |qml| {
        qml.record("load", call!(qml, "loadStickers", page));
    });
    wait(&mut probe, |qml| !call!(qml, "drawn").contains("false"));
    probe.after(0, |qml| {
        qml.record("drawn", call!(qml, "drawn"));
        // One taken back, one left to run.
        call!(qml, "mark", 2);
        call!(qml, "setDelay", 200);
        call!(qml, "deleteTile", 0);
        call!(qml, "deleteTile", 1);
        qml.record("countdown", call!(qml, "countdown", 1));
        qml.record("countdown-box", call!(qml, "countdownBox", 1));
        qml.record("waiting", call!(qml, "kept"));
        call!(qml, "tapTile", 1);
        qml.record("tap-on-going", call!(qml, "pickedSoFar"));
        call!(qml, "spareTile", 0);
    });
    wait(&mut probe, |qml| call!(qml, "kept") == "2");
    wait(&mut probe, |qml| !call!(qml, "drawn").contains("false"));
    probe.after(0, |qml| {
        qml.record("after-delete", call!(qml, "drawn"));
        qml.record("same-tile", call!(qml, "stillThere", 1));
        call!(qml, "tapTile", 0);
        call!(qml, "tapTile", 1);
        qml.record("picked", call!(qml, "pickedSoFar"));
        qml.record("left", call!(qml, "stackLog"));
        // Leaving cuts the wait short.
        call!(qml, "setDelay", 60_000);
        call!(qml, "deleteTile", 0);
        call!(qml, "deleteTile", 1);
        call!(qml, "rebuild", 0);
        qml.record("rebuilt", call!(qml, "countdown", 1));
        qml.record("countdown-short", call!(qml, "countdownBox", 1));
        call!(qml, "rebuild", -1);
        qml.record("countdown-narrow", call!(qml, "countdownBox", 1));
        let leaving = qml.ask("leaving", &[]);
        call!(qml, "status", leaving);
    });
    wait(&mut probe, |qml| call!(qml, "kept") == "0");
    probe.run();

    for (label, expected, why) in [
        ("load", "ok", "page does not load"),
        (
            "drawn",
            "c.png:true b.webp:true old %231.jpg:true",
            "wrong stickers, order, or not drawn",
        ),
        ("countdown", "true", "no countdown over the deleted one"),
        (
            "countdown-box",
            "true::true::Tap to cancel",
            "countdown's words don't fit its tile",
        ),
        ("rebuilt", "true", "no countdown on a tile scrolled back"),
        (
            "countdown-short",
            "true::true::Undo",
            "an icon where the short word fits",
        ),
        (
            "countdown-narrow",
            "true::true:icon:",
            "words cut off where an icon should stand",
        ),
        ("waiting", "3", "deleted before the countdown ran out"),
        ("tap-on-going", "", "a sticker on its way out was sent"),
        (
            "after-delete",
            "c.png:true old %231.jpg:true",
            "wrong one deleted, or the spared one went",
        ),
        ("same-tile", "true", "deleting one rebuilds the whole page"),
        ("picked", &format!("{}|", newest.display()), "not one pick"),
        ("left", "pop|", "picking does not leave the page once"),
    ] {
        assert_eq!(probe.value(label), expected, "{label}: {why}");
    }
    assert_eq!(
        files_in(&folder.join("saved")).len() + files_in(&folder.join("Cats")).len(),
        0,
        "asked deletions did not happen on leaving"
    );
}

#[test]
fn the_page_closes_once_its_last_sticker_is_gone() {
    let mut probe = Probe::new("stickers-last").core().stubs().load(PROBE_QML);
    sticker(
        &probe.temp().join("accounts/1/stickers/saved"),
        "a.png",
        1,
        0,
    );
    probe = probe.start();
    let page = common::page_url("StickersPage.qml");
    wait(&mut probe, |qml| common::ready(qml.core()));
    probe.after(0, |qml| {
        call!(qml, "reload");
    });
    wait(&mut probe, |qml| call!(qml, "kept") == "1");
    probe.after(0, move |qml| {
        qml.record("load", call!(qml, "loadStickers", page));
        call!(qml, "setDelay", 10);
        call!(qml, "deleteTile", 0);
        qml.record("before", call!(qml, "stackLog"));
    });
    wait(&mut probe, |qml| call!(qml, "kept") == "0");
    probe.after(0, |qml| qml.record("after", call!(qml, "stackLog")));
    probe.run();
    assert_eq!(probe.value("load"), "ok");
    assert_eq!(probe.value("before"), "");
    assert_eq!(probe.value("after"), "pop|", "empty page stays open");
}

#[test]
fn only_a_sticker_s_large_view_offers_to_keep_it() {
    let mut probe = Probe::new("stickers-pulley").core().stubs().load(PROBE_QML);
    let source = sticker(&probe.temp().join("blobs"), "a b.png", 1, 0);
    let pack = probe.temp().join("accounts/1/stickers/saved");
    probe = probe.start();
    let url = format!("file://{}", source.display());
    let page = common::page_url("PicturePage.qml");
    let (page2, url2) = (page.clone(), url.clone());
    wait(&mut probe, |qml| common::ready(qml.core()));
    probe.after(0, move |qml| {
        qml.record(
            "load",
            call!(qml, "loadPicture", page.as_str(), url.as_str(), false),
        );
        qml.record("photo", call!(qml, "get", "addSticker", "visible"));
        let gone = format!("{url}.gone");
        call!(qml, "loadPicture", page.as_str(), gone.as_str(), true);
        call!(qml, "tap", "addSticker");
    });
    wait(&mut probe, |qml| {
        !call!(qml, "get", "failure", "text").is_empty()
    });
    probe.after(0, move |qml| {
        call!(qml, "loadPicture", page2.as_str(), url2.as_str(), true);
        qml.record("sticker", call!(qml, "get", "addSticker", "visible"));
        call!(qml, "tap", "addSticker");
    });
    wait(&mut probe, |qml| call!(qml, "kept") == "1");
    probe.run();
    assert_eq!(probe.value("load"), "ok");
    assert_eq!(probe.value("photo"), "false", "a photo offered as sticker");
    assert_eq!(probe.value("sticker"), "true", "a sticker can't be kept");
    assert_eq!(files_in(&pack), ["a b.png"]);
}

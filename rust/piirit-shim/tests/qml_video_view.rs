//! Video in viewer when app is left (#565), and one the phone can't show (#566). Player is a stub
//! answering as Qt's does: whether sound stops and picture comes back are device questions.

#![allow(clippy::expect_used)]

use piirit_shim::DeltaChatCore;
use qmetaobject::*;

mod common;

const PROBE_QML: &str = r"
    import QtQuick 2.0
    import Sailfish.Silica 1.0
    Item {
        property int refusals: 0
        Loader { id: loader; width: 540; height: 960 }
        function find(node, name) {
            if (node.objectName === name) { return node }
            var kids = node.data !== undefined ? node.data : node.children
            for (var i = 0; kids && i < kids.length; i++) {
                var hit = kids[i] ? find(kids[i], name) : null
                if (hit) { return hit }
            }
            return null
        }
        function of(name) { return find(loader.item, name) }
        function open(url) {
            loader.setSource('', {})
            loader.setSource(url, { fileUrl: 'file:///tmp/clip.mp4', appActive: true })
            loader.item.refused.connect(function () { refusals += 1 })
            refusals = 0
            of('playButton').clicked()
            return of('player')
        }
        /// Player's state (1 playing, 2 paused): in front, away, back; paused by reader, away,
        /// back (a seek draws frame anew); then slide swiped off while away.
        function leaving(url) {
            var player = open(url)
            var said = []
            function note() { said.push(player.playbackState) }
            function away(yes) { loader.item.appActive = !yes; note() }
            note(); away(true); away(false)
            of('playButton').clicked()
            player.position = 4000
            note(); away(true); away(false)
            said.push(player.position, player.seeks)
            of('playButton').clicked()
            loader.item.appActive = false
            loader.item.active = false
            loader.item.appActive = true
            note()
            return said.join(',')
        }
        /// Call paused video before app went; over, Qt plays on by itself, app still away.
        function resumed(url) {
            var player = open(url)
            player.playbackState = 2
            loader.item.appActive = false
            player.playbackState = 1
            var away = player.playbackState
            loader.item.appActive = true
            return away + ',' + player.playbackState
        }
        /// Player refuses file: InvalidMedia (8), stopped.
        function refused(url) {
            var player = open(url)
            player.stop()
            player.status = 8
            return [of('poster').visible, player.source == '', refusals].join(',')
        }
        /// No decoder for picture: sound runs. Said once, sound goes on; ordinary one: nothing.
        function soundOnly(url, hasVideo, error, frames) {
            var player = open(url)
            player.hasVideo = hasVideo
            player.error = error
            if (!frames) { of('videoOutput').sourceRect = Qt.rect(0, 0, 0, 0) }
            var before = refusals
            player.position = 1000
            player.position = 2000
            return [before, refusals, player.playbackState].join(',')
        }
        function gif(url) {
            loader.setSource('', {})
            loader.setSource(url, { fileUrl: 'file:///tmp/a.gif', viewType: 'Gif', appActive: true })
            var movie = of('fullAnimation')
            var front = movie.playing
            loader.item.appActive = false
            return front + ',' + movie.playing
        }
        /// In a call: paused, not played, and why. After it: played.
        property QtObject appWindow: QtObject {
            property bool callBusy: false
            property int told: 0
            function sayNoSound() { told += 1 }
        }
        function inCall(url) {
            var player = open(url)
            var said = []
            function tap(busy) {
                appWindow.callBusy = busy
                of('playButton').clicked()
                said.push(player.playbackState, appWindow.told)
            }
            tap(true); tap(true); tap(false)
            // Plays when a call comes; then platform starts it again; then app left and back.
            appWindow.callBusy = true
            said.push(player.playbackState)
            player.playbackState = 1
            said.push(player.playbackState)
            appWindow.callBusy = false
            player.playbackState = 1
            loader.item.appActive = false
            appWindow.callBusy = true
            // Not even for a moment: stream opens.
            var changes = 0
            player.playbackStateChanged.connect(function () { changes += 1 })
            loader.item.appActive = true
            said.push(player.playbackState, changes)
            appWindow.callBusy = false
            return said.join(',')
        }
        /// Whole viewer: words over the video.
        function viewer(url) {
            loader.setSource('', {})
            loader.setSource(url, { accountId: 1, chatId: 1, messageId: 9, viewType: 'Video',
                                    fileUrl: 'file:///tmp/clip.mp4', status: PageStatus.Active })
            of('playButton').clicked()
            of('player').status = 8
            return of('viewerFailure').text
        }
    }
";

#[test]
fn a_video_stops_when_the_app_is_left_and_says_when_it_cannot_be_shown() {
    let temp = common::temp_tree("qml-video-view");
    std::env::set_var("QT_QPA_PLATFORM", "offscreen");
    std::env::set_var("XDG_CACHE_HOME", temp.join("cache"));
    piirit_shim::register_qml_types();
    let core_box = QObjectBox::new(DeltaChatCore::default());
    let mut engine = QmlEngine::new();
    engine.add_import_path(QString::from(
        common::stubs_dir().to_string_lossy().into_owned(),
    ));
    engine.set_object_property("core".into(), core_box.pinned());
    engine.load_data(QByteArray::from(PROBE_QML));
    let mut call = |name: &str, args: &[QVariant]| {
        QString::from_qvariant(engine.invoke_method(name.into(), args))
            .unwrap_or_default()
            .to_string()
    };
    let view: QVariant = QString::from(common::component_url("VideoView.qml")).into();

    assert_eq!(
        call("leaving", std::slice::from_ref(&view)),
        "1,2,1,2,2,2,3999,1,2"
    );
    // Back to still frame, file out, said once.
    assert_eq!(call("refused", std::slice::from_ref(&view)), "true,true,1");
    assert_eq!(call("resumed", std::slice::from_ref(&view)), "2,1");
    assert_eq!(
        call("inCall", std::slice::from_ref(&view)),
        "2,1,2,2,1,2,2,2,2,0",
        "a video plays into the call"
    );
    // `hasVideo`, error (2: format), frames. Last two: sound without decoder; frame yet to come.
    for (has_video, error, frames, said) in [
        (false, 0, false, "0,1,1"),
        (true, 2, false, "0,1,1"),
        (true, 0, true, "0,0,1"),
        (true, 2, true, "0,0,1"),
        (true, 0, false, "0,0,1"),
    ] {
        let args = [view.clone(), has_video.into(), error.into(), frames.into()];
        assert_eq!(
            call("soundOnly", &args),
            said,
            "{has_video} {error} {frames}"
        );
    }

    let picture = QString::from(common::component_url("PictureView.qml"));
    assert_eq!(call("gif", &[picture.into()]), "true,false");

    let gallery = QString::from(common::page_url("GalleryPage.qml"));
    assert_eq!(
        call("viewer", &[gallery.into()]),
        "This phone cannot show this video."
    );
}

import QtQuick 2.0

/*
 * App's one sound: voice messages and audio files, in chats and Audio pages. Rows come and go as
 * list scrolls, so they only show it.
 */
Item {
    id: root

    /// Message's sound here (`keyOf`); "" none.
    property string key: ""
    property int messageId: 0
    /// List it was started from; leaving that ends it.
    property Item owner: null
    /// Nothing starts: recording would pick it up, call would talk over it.
    property bool blocked: false
    /// Asked to play while blocked.
    signal refused()
    onBlockedChanged: {
        if (root.blocked) {
            root.stop()
            teardown.stop()
        } else {
            teardown.restart()
        }
    }

    /// `SoundOutput` of `key`, and those done with.
    property Item output: null
    property var ended: []
    /// `Audio`; null none.
    readonly property QtObject player: root.output ? root.output.player : null
    /// Shapes, heard marks (`SoundFacts`); null (tests, not loaded): none.
    property QtObject facts: null

    /// Playing, not paused. 1: `Audio.PlayingState`; enum not declarable in headless stub.
    readonly property bool playing: root.player !== null && root.player.playbackState === 1
    /// ms; 0 unknown.
    readonly property int duration: root.player !== null ? root.player.duration : 0
    /// ms, followed while reader sees it: `Audio` itself reports about once a second.
    property int position: 0
    property bool watched: Qt.application.state === Qt.ApplicationActive
    /// Jump not taken yet, file still loading; -1 none.
    property int wanted: -1

    /// Marked as heard once sound moves, not on tap: file may be damaged, or reader on to
    /// another before it loads.
    property bool begun: false
    /// ms sound starts at: a jump moves position too.
    property int from: 0
    /// Jump asked of player, not yet seen to arrive at `from`.
    property bool landing: false
    /// Where player was instead, ms; -1 not seen yet.
    property int astray: -1
    property int accountId: 0
    function noteHeard() {
        if (!root.begun) {
            root.begun = true
            if (root.facts !== null) {
                root.facts.mark_heard(root.accountId, root.messageId)
            }
        }
    }

    function keyOf(accountId, messageId, source) {
        return accountId + "/" + messageId + "/" + source
    }

    /// Play from start, or pause, go on. Another message's ends.
    function toggle(accountId, messageId, source, owner) {
        if (root.blocked) {
            root.refused()
            return
        }
        root.take(accountId, messageId, source, owner)
        if (root.playing) {
            root.player.pause()
        } else {
            root.player.play()
        }
    }

    /// Play from `ms`. Another message's ends.
    function playFrom(accountId, messageId, source, owner, ms) {
        if (root.blocked) {
            root.refused()
            return
        }
        root.take(accountId, messageId, source, owner)
        root.player.play()
        // File missing: stopped already.
        if (root.player !== null) {
            root.moveTo(ms)
        }
    }

    /// Current sound goes on from `ms`; paused stays paused.
    function moveTo(ms) {
        root.wanted = Math.max(0, Math.round(ms))
        root.position = root.wanted
        root.jump()
    }

    function take(accountId, messageId, source, owner) {
        var key = root.keyOf(accountId, messageId, source)
        if (root.key !== key) {
            root.stop()
            root.key = key
            root.accountId = accountId
            root.messageId = messageId
            // By URL: QtMultimedia loads on first play, not at app start.
            var made = Qt.createComponent(Qt.resolvedUrl("SoundOutput.qml"))
            root.output = made.createObject(root, { source: source })
        }
        root.owner = owner
        teardown.restart()
    }

    function stop() {
        if (root.output) {
            // At its end or broken (7, 8), still reported as playing: pause would load it again.
            if (root.playing && root.player.status < 7) {
                root.player.pause()
            }
            root.ended = root.ended.concat(root.output)
            root.output = null
            teardown.restart()
        }
        root.key = ""
        root.messageId = 0
        root.owner = null
        root.wanted = -1
        root.position = 0
        root.begun = false
        root.from = 0
    }

    /// List goes.
    function release(owner) {
        if (root.owner === owner) {
            root.stop()
        }
    }

    /// Message goes.
    function dropMessage(messageId) {
        if (root.messageId === messageId) {
            root.stop()
        }
    }

    function jump() {
        if (root.wanted >= 0 && root.player.seekable) {
            root.from = root.wanted
            root.landing = true
            root.astray = -1
            root.player.seek(root.wanted)
            root.wanted = -1
        }
    }

    function follow() {
        // Over a second in and still not seekable: never will be.
        if (root.wanted >= 0 && root.player.position > 1000) {
            root.wanted = -1
        }
        if (root.wanted < 0 && root.landed()) {
            root.position = root.player.position
            root.noteProgress()
        }
    }

    /// Last jump arrived. MP3 may lose one asked while it loads and play on from its start: asked
    /// again, once, as a file may never land close.
    function landed() {
        var at = root.player.position
        // `from` itself: player's promise, no sound yet.
        if (!root.landing || (at > root.from - 500 && at !== root.from)) {
            root.landing = false
            return true
        }
        if (root.astray >= 0 && at > root.astray) {
            root.landing = false
            root.player.seek(root.from)
        }
        root.astray = at
        return false
    }

    function noteProgress() {
        if (root.player.position > root.from) {
            root.noteHeard()
        }
    }

    // Player taken down waits for phone's sound service, app with it; OnePlus 6's is stuck for
    // some 4 s after every other start, busy again after recording. Paused till no sound or
    // recording started or ended for a while.
    Timer {
        id: teardown
        objectName: "teardown"
        interval: 6000
        onTriggered: {
            root.ended.forEach(function (output) { output.destroy() })
            root.ended = []
        }
    }

    Connections {
        target: root.player
        // Qt 5.6 handler syntax; see WelcomePage.qml.
        onSeekableChanged: root.jump()
        // App away: no timer.
        onPositionChanged: root.noteProgress()
        // 7 = EndOfMedia, 8 = InvalidMedia: row at rest again.
        onStatusChanged: {
            // Shorter than a position report.
            if (root.player.status === 7) {
                root.noteHeard()
            }
            if (root.player.status === 7 || root.player.status === 8) {
                root.stop()
            }
        }
    }

    // Paused from outside (call, other player) while app was away.
    onWatchedChanged: {
        if (root.watched && root.player !== null) {
            root.follow()
        }
    }

    Timer {
        interval: 100
        repeat: true
        triggeredOnStart: true
        running: root.playing && root.watched
        onTriggered: root.follow()
    }

    Connections {
        target: root.facts
        // Deleted by its sender too.
        onGone: {
            if (root.key.indexOf(account_id + "/" + message_id + "/") === 0) {
                root.stop()
            }
        }
    }
}

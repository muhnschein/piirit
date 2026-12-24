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
    onBlockedChanged: {
        if (root.blocked) {
            root.stop()
        }
    }

    /// `Audio`; null none.
    readonly property QtObject player: output.item ? output.item.player : null

    function keyOf(accountId, messageId, source) {
        return accountId + "/" + messageId + "/" + source
    }

    /// Play from start, or pause, go on. Another message's ends.
    function toggle(accountId, messageId, source, owner) {
        if (root.blocked) {
            return
        }
        var key = root.keyOf(accountId, messageId, source)
        root.owner = owner
        if (root.key !== key) {
            root.stop()
            root.key = key
            root.messageId = messageId
            root.owner = owner
            // By URL: QtMultimedia loads on first play, not at app start.
            output.setSource(Qt.resolvedUrl("SoundOutput.qml"), { source: source })
        }
        // 1: `Audio.PlayingState`; enum not declarable in headless stub.
        if (root.player.playbackState === 1) {
            root.player.pause()
        } else {
            root.player.play()
        }
    }

    function stop() {
        output.setSource("")
        root.key = ""
        root.messageId = 0
        root.owner = null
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

    Loader { id: output }
}

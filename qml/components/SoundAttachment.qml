import QtQuick 2.0
import Sailfish.Silica 1.0
// Not `Format`: Silica's.
import "../js/Format.js" as AppFormat

/*
 * Voice message or sound file: play button, waveform, transcript. Shows `SoundPlayer`'s state,
 * plays nothing itself. Its small print (length, Transcribe) is a `SoundLine`: bubble puts that
 * beside the time. Bindings, not Column: see AttachmentPreview.
 */
Item {
    id: root

    property int accountId: 0
    property int messageId: 0
    property string filePath: ""
    property url fileUrl
    property string fileName: ""
    property bool isVoice: false
    property bool isOutgoing: false
    /// Unix seconds.
    property double sentAt: 0
    /// Core's length, ms; often 0.
    property int durationMs: 0

    /// App-wide `SoundPlayer`; null (tests, loaded alone): nothing plays.
    property QtObject player: null
    /// List this row is in.
    property Item owner: null
    /// Message's `Transcript`; null: not transcribed.
    property QtObject transcript: null
    /// App-wide `Transcriber`.
    property QtObject transcriber: null
    property bool compactTranscript: false
    /// Draws its own `SoundLine`: no bubble footer here (Audio list).
    property bool ownLine: false

    /// Long press on own control: row menu.
    signal menuRequested()

    /// Playing or paused.
    readonly property bool current: root.player !== null
                                    && root.player.key === root.player.keyOf(
                                           root.accountId, root.messageId, root.fileUrl)

    // `SoundFacts.known`'s answer; until then not marked unheard, waveform flat.
    readonly property QtObject facts: root.player !== null ? root.player.facts : null
    property string bars: ""
    property int measuredMs: 0
    property bool heard: true

    /// File's own length first: core has a sender's word, player an estimate.
    readonly property int duration: root.measuredMs > 0 ? root.measuredMs
                                    : root.current && root.player.duration > 0
                                      ? root.player.duration : root.durationMs
    /// Playback as shown: under the finger while dragged.
    readonly property int position: wave.dragging ? wave.at * root.duration
                                    : !root.current ? 0
                                    : root.duration > 0
                                      ? Math.min(root.player.position, root.duration)
                                      : root.player.position

    /// Received voice message never played on this phone.
    readonly property bool unheard: root.isVoice && !root.isOutgoing && !root.heard
    /// "0:14", or "0:06 / 0:14" once played; blank while unknown.
    readonly property string lengthText: {
        var length = root.duration > 0 ? AppFormat.clock(root.duration) : ""
        if (!root.current) {
            return length
        }
        return AppFormat.clock(root.position) + (length.length > 0 ? " / " + length : "")
    }
    /// Sound file's name; a voice message has none worth showing.
    readonly property string title: root.isVoice ? "" : root.fileName
    /// Transcribe and its states; "" none.
    readonly property string actionText: voiceText.actionText
    function act() {
        voiceText.act()
    }

    /// Row's message: its fields change on rebind.
    readonly property string asking: root.accountId + "/" + root.messageId + "/" + root.sentAt
                                     + "/" + root.filePath
    property bool ready: false
    function look() {
        // Audio list fills its rows one role at a time.
        if (!root.ready || root.facts === null || root.messageId === 0 || root.sentAt === 0) {
            return
        }
        root.bars = ""
        root.measuredMs = 0
        root.heard = true
        root.facts.look(root.accountId, root.messageId, root.filePath, root.sentAt)
    }
    onAskingChanged: root.look()
    onFactsChanged: root.look()
    Component.onCompleted: {
        root.ready = true
        root.look()
    }

    Connections {
        target: root.facts
        // Qt 5.6 handler syntax; see WelcomePage.qml.
        onKnown: {
            if (account_id === root.accountId && message_id === root.messageId) {
                root.bars = bars
                root.measuredMs = duration_ms
                root.heard = heard
            }
        }
    }

    height: voiceText.y + voiceText.height + line.height

    IconButton {
        id: playButton
        objectName: "audioPlayButton"
        icon.source: root.current && root.player.playing ? "image://theme/icon-m-pause"
                                                         : "image://theme/icon-m-play"
        onClicked: {
            if (root.player !== null) {
                root.player.toggle(root.accountId, root.messageId, root.fileUrl,
                                   root.owner)
            }
        }
        onPressAndHold: root.menuRequested()
    }

    Waveform {
        id: wave
        objectName: "audioWave"
        x: playButton.width + Theme.paddingMedium
        width: parent.width - x
        height: playButton.height
        bars: root.bars
        played: root.duration > 0 ? root.position / root.duration : 0
        draggable: root.current && root.duration > 0
        onJumped: {
            // Length unknown: from start.
            if (root.player !== null) {
                root.player.playFrom(root.accountId, root.messageId, root.fileUrl,
                                     root.owner, share * root.duration)
            }
        }
        onMoved: root.player.moveTo(share * root.duration)
        onMenuRequested: root.menuRequested()
    }

    VoiceTranscript {
        id: voiceText
        objectName: "voiceTranscript"
        readonly property QtObject source: root.transcript
        y: playButton.height
        width: parent.width
        hasFile: voiceText.source !== null
        transcriptState: voiceText.source !== null ? voiceText.source.state : 0
        manual: voiceText.source !== null && voiceText.source.manual === true
        permille: voiceText.source !== null ? voiceText.source.permille : 0
        text: voiceText.source !== null ? voiceText.source.text : ""
        words: voiceText.source !== null ? voiceText.source.words : ""
        position: root.current ? root.position : -1
        language: voiceText.source !== null ? voiceText.source.language : ""
        modelState: root.transcriber !== null ? root.transcriber.model_state : 0
        modelPermille: root.transcriber !== null ? root.transcriber.model_permille : 0
        selected: root.transcriber !== null ? root.transcriber.languages : ""
        compact: root.compactTranscript
        onTranscribeRequested: voiceText.source.transcribe(anyLanguage)
        onTranscribeSelectedRequested: voiceText.source.transcribe_selected()
        onModelRequested: root.transcriber.download_model()
        onStopRequested: voiceText.source.cancel()
    }

    Loader {
        id: line
        active: root.ownLine
        y: voiceText.y + voiceText.height
        width: parent.width
        height: line.item ? line.item.height : 0
        sourceComponent: SoundLine { sound: root }
    }
}

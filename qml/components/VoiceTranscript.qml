import QtQuick 2.0
import Sailfish.Silica 1.0
import "../js/Emoji.js" as Emoji
import "../js/Speech.js" as Speech
import "../js/Transcription.js" as Transcription

/*
 * Voice message's transcript under its player: text, or in a line why there is none. What can
 * be done about it is `actionText`, drawn by `SoundLine`. Plain properties: parent binds them
 * from `Transcript`; tests set each. Bindings, not Column: see AttachmentPreview.
 */
Item {
    id: root

    /// `Transcript.state`: 0 none, 1 queued, 2 running, 3 done, 4 no speech,
    /// 5 other language, 6 failed.
    property int transcriptState: 0
    /// Queued or run by a tap.
    property bool manual: false
    /// Running: 0..1000.
    property int permille: 0
    /// Done: transcript; running: text so far. From the sender's voice: plain.
    property string text: ""
    /// `Transcript.words`.
    property string words: ""
    /// Playing or paused: ms into sound; else -1.
    property int position: -1
    /// Done: spoken language; other language: detected one. Whisper code.
    property string language: ""
    /// Voice file on phone.
    property bool hasFile: false
    /// `Transcriber.model_state`: 1 downloading, 3 download failed.
    property int modelState: 0
    /// Downloading: 0..1000.
    property int modelPermille: 0
    /// `Transcriber.languages`.
    property string selected: ""
    /// Audio list: folds to three lines, tap unfolds. Chat: six, "Show all".
    property bool compact: false

    /// Queue now; `anyLanguage` skips language check.
    signal transcribeRequested(bool anyLanguage)
    /// Queue now, as spoken in a selected language.
    signal transcribeSelectedRequested()
    /// Download model again, for one queued by a tap.
    signal modelRequested()
    signal stopRequested()

    /// Drawn state: hidden, ready, waiting, nomodel, running, done, nospeech, other, failed.
    readonly property string drawn: {
        if (!root.hasFile) {
            return "hidden"
        }
        switch (root.transcriptState) {
        case 0:
            return "ready"
        case 1:
            // Queued on its own (charger, backlog): reader has nothing to wait for, tap does it.
            return !root.manual ? "ready" : root.modelState === 3 ? "nomodel" : "waiting"
        case 2:
            return "running"
        case 3:
            return "done"
        case 4:
            return "nospeech"
        case 5:
            return "other"
        case 6:
            return "failed"
        default:
            return "hidden"
        }
    }

    /// Unfolded by tap.
    property bool unfolded: false
    readonly property int foldLines: root.compact ? 3 : 6

    readonly property bool showsText: (root.drawn === "done" || root.drawn === "running")
                                      && root.text.length > 0

    /// Said so far: characters of `text`, by whole words.
    readonly property int said: {
        if (root.position < 0 || root.drawn !== "done" || root.starts.length === 0) {
            return 0
        }
        // First word still to come.
        var from = 0
        var to = root.starts.length
        while (from < to) {
            var middle = (from + to) >> 1
            if (root.starts[middle][1] <= root.position) {
                from = middle + 1
            } else {
                to = middle
            }
        }
        return from < root.starts.length ? root.starts[from][0] : root.text.length
    }
    /// Read for the message that plays only.
    readonly property bool followed: root.position >= 0 && root.words.length > 0
    readonly property var starts: root.followed ? JSON.parse(root.words) : []

    /// Detected language's own name.
    readonly property string languageName:
        Speech.nameOf(root.language, Qt.locale(root.language).nativeLanguageName)

    /// Detected language could be picked; not one the engine reads badly.
    readonly property bool readable: Speech.isAvailable(root.language)
    /// Refused for its language: names of the selected ones, detection is often wrong on short
    /// messages.
    readonly property var selectedNames:
        root.drawn === "other"
        ? Speech.readAgainIn(root.transcriptState, root.language, root.selected) : []

    /// Why there is no text.
    readonly property string status: {
        switch (root.drawn) {
        case "other":
            //: %1 is a language's own name, such as "Svenska".
            return qsTr("This voice message seems to be in %1, which is not selected.")
                .arg(root.languageName)
        case "nospeech":
            return qsTr("No speech was found in this voice message.")
        case "waiting":
            //: %1 is a percentage of the speech model downloaded so far.
            return root.modelState !== 1 ? "" : qsTr("Downloading the speech model… %1%")
                .arg(Math.floor(root.modelPermille / 10))
        case "nomodel":
            return qsTr("The speech model could not be downloaded.")
        case "failed":
            return qsTr("This voice message could not be transcribed.")
        default:
            return ""
        }
    }

    readonly property string actionText: {
        switch (root.drawn) {
        case "ready":
            //: Below a voice message: turns it into text on the phone.
            return qsTr("Transcribe")
        case "waiting":
            //: Below a voice message that is transcribed later; a tap takes it back.
            return qsTr("Waiting…")
        case "running":
            // Engine counts per 30 s decoded: shorter message has no number to show.
            if (root.permille < 10) {
                //: Under a voice message while the phone turns it into text.
                return qsTr("Transcribing…")
            }
            //: %1 is how much of the voice message is transcribed, as a percentage.
            return qsTr("Transcribing… %1%").arg(Math.floor(root.permille / 10))
        case "other":
            return root.readable ? Transcription.transcribeIn([root.languageName])
                   : root.selectedNames.length > 0
                     ? Transcription.transcribeIn(root.selectedNames) : ""
        case "nomodel":
        case "failed":
            return qsTr("Try again")
        default:
            return ""
        }
    }

    /// Last tap that was no stop, ms: second tap of a double one must not take it back.
    property double actedAt: 0

    /// `actionText` tapped.
    function act() {
        if (root.drawn === "waiting" || root.drawn === "running") {
            if (Date.now() - root.actedAt > 500) {
                root.stopRequested()
            }
            return
        }
        root.actedAt = Date.now()
        if (root.drawn === "nomodel") {
            root.modelRequested()
        } else if (root.drawn === "other" && !root.readable) {
            root.transcribeSelectedRequested()
        } else if (root.actionText.length > 0) {
            root.transcribeRequested(root.drawn === "other")
        }
    }

    // Gap below only under something: line or footer follows.
    height: selectedArea.y + selectedArea.height
            + (root.showsText || statusLabel.shown ? Theme.paddingSmall : 0)

    // Folded transcript; in Audio list a tap unfolds.
    BackgroundItem {
        id: textArea
        objectName: "transcriptTextArea"
        width: parent.width
        visible: root.showsText
        enabled: root.compact && transcriptText.truncated && !root.unfolded
        height: root.showsText ? transcriptText.height : 0
        onClicked: root.unfolded = true

        Label {
            id: transcriptText
            objectName: "transcriptText"
            width: parent.width
            wrapMode: Text.Wrap
            truncationMode: TruncationMode.Elide
            maximumLineCount: root.unfolded ? 100000 : root.foldLines
            color: root.drawn === "running" ? Theme.secondaryColor : Theme.primaryColor
            // Words of the sender's voice: never markup, so escaped. Always styled: a format that
            // changes with the text would parse one as the other in between.
            textFormat: Text.StyledText
            text: !root.showsText ? "" : root.said === 0 ? Emoji.escaped(root.text)
                  : "<font color=\"" + Theme.highlightColor + "\">"
                    + Emoji.escaped(root.text.substring(0, root.said)) + "</font>"
                    + Emoji.escaped(root.text.substring(root.said))
        }
    }

    BackgroundItem {
        id: showAll
        objectName: "transcriptShowAll"
        readonly property bool shown: root.showsText && !root.compact && !root.unfolded
                                      && transcriptText.truncated
        y: textArea.y + textArea.height
        width: parent.width
        visible: showAll.shown
        height: showAll.shown ? showAllLabel.implicitHeight + Theme.paddingSmall : 0
        onClicked: root.unfolded = true

        Label {
            id: showAllLabel
            anchors.bottom: parent.bottom
            font.pixelSize: Theme.fontSizeExtraSmall
            color: Theme.highlightColor
            //: Under a long transcript cut short: shows the rest.
            text: qsTr("Show all")
        }
    }

    Label {
        id: statusLabel
        objectName: "transcriptStatus"
        readonly property bool shown: root.status.length > 0
        y: showAll.y + showAll.height
        width: parent.width
        visible: statusLabel.shown
        height: statusLabel.shown ? implicitHeight : 0
        wrapMode: Text.Wrap
        font.pixelSize: Theme.fontSizeExtraSmall
        color: Theme.secondaryColor
        textFormat: Text.PlainText
        text: root.status
    }

    // `actionText` is the detected language; this, the reader's.
    BackgroundItem {
        id: selectedArea
        objectName: "transcriptSelected"
        readonly property bool shown: root.readable && root.selectedNames.length > 0
        y: statusLabel.y + statusLabel.height
        width: parent.width
        visible: selectedArea.shown
        height: selectedArea.shown ? selectedLabel.implicitHeight + Theme.paddingSmall : 0
        onClicked: root.transcribeSelectedRequested()

        Label {
            id: selectedLabel
            objectName: "transcriptSelectedText"
            anchors.bottom: parent.bottom
            width: parent.width
            truncationMode: TruncationMode.Fade
            font.pixelSize: Theme.fontSizeExtraSmall
            color: Theme.highlightColor
            textFormat: Text.PlainText
            text: selectedArea.shown ? Transcription.transcribeIn(root.selectedNames) : ""
        }
    }
}

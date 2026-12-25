import QtQuick 2.0
import Sailfish.Silica 1.0
import "../js/Errors.js" as Errors

/*
 * What went wrong, as stock Messages: plain centred text, wrapped (core's words run long).
 * Page's content must end above it. Short notices: Silica's Notice. Page clears on `dismissed`.
 */
Item {
    id: root

    property string text: ""
    // "error" or "info": severity.
    property string tone: "error"
    /// Over a picture or camera: dark behind the words.
    property bool overPicture: false
    // Test objectName; two per page clash.
    property string labelObjectName: "errorLabel"
    // Auto-clear seconds; 0 keeps.
    property int timeout: 8
    signal dismissed()

    readonly property color toneColor: root.tone === "error" ? Theme.errorColor
                                                             : Theme.highlightColor

    /// Show briefly. For cases lacking page state.
    function show(message) {
        root.text = message
        // Restart: onTextChanged skips repeats, which then vanish.
        if (root.text.length > 0 && root.timeout > 0) {
            fade.restart()
        }
    }

    width: parent ? parent.width : 0
    height: root.text.length > 0 ? label.implicitHeight + 2 * Theme.paddingMedium : 0
    visible: root.text.length > 0

    onTextChanged: root.rewind()
    // Bound beside text: either may change first.
    onTimeoutChanged: root.rewind()

    function rewind() {
        if (root.text.length > 0 && root.timeout > 0) {
            fade.restart()
        } else {
            fade.stop()
        }
    }

    Rectangle {
        objectName: "textBackdrop"
        anchors.fill: parent
        visible: root.overPicture
        color: Qt.rgba(0, 0, 0, 0.6)
    }

    Label {
        id: label
        objectName: root.labelObjectName
        anchors {
            left: parent.left
            right: parent.right
            verticalCenter: parent.verticalCenter
            leftMargin: Theme.horizontalPageMargin
            rightMargin: Theme.horizontalPageMargin
        }
        horizontalAlignment: Text.AlignHCenter
        textFormat: Text.PlainText
        text: Errors.words(root.text)
        color: root.toneColor
        font.pixelSize: Theme.fontSizeSmall
        wrapMode: Text.Wrap
        // Relay's answer may be a whole web page.
        maximumLineCount: 10
        elide: Text.ElideRight
    }

    MouseArea {
        anchors.fill: parent
        onClicked: root.dismissed()
    }

    Timer {
        id: fade
        interval: root.timeout * 1000
        onTriggered: root.dismissed()
    }
}

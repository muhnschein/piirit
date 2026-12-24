import QtQuick 2.0
import Sailfish.Silica 1.0
import "."

/*
 * Chat gets reader's location live: on top row, beside pinned message or alone. Tap: page opens
 * dialog that stops it. Own file so it loads and tests alone (ConversationPage won't headless).
 */
BackgroundItem {
    id: root

    /// Chat gets location now.
    property bool sharing: false
    /// Sharing ends then, Unix seconds; 0 unknown.
    property double until: 0
    /// Sharing, but no position going out (LocationFeed.qml).
    property bool stalled: false
    /// Beside pinned message: as narrow as its words, right; else whole row.
    property bool compact: false
    property real rowWidth: 0
    /// Ms since epoch; tests set it.
    property double now: Clock.now

    // Own flag: `visible` goes false under another page (MessageDelegate).
    readonly property bool shown: root.sharing
    /// Minutes under an hour, rounded up; hours after, nearest. Empty: end unknown.
    readonly property string leftText: {
        var left = root.until - root.now / 1000
        if (root.until <= 0) {
            return ""
        }
        if (left < 3600) {
            var minutes = Math.max(1, Math.ceil(left / 60))
            return root.compact
                   //: Time until live location sharing ends, under an hour, beside a pin: shortest
                   //: form for minutes.
                   ? qsTr("%1 min").arg(minutes)
                   //: Time until live location sharing ends, under an hour, after "Sharing
                   //: location · ". Shortest form for minutes: it shares one line on a phone.
                   : qsTr("%1 min left").arg(minutes)
        }
        var hours = Math.round(left / 3600)
        return root.compact
               //: Time until live location sharing ends, an hour or more, beside a pin: shortest
               //: form for hours.
               ? qsTr("%1 h").arg(hours)
               //: Time until live location sharing ends, an hour or more, after "Sharing
               //: location · ". Shortest form for hours: it shares one line on a phone.
               : qsTr("%1 h left").arg(hours)
    }
    readonly property color ink: root.stalled ? Theme.errorColor : Theme.highlightColor

    visible: root.shown
    x: root.rowWidth - width
    width: root.compact ? Math.min(root.rowWidth / 2,
                                   label.x + label.implicitWidth + Theme.horizontalPageMargin)
                        : root.rowWidth
    height: root.shown ? Theme.itemSizeExtraSmall : 0

    Image {
        id: pin
        x: root.compact ? 0 : Theme.horizontalPageMargin
        anchors.verticalCenter: parent.verticalCenter
        width: Theme.iconSizeSmall
        height: Theme.iconSizeSmall
        source: "image://theme/icon-m-location?" + root.ink
    }

    // Time never cut: words fade before it.
    Label {
        id: label
        objectName: "sharingLabel"
        x: pin.x + pin.width + Theme.paddingSmall
        anchors.verticalCenter: parent.verticalCenter
        width: Math.min(implicitWidth,
                        root.width - x - timeLeft.width - Theme.horizontalPageMargin)
        truncationMode: TruncationMode.Fade
        font.pixelSize: Theme.fontSizeSmall
        color: root.ink
        textFormat: Text.PlainText
        text: root.stalled
              ? (root.compact
                 //: Live location on, but the phone hands no position: nothing goes out. Beside a
                 //: location mark; shortest form.
                 ? qsTr("Not sent")
                 //: Live location on, but the phone hands no position: nothing goes out.
                 : qsTr("Location is not being sent"))
              : root.compact ? root.leftText
              //: On top of a chat that gets the reader's location live; time left follows, as in
              //: "Sharing location · 42 min left".
              : qsTr("Sharing location")
    }

    Label {
        id: timeLeft
        objectName: "sharingLeft"
        x: label.x + label.width
        anchors.verticalCenter: parent.verticalCenter
        font.pixelSize: Theme.fontSizeSmall
        color: root.ink
        textFormat: Text.PlainText
        text: root.stalled || root.compact || root.leftText.length === 0 ? ""
              : " · " + root.leftText
    }
}

import QtQuick 2.0
import Sailfish.Silica 1.0
import "../js/Emoji.js" as Emoji

/*
 * PageHeader layout, PlainText label, for peer-chosen titles: PageHeader lacks
 * textFormat, so `<img src=...>` in a name would fetch (a network tell). Emoji:
 * escaped StyledText, Twemoji (Emoji.js). Keeps PageHeader's height; second
 * line (e.g. "7 members") only if it fits.
 */
Item {
    id: root

    /// Shown as written, emoji as pictures.
    property string title

    /// Line under title, as written; empty none.
    property alias subtitle: subtitleLabel.text

    /// Drawn like PageHeader's forward header.
    property bool interactive: false

    /// Title with emoji pictures, or "" for plain.
    readonly property string emojiTitle: Emoji.inText(root.title, false,
                                                      titleLabel.font.pixelSize,
                                                      "", Emoji.nameSaturation)

    /// Second line drawn: set, and room for it.
    readonly property bool showsSubtitle:
        subtitleLabel.text.length > 0
        && titleLabel.height + subtitleLabel.height <= Theme.itemSizeLarge

    /// Page upright, notch at its top. Landscape: Silica clears it.
    property bool portrait: false

    /// Top of page that call's line covers, notch's strip (CallStage.qml).
    readonly property real _covered:
        root.portrait && typeof appWindow !== "undefined" && appWindow.callLineCovers > 0
        ? appWindow.callLineCovers : root._centredY

    /// Lines centred, as with no notch.
    readonly property real _centredY:
        Math.floor((Theme.itemSizeLarge - titleLabel.height
                    - (root.showsSubtitle ? subtitleLabel.height : 0)) / 2)

    /// Notch at line's height, and line (right-aligned) too long to stay beside it. Narrower side
    /// counts: some ports give a centred notch too far left (OnePlus 6: 320 to 400, is 357 to 723).
    function _reachesNotch(line, lineY) {
        var notch = Screen.topCutout
        var room = Math.min(notch.x, Screen.width - notch.x - notch.width)
        return lineY < notch.height
                && line.width + Theme.horizontalPageMargin + Theme.paddingMedium > room
    }

    /// Lines, centred, would run into notch.
    readonly property bool _meetsNotch:
        root.portrait
        && (root._reachesNotch(titleLabel, root._centredY)
            || (root.showsSubtitle
                && root._reachesNotch(subtitleLabel, root._centredY + titleLabel.height)))

    /// Stays: text changing on open page (app's, store's) moves what is below once, not to and fro.
    property bool _metNotch: false

    // Not at once: mid-update, emoji markup is measured as text.
    Timer {
        interval: 0
        running: root._meetsNotch && !root._metNotch
        onTriggered: root._metNotch = true
    }

    /// Page decides what opens.
    signal clicked()

    width: parent ? parent.width : 0
    height: Theme.itemSizeLarge + titleLabel.y - root._centredY

    MouseArea {
        objectName: "headerTap"
        anchors.fill: parent
        onClicked: root.clicked()
    }

    Label {
        id: titleLabel
        objectName: "headerTitle"
        // No wider than text or page less margins.
        width: Math.min(implicitWidth, root.width - 2 * Theme.horizontalPageMargin)
        // PageHeader's first-line spot; with subtitle, pair centred there. Below notch only once
        // lines ran into it (PageHeader: always); header grows by as much.
        y: Math.max(root._centredY,
                    root.portrait && (root._meetsNotch || root._metNotch)
                    ? Screen.topCutout.height : root._covered)
        anchors {
            right: parent.right
            rightMargin: Theme.horizontalPageMargin
        }
        horizontalAlignment: Text.AlignRight
        color: root.interactive ? Theme.primaryColor : Theme.highlightColor
        font.pixelSize: Theme.fontSizeLarge
        font.family: Theme.fontFamilyHeading
        truncationMode: TruncationMode.Fade
        textFormat: root.emojiTitle.length > 0 ? Text.StyledText : Text.PlainText
        text: root.emojiTitle.length > 0 ? root.emojiTitle : root.title
    }

    Label {
        id: subtitleLabel
        objectName: "headerSubtitle"
        visible: root.showsSubtitle
        width: Math.min(implicitWidth, root.width - 2 * Theme.horizontalPageMargin)
        y: titleLabel.y + titleLabel.height
        anchors {
            right: parent.right
            rightMargin: Theme.horizontalPageMargin
        }
        horizontalAlignment: Text.AlignRight
        // Quieter of the pair, so header reads as one.
        color: root.interactive ? Theme.secondaryColor
                                : Theme.secondaryHighlightColor
        font.pixelSize: Theme.fontSizeExtraSmall
        truncationMode: TruncationMode.Fade
        textFormat: Text.PlainText
    }
}

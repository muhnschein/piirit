// 2.5 as DocumentThumbnail: one QtQuick version per page.
import QtQuick 2.5
import Sailfish.Silica 1.0
import Nemo.Thumbnailer 1.0
import Piirit 1.0
import "../js/Emoji.js" as Emoji
import "../js/Format.js" as Format
import "../js/Media.js" as Media

/*
 * File next message carries, above field: thumbnail, name, type and size. Shrinking and too
 * large are its states. Tap opens file. Own component (ConversationPage can't load headless,
 * so tested alone).
 */
Item {
    id: root

    /// Picked file, path or URL; empty for none. Makes bar appear.
    property string filePath
    /// Display name; path if picker gave none.
    property string fileName
    /// webxdc apps on; off: `.xdc` is a file.
    property bool appsEnabled: false
    /// Video shrinking before send; progress 0-1 (ChatMessages.preparing).
    property bool preparing: false
    property real progress: 0
    /// Picked size for shrunk video, else 0 (ChatMessages.original_bytes).
    property real originalBytes: 0
    /// Size sent, or planned while shrinking (ChatMessages.attachment_bytes).
    property real bytes: 0
    /// Over core's recommended size, `limitBytes` (ChatMessages.attachment_large): some relays
    /// refuse, many take it, so only said (issue #101).
    property bool tooLarge: false
    property real limitBytes: 0
    /// File removed.
    signal cancelled()
    /// Shrinking stopped, file sent as is (same button while shrinking).
    signal stopped()
    /// Tapped: `viewType` Image, Gif or Video, else empty (another app's file).
    signal openRequested(string path, string viewType)

    /// "picture", "video", "audio", "pdf", "contact", "app" or "file".
    readonly property string kind: {
        if (about.kind === "contact" || (about.kind === "app" && root.appsEnabled)) {
            return about.kind
        }
        var family = about.mime.split("/")[0]
        return family === "image" ? "picture"
             : family === "video" || family === "audio" ? family
             : about.mime === "application/pdf" ? "pdf" : "file"
    }
    readonly property string kindName: {
        switch (root.kind) {
        case "picture":
            //: Type of a file about to be sent, before its size: "Picture · 2.4 MB".
            return qsTr("Picture")
        case "video":
            //: Type of a file about to be sent, before its size: "Video · 9 MB".
            return qsTr("Video")
        case "audio":
            //: Type of a file about to be sent, a song or recording: "Audio · 3.1 MB".
            return qsTr("Audio")
        case "pdf":
            // Format name: not to translate.
            return "PDF"
        case "app":
            //: Type of a file about to be sent, a webxdc app: "App · 86 kB".
            return qsTr("App")
        }
        //: Type of a file about to be sent, none of picture, video, audio: "File · 18 MB".
        return qsTr("File")
    }
    /// Contact's or app's own name, else file's; empty while still read (no flash of file name).
    readonly property string shownName: about.reading ? ""
            : (root.kind === "contact" || root.kind === "app") && about.name.length > 0 ? about.name
            : root.fileName.length > 0 ? root.fileName : root.filePath
    readonly property string fileUrl: about.local.length > 0 ? Media.fileUrl(about.local) : ""

    // Sized by `shown`, not `visible`: false under another page too (MessageDelegate).
    readonly property bool shown: root.filePath.length > 0
    visible: root.shown
    height: root.shown ? Math.max(tile.height, words.height, cancel.height) + 2 * Theme.paddingSmall
                       : 0

    AttachedFile {
        id: about
        path: root.filePath
    }

    // Shrinking so far, behind it all: stock Browser's page load.
    Rectangle {
        objectName: "preparingProgress"
        visible: root.preparing
        height: parent.height
        width: parent.width * Math.max(0, Math.min(1, root.progress))
        gradient: Gradient {
            GradientStop {
                position: 0.0
                color: Theme.rgba(Theme.highlightBackgroundColor, Theme.opacityHigh)
            }
            GradientStop {
                position: 1.0
                color: Theme.rgba(Theme.highlightBackgroundColor, 0.0)
            }
        }
    }

    // Contact card, app: nothing on phone opens them before they are sent. Ends at ×: miss of it
    // opens nothing.
    BackgroundItem {
        id: opener
        objectName: "openAttachment"
        width: cancel.x
        height: root.height
        enabled: about.mime !== "text/vcard" && root.kind !== "app"
        // Qt on phone can't decode HEIC, AVIF: another app's.
        onClicked: root.openRequested(about.local, root.kind === "video" ? "Video"
                                      : root.kind !== "picture"
                                        || /hei[cf]|avif/.test(about.mime) ? ""
                                      : about.mime === "image/gif" ? "Gif" : "Image")
    }

    Item {
        id: tile
        objectName: "attachmentTile"
        x: Theme.horizontalPageMargin
        anchors.verticalCenter: parent.verticalCenter
        width: Theme.itemSizeExtraSmall
        height: width
        clip: true

        Loader {
            anchors.fill: parent
            active: root.shown && !about.reading
            sourceComponent: root.kind === "picture" ? picture
                           : root.kind === "video" ? video
                           : root.kind === "contact" ? contact
                           : root.kind === "app" ? app : file
        }
    }

    Component {
        id: picture
        Item {
            DocumentThumbnail {
                anchors.fill: parent
                visible: photo.status !== Image.Ready
                fileMime: about.mime
                highlighted: opener.highlighted
            }
            Image {
                id: photo
                objectName: "attachmentPicture"
                anchors.fill: parent
                asynchronous: true
                // Camera's turn is in EXIF.
                autoTransform: true
                fillMode: Image.PreserveAspectCrop
                sourceSize.width: 2 * Theme.itemSizeExtraSmall
                source: width > 0 ? root.fileUrl : ""
            }
        }
    }

    Component {
        id: video
        Item {
            // Under frame: file with none (or none yet) still shows what it is.
            DocumentThumbnail {
                anchors.fill: parent
                fileMime: about.mime
                highlighted: opener.highlighted
            }
            Thumbnail {
                objectName: "attachmentFrame"
                anchors.fill: parent
                sourceSize.width: width
                sourceSize.height: height
                mimeType: Media.videoMime(about.mime)
                source: root.fileUrl
            }
            Rectangle {
                anchors.centerIn: parent
                width: Theme.iconSizeSmall
                height: width
                radius: width / 2
                color: Theme.rgba("black", 0.5)

                Label {
                    anchors.centerIn: parent
                    color: "white"
                    font.pixelSize: Theme.fontSizeExtraSmall
                    textFormat: Text.PlainText
                    // Play mark: not to translate.
                    text: "▶"
                }
            }
        }
    }

    Component {
        id: contact
        Avatar {
            objectName: "attachmentAvatar"
            initial: root.shownName
            ownColor: about.color
        }
    }

    Component {
        id: app
        Rectangle {
            radius: width / 8
            color: Theme.rgba(Theme.highlightBackgroundColor, Theme.highlightBackgroundOpacity)

            AppMark {
                anchors.centerIn: parent
                visible: appIcon.status !== Image.Ready
                size: parent.width / 2
            }
            Image {
                id: appIcon
                objectName: "attachmentAppIcon"
                anchors.fill: parent
                asynchronous: true
                sourceSize.width: width
                sourceSize.height: height
                source: width > 0 ? "image://piirit/page?file=" + encodeURIComponent(root.fileUrl)
                                  : ""
            }
        }
    }

    Component {
        id: file
        DocumentThumbnail {
            objectName: "attachmentDocument"
            fileUrl: root.fileUrl
            fileMime: about.mime
            highlighted: opener.highlighted
        }
    }

    Item {
        id: words
        x: tile.x + tile.width + Theme.paddingMedium
        anchors.verticalCenter: parent.verticalCenter
        width: cancel.x - x
        height: title.height + detail.height

        Label {
            id: title
            objectName: "pendingAttachmentLabel"
            width: parent.width
            truncationMode: TruncationMode.Fade
            font.pixelSize: Theme.fontSizeSmall
            color: opener.highlighted ? Theme.highlightColor : Theme.primaryColor
            // File, contact or app name: plain unless pictures need markup (Emoji.inText).
            readonly property string pictured: root.preparing ? ""
                : Emoji.inText(root.shownName, false, font.pixelSize, "", Emoji.nameSaturation)
            textFormat: title.pictured.length > 0 ? Text.StyledText : Text.PlainText
            text: root.preparing
                  //: On the file above the message field, while a picked video is made smaller
                  //: so that relays take it. A bar behind it shows how far along it is.
                  ? qsTr("Making video smaller")
                  : title.pictured.length > 0 ? title.pictured : root.shownName
        }

        Label {
            id: detail
            objectName: "attachmentDetailLabel"
            y: title.height
            width: parent.width
            // Warning wraps, never cut.
            wrapMode: root.tooLarge ? Text.Wrap : Text.NoWrap
            truncationMode: root.tooLarge ? TruncationMode.None : TruncationMode.Fade
            font.pixelSize: Theme.fontSizeExtraSmall
            color: root.tooLarge ? Theme.highlightColor
                 : opener.highlighted ? Theme.secondaryHighlightColor : Theme.secondaryColor
            textFormat: Text.PlainText
            text: about.reading ? ""
                  : root.tooLarge
                  //: Under the name of a picked file bigger than Delta Chat recommends. It is still
                  //: sent. %1 is its size and %2 the recommended largest, such as "24 MB".
                  ? qsTr("%1. Over %2, sending may fail.").arg(Format.readableSize(root.bytes))
                    .arg(Format.readableSize(root.limitBytes))
                  : root.preparing
                  //: Under "Making video smaller": %1 is what the video weighs as picked, %2 what
                  //: it is planned to come out at, each such as "24 MB". The second is a guess
                  //: until it is made, hence the tilde.
                  ? qsTr("%1 → ~%2").arg(Format.readableSize(root.originalBytes))
                    .arg(Format.readableSize(root.bytes))
                  : root.originalBytes > 0
                  //: Under a picked video's name, once it has been made smaller: %1 is what it
                  //: weighed as picked, %2 what is sent, each such as "24 MB".
                  ? qsTr("%1 → %2").arg(Format.readableSize(root.originalBytes))
                    .arg(Format.readableSize(root.bytes))
                  : root.kind === "contact" ? about.address
                  : root.bytes > 0 ? root.kindName + " · " + Format.readableSize(root.bytes)
                  : root.kindName
        }
    }

    IconButton {
        id: cancel
        objectName: "cancelAttachmentButton"
        anchors {
            verticalCenter: parent.verticalCenter
            right: parent.right
            rightMargin: Theme.horizontalPageMargin
        }
        icon.source: "image://theme/icon-m-input-remove"
        icon.color: Theme.secondaryColor
        onClicked: root.preparing ? root.stopped() : root.cancelled()
    }
}

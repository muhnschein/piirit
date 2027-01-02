// 2.5, not 2.0: Image.autoTransform; see AttachmentPreview.qml.
import QtQuick 2.5
import Sailfish.Silica 1.0
import "../components"
import "../js/Icons.js" as Icons
import "../js/Media.js" as Media

/*
 * Reader's stickers, newest first: tap picks one and leaves, hold offers Delete. Chat page owns
 * collection and sends. Pictures stand still, GIF too. Left once last one is gone: tray no longer
 * leads here.
 */
Page {
    id: page

    /// `StickerCollection`.
    property QtObject stickers: null

    /// Path of chosen sticker.
    signal picked(string path)

    /// One pick: second tap comes before page is gone.
    property bool done: false

    function pick(path) {
        if (!page.done) {
            page.done = true
            page.picked(path)
            pageStack.pop()
        }
    }

    onStatusChanged: if (page.status === PageStatus.Deactivating) doomedStickers.flush()

    Connections {
        target: page.stickers
        onRows_changed: {
            if (page.stickers.count === 0 && page.status === PageStatus.Active) {
                pageStack.pop()
            }
        }
    }

    /// See PendingRemoval.
    PendingRemoval {
        id: doomedStickers
        objectName: "doomedStickers"
        onRemove: page.stickers.remove(id)
    }

    SilicaGridView {
        id: grid
        objectName: "stickerGrid"
        anchors.fill: parent
        model: page.stickers !== null ? page.stickers.rows : null

        // Four, as Delta Chat Android. Page stays upright, as chat below.
        cellWidth: Math.floor(width / 4)
        cellHeight: cellWidth

        header: PageHeader {
            //: Page with the stickers the reader has collected; a tap sends one.
            title: qsTr("Stickers")
        }

        delegate: GridItem {
            id: tile
            objectName: "sticker"
            contentWidth: grid.cellWidth
            contentHeight: grid.cellHeight

            readonly property bool doomed: doomedStickers.pending(model.sticker_id)
            /// Countdown up: second `execute` restarts it.
            property bool countingDown: false

            function raiseRemorse() {
                remorse.active = true
                // No item yet: tile still being built, `Component.onCompleted` asks again.
                if (tile.countingDown || !remorse.item) {
                    return
                }
                tile.countingDown = true
                remorse.item.execute(body, "", function() {},
                                     doomedStickers.countdownFor(model.sticker_id))
            }

            onDoomedChanged: {
                if (tile.doomed) {
                    tile.raiseRemorse()
                } else {
                    tile.countingDown = false
                }
            }
            // Rebuilt by another's deletion, or scrolled back: countdown again.
            Component.onCompleted: if (tile.doomed) tile.raiseRemorse()

            onClicked: if (!tile.doomed) page.pick(model.file_path)

            Loader {
                id: remorse
                active: false
                // "Undo" alone, small: tile holds no more, in some languages not even that.
                sourceComponent: RemorseItem {
                    id: countdown
                    objectName: "stickerRemorse"
                    leftMargin: Theme.paddingMedium
                    rightMargin: Theme.paddingMedium
                    wrapMode: Text.NoWrap
                    font.pixelSize: Theme.fontSizeExtraSmall
                    onCanceled: doomedStickers.spare(model.sticker_id)
                    Component.onCompleted: {
                        // No width yet, so Silica's shortest words. Room: tile less what its
                        // RemorseBase keeps clear at these margins.
                        if (words.advanceWidth > body.width - 4 * Theme.paddingMedium
                                                 + Theme.horizontalPageMargin) {
                            countdown.cancelText = ""
                        }
                    }

                    TextMetrics {
                        id: words
                        font: countdown.font
                        text: countdown.cancelText
                    }

                    Image {
                        objectName: "wordlessCountdown"
                        anchors.centerIn: parent
                        visible: countdown.cancelText.length === 0
                        source: Icons.source("icon-m-delete", Theme.primaryColor)
                    }
                }
            }

            menu: Component {
                ContextMenu {
                    MenuItem {
                        objectName: "deleteSticker"
                        text: qsTr("Delete")
                        onClicked: doomedStickers.ask(model.sticker_id)
                    }
                }
            }

            // In cell, so countdown gets all of it.
            Item {
                id: body
                width: tile.contentWidth
                height: tile.contentHeight

                Image {
                    objectName: "stickerPicture"
                    anchors.fill: parent
                    anchors.margins: Theme.paddingMedium
                    fillMode: Image.PreserveAspectFit
                    asynchronous: true
                    autoTransform: true
                    sourceSize.width: width
                    sourceSize.height: height
                    source: Media.fileUrl(model.file_path)
                }
            }
        }

        VerticalScrollDecorator {}
    }
}

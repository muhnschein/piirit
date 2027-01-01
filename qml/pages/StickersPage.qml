// 2.5, not 2.0: Image.autoTransform; see AttachmentPreview.qml.
import QtQuick 2.5
import Sailfish.Silica 1.0
import "../components"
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

        /// Four upright, as Delta Chat Android.
        readonly property int columns: width > height ? 8 : 4
        cellWidth: Math.floor(width / columns)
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
                if (tile.countingDown) {
                    return
                }
                tile.countingDown = true
                remorse.active = true
                //: What Silica's countdown says it is doing, over a
                //: sticker the reader has asked to delete.
                remorse.item.execute(picture, qsTr("Deleting"), function() {},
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
                sourceComponent: RemorseItem {
                    objectName: "stickerRemorse"
                    onCanceled: doomedStickers.spare(model.sticker_id)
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

            Image {
                id: picture
                objectName: "stickerPicture"
                x: Theme.paddingMedium
                y: Theme.paddingMedium
                width: tile.contentWidth - 2 * x
                height: tile.contentHeight - 2 * y
                fillMode: Image.PreserveAspectFit
                asynchronous: true
                autoTransform: true
                sourceSize.width: width
                sourceSize.height: height
                source: Media.fileUrl(model.file_path)
            }
        }

        VerticalScrollDecorator {}
    }
}

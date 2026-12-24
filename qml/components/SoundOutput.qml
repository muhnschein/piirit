import QtQuick 2.0
import QtMultimedia 5.6

/*
 * One sound's player: on Sailfish a GStreamer pipeline. Made by SoundPlayer on play.
 */
// Item: Qt 5.6 Loader loads only Items.
Item {
    objectName: "audioPlayer"
    property alias player: audio
    property alias source: audio.source

    Audio {
        id: audio
        // Loaded by play press.
        autoLoad: false
        // No autoplay: talking in pocket.
        autoPlay: false
    }
}

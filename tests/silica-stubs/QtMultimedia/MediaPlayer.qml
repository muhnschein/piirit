import QtQuick 2.0

// Video player stub: no media backend headless, codecs vary by machine.
// `playbackState`: QMediaPlayer values, 0 stopped, 1 playing, 2 paused (enum
// not declarable on Qt 5.6).
Item {
    property url source
    property bool autoPlay: false
    property int playbackState: 0
    property int position: 0
    property int duration: 0
    // QMediaPlayer::MediaStatus: EndOfMedia 7. Test sets it: played out.
    property int status: 0
    // No decoder for picture: false.
    property bool hasVideo: true

    function play() { playbackState = 1 }
    function pause() { playbackState = 2 }
    function stop() { playbackState = 0; position = 0 }
    // QMediaPlayer::Error: FormatError 2.
    property int error: 0
    /// Seeks done: real one ignores a seek to where it is (QDeclarativeAudio::seek).
    property int seeks: 0
    function seek(offset) {
        if (position === offset) { return }
        position = offset
        seeks += 1
    }
}

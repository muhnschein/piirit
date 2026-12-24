import QtQuick 2.0

/*
 * Stub: Silica's Notice, one line over the window (ApplicationWindow draws it). Real `show()`
 * copies the properties as they are then and replaces what is up. Tests read `shown`, `shownText`.
 */
QtObject {
    enum Duration { Short = 3000, Long = 5000 }
    enum Anchor { Center = 0, Left = 1, Right = 2, Top = 4, Bottom = 8 }

    property string text
    property int duration: Notice.Long
    property int anchor: Notice.Bottom
    property real horizontalOffset: 0
    property real verticalOffset: 0

    property int shown: 0
    property string shownText
    property real shownOffset: 0

    function show() {
        shown += 1
        shownText = text
        shownOffset = verticalOffset
    }
}

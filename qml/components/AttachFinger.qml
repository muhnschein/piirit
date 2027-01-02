import QtQuick 2.0

/*
 * Finger for AttachBar, over "+" and over bar. Item pressed gets all moves until let go, so bar
 * that opened under finger hears of it only through here.
 */
MouseArea {
    id: area

    property Item bar

    function at() {
        return area.mapToItem(area.bar, area.mouseX, area.mouseY)
    }

    // Else sideways moves swipe to another page.
    preventStealing: true
    onPressed: area.bar.press(area.at())
    onPositionChanged: area.bar.move(area.at())
    onReleased: area.bar.release()
    onCanceled: area.bar.close()
}

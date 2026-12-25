import QtQuick 2.0

// Silica: hears presses outside its own area, leaves them to what is there. No layout: test emits.
Item {
    property bool stealPress: false
    signal pressedOutside(int mouseX, int mouseY)
    signal clickedOutside(int mouseX, int mouseY)
}

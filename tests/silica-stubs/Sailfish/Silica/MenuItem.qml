import QtQuick 2.0
Item {
    property string text
    // Finger on it, set by menu.
    property bool down: false
    signal clicked()
}

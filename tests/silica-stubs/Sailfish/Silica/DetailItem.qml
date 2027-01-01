import QtQuick 2.0

// Silica DetailItem: label and value side by side, hidden by nobody but its page.
Item {
    property string label
    property string value

    width: parent ? parent.width : 0
    implicitHeight: 40
    height: implicitHeight
}

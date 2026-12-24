import QtQuick 2.0

// Themed icon tinted by `color`; stub tints nothing. Own file: an alias to an inline Image
// can't reach a property declared on it.
Image {
    property color color
    property bool highlighted
}

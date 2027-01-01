import QtQuick 2.0

// Stub: Silica item colours (`palette`). Only scheme pages set; colours as Theme's.
QtObject {
    // -1: ambience's (no Theme value), so tests see a page's choice.
    property int colorScheme: -1
    property color primaryColor: Theme.primaryColor
    property color secondaryColor: Theme.secondaryColor
    property color highlightColor: Theme.highlightColor
    property color highlightBackgroundColor: Theme.highlightBackgroundColor
}

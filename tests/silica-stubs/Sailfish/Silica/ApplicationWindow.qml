import QtQuick 2.0
Item {
    property var initialPage
    property var cover
    property bool _dimScreen: { return false }
    property int allowedOrientations
    property var _defaultPageOrientations
    property int _defaultLabelFormat: Text.AutoText
    // As Silica's PageStack makes a page: in window's own context.
    function made(url, properties) {
        return Qt.createComponent(url).createObject(this, properties)
    }
}

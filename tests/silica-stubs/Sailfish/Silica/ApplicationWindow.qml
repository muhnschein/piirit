import QtQuick 2.0
Item {
    property var initialPage
    property var cover
    property int allowedOrientations
    property var _defaultPageOrientations
    // Page indicator's holder, beside pages.
    property Item indicatorParentItem: Item {}
    property int _defaultLabelFormat: Text.AutoText
    // As Silica's PageStack makes a page: in window's own context.
    function made(url, properties) {
        return Qt.createComponent(url).createObject(this, properties)
    }
}

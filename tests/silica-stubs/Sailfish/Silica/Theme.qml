pragma Singleton
import QtQuick 2.0

// Constants pages read. Values arbitrary: checks only that binding resolves.
QtObject {
    // `palette.colorScheme` values. QML `enum`: host Qt 5.15 only.
    enum ColorScheme { LightOnDark, DarkOnLight }
    // Light ambience: tells pages that ask for light on dark.
    property int colorScheme: 1
    /// Real one shifts lightness for scheme; here scheme's own colour, so tests see it was asked.
    function highlightFromColor(color, scheme) {
        return scheme === Theme.LightOnDark ? "#00ff00" : color
    }
    property int paddingSmall: 4
    property int paddingMedium: 8
    property int paddingLarge: 16
    property int horizontalPageMargin: 24
    property int itemSizeExtraSmall: 40
    property int itemSizeSmall: 60
    property int itemSizeMedium: 90
    property int itemSizeLarge: 120
    property int itemSizeExtraLarge: 180
    property int fontSizeExtraSmall: 10
    property int fontSizeSmall: 12
    property int fontSizeMedium: 18
    property int fontSizeLarge: 24
    property int fontSizeExtraLarge: 32
    property int fontSizeTiny: 10
    property int fontSizeHuge: 48
    property string fontFamilyHeading: "Sans Serif"
    property color primaryColor: "#ffffff"
    property color secondaryColor: "#a0a0a0"
    // Light-on-dark whatever the ambience: text over photos.
    property color lightPrimaryColor: "#ffffff"
    property color lightSecondaryColor: "#a0a0a0"
    property color highlightColor: "#80c0ff"
    property color secondaryHighlightColor: "#6090c0"
    property color highlightBackgroundColor: "#2060a0"
    property color highlightDimmerColor: "#404040"
    property color overlayBackgroundColor: "#000000"
    property color errorColor: "#ff4040"
    property real opacityLow: 0.4
    property real opacityHigh: 0.6
    property real highlightBackgroundOpacity: 0.3
    property int iconSizeSmall: 32
    property int iconSizeSmallPlus: 48
    property int iconSizeMedium: 64
    property int iconSizeLarge: 96
    property int iconSizeExtraLarge: 128
    property size coverSizeLarge: Qt.size(234, 374)

    // Jolla Phone 2026's. Written by qml_web_scale.rs.
    property real pixelRatio: 1.5

    // Device pixels for `v` at ratio 1.
    function dp(v) {
        return v
    }
    function rgba(color, opacity) {
        return Qt.rgba(color.r, color.g, color.b, opacity)
    }
}

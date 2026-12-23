import QtQuick 2.0
import Sailfish.Silica 1.0
import Sailfish.WebEngine 1.0

/*
 * Web pages' scale: Salama's (its `Settings::pageZoom`). Engine-wide, so every page with a web
 * view has one. Plugin's own default falls to a whole number where the screen doesn't divide
 * evenly: 2, not 2.5, on Jolla Phone 2026 (1032x2272), all drawn a fifth too small (#374). Set
 * each time: plugin writes its default again at every start.
 */
QtObject {
    Component.onCompleted: {
        WebEngineSettings.pixelRatio = Math.round(Theme.pixelRatio * 1.75 / 0.5) * 0.5
    }
}

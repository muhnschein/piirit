import QtQuick 2.0
import QtPositioning 5.2

/*
 * Phone's position, fresh only. Sailfish's source hands last known fix (kept on disk) as
 * current, and on location off just stops: fix stays valid, no error. Fix counts under a
 * minute old; none for `staleAfter`: `lost`.
 */
Item {
    id: root

    property bool active: false
    property int updateInterval: 1000
    /// Ms without fresh fix until `lost`.
    property int staleAfter: 15000
    property alias sourceName: source.objectName

    /// Fresh fix in hand: { latitude, longitude, accuracy (0 unknown), at (ms) }, null none.
    /// Values, not source's object: that one takes stale, lost positions too.
    property var place: null
    /// Looking, nothing fresh for `staleAfter`: location likely off.
    property bool lost: false
    /// Source refuses: location off at start, or no access. NoError is 3, not 0 (Qt's enum).
    readonly property bool failed: source.sourceError !== PositionSource.NoError || !source.valid
    readonly property bool ready: root.place !== null && !root.failed

    /// Fresh fix; accuracy 0 unknown.
    signal fix(real latitude, real longitude, real accuracy)

    function take(position) {
        var place = {
            latitude: position.coordinate.latitude,
            longitude: position.coordinate.longitude,
            accuracy: position.horizontalAccuracyValid ? position.horizontalAccuracy : 0,
            at: position.timestamp.getTime()
        }
        // Refused: one in hand stays, for its own time.
        if (!position.latitudeValid || !position.longitudeValid || !root.recent(place)) {
            return
        }
        root.place = place
        root.lost = false
        stale.restart()
        root.fix(place.latitude, place.longitude, place.accuracy)
    }

    /// No timestamp: NaN, not recent.
    function recent(place) {
        return Date.now() - place.at <= 60000
    }

    /// Place, if recent still: phone may have slept, timer with it.
    function current() {
        if (root.place !== null && !root.recent(root.place)) {
            root.place = null
        }
        return root.place
    }

    /// Tests set it.
    property bool appActive: Qt.application.state === Qt.ApplicationActive
    onAppActiveChanged: root.current()

    function reset() {
        root.place = null
        root.lost = false
        if (root.active) {
            stale.restart()
            root.take(source.position)
        } else {
            stale.stop()
        }
    }

    onActiveChanged: root.reset()
    Component.onCompleted: root.reset()

    PositionSource {
        id: source
        active: root.active
        updateInterval: root.updateInterval
        onPositionChanged: root.take(source.position)
    }

    Timer {
        id: stale
        interval: root.staleAfter
        onTriggered: {
            root.place = null
            root.lost = true
        }
    }
}

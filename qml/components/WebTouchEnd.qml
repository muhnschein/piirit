import QtQuick 2.0
import Sailfish.Silica 1.0

/*
 * Page with web view leaves: tell engine touch is over. Silica's back swipe takes finger from
 * view without a word; engine then keeps touched element, with it whole closed page, until exit
 * (#493). Far sideways first: engine takes an end soon after a still touch for a tap.
 */
QtObject {
    property Item host
    property Item web

    readonly property int status: host ? host.status : PageStatus.Inactive
    onStatusChanged: {
        if (status === PageStatus.Deactivating && web) {
            var away = [Qt.point(web.width * 10, web.height / 2)]
            web.synthTouchMove(away)
            web.synthTouchEnd(away)
        }
    }
}

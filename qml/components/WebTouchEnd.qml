import QtQuick 2.0
import Sailfish.Silica 1.0

/*
 * Page with web view leaves: tell engine touch is over. Silica's back swipe takes finger from
 * view without a word; engine then keeps touched element, with it whole closed page, until exit
 * (#493). Swipe that springs back: view lost finger anyway.
 */
QtObject {
    property Item host
    property Item web

    readonly property int status: host ? host.status : PageStatus.Inactive
    onStatusChanged: {
        if (status === PageStatus.Deactivating && web) {
            web.synthTouchEnd([Qt.point(web.width / 2, web.height / 2)])
        }
    }
}

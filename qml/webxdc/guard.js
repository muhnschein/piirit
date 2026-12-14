/*
 * Frame script (`WebxdcPage.qml`): WebRTC gone before app code; CSP doesn't cover STUN/ICE.
 * Per view, so calls keep it. Every window, iframes too (fresh one hands constructor back).
 * Fixed `undefined`, not `delete`: engine's lazy global would define it again.
 */
(function () {
    "use strict";

    var NAMES = ["RTCPeerConnection", "webkitRTCPeerConnection", "mozRTCPeerConnection"];

    addEventListener("DOMWindowCreated", function (event) {
        var window = event.target.defaultView;
        if (!window) {
            return;
        }
        var page = window.wrappedJSObject;
        var kept = false;
        for (var i = 0; i < NAMES.length; i++) {
            try {
                Object.defineProperty(page, NAMES[i], {
                    value: undefined,
                    writable: false,
                    configurable: false
                });
            } catch (err) {
                // Engine may define, then throw (WindowProxy): checked below.
            }
            kept = kept || page[NAMES[i]] !== undefined;
        }
        if (kept) {
            /* Page empties view: no app beats an app with WebRTC. */
            sendAsyncMessage("piirit:unguarded", {});
        }
    }, true);

    /* Page asks once engine took view (messages before are dropped), points view at app only
     * after answer: no script, no app. Not sent unasked: engine adds page's listener after
     * loading script, so script's first message went nowhere (device). */
    addMessageListener("piirit:guard", function () {
        sendAsyncMessage("piirit:guarded", {});
    });
})();

/*
 * Frame script loaded by `WebxdcPage.qml`: clears storage of deleted apps (#406), as Android's
 * `WebStorage.deleteOrigin` sweep. Engine runs page code in Piirit's process, so frame script
 * reaches Gecko's clear-data service. Host covers every port app was served on.
 */
(function () {
    "use strict";

    /* Engine's flags: storage, cookies, caches, permissions; nothing else is per host. */
    var everything = Components.interfaces.nsIClearDataService.CLEAR_ALL;

    addMessageListener("piirit:clear", function (message) {
        var hosts = (message.data && message.data.hosts) || [];
        hosts.forEach(function (host) {
            try {
                Services.clearData.deleteDataFromHost(host, true, everything, {
                    onDataDeleted: function (failed) {
                        sendAsyncMessage("piirit:cleared", { host: host, failed: failed });
                    }
                });
            } catch (err) {
                sendAsyncMessage("piirit:cleared", { host: host, failed: -1, error: "" + err });
            }
        });
    });
})();

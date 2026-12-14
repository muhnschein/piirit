/*
 * Frame script loaded by `WebxdcPage.qml`: clears storage of deleted apps (#406), as Android's
 * `WebStorage.deleteOrigin` sweep. Engine runs page code in Piirit's process, so frame script
 * reaches Gecko's clear-data service. Storage, cookies by host: every port app was served on.
 */
(function () {
    "use strict";

    var flags = Components.interfaces.nsIClearDataService;
    /* What an app keeps per host. Not CLEAR_ALL: cleaners without by-host step wipe everyone's. */
    var kept = flags.CLEAR_COOKIES | flags.CLEAR_DOM_QUOTA | flags.CLEAR_NETWORK_CACHE
        | flags.CLEAR_PERMISSIONS;

    /* Global in newer Gecko system scripts; embedlite's own still import it. */
    var services = typeof Services !== "undefined" ? Services
        : ChromeUtils.import("resource://gre/modules/Services.jsm").Services;

    addMessageListener("piirit:clear", function (message) {
        var hosts = (message.data && message.data.hosts) || [];
        hosts.forEach(function (host) {
            try {
                services.clearData.deleteDataFromHost(host, false, kept, {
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

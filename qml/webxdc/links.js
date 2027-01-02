/*
 * Frame script (`WebxdcPage.qml`): link to outside goes to page, which asks reader first.
 * Else engine looks the name up before page can put the view back (#459; script that means to,
 * `location` above all, still gets there).
 */
(function () {
    "use strict";

    /* Made by script: only while reader's own tap is fresh, not in reader's name. */
    function ask(event, document, url) {
        if (event.isTrusted || document.hasValidTransientUserGestureActivation) {
            sendAsyncMessage("piirit:link", { url: url });
        }
    }

    /* Where link leads; SVG's is as written. Null: no link, or one engine follows nowhere. */
    function addressOf(node) {
        var href = node.localName === "a" || node.localName === "area" ? node.href : "";
        if (href && href.baseVal !== undefined) {
            href = href.baseVal;
        }
        try {
            return href ? new content.URL(href, node.baseURI) : null;
        } catch (err) {
            return null;
        }
    }

    /* System group: after app's own handlers, which may have taken the tap, and not stoppable by
     * them. Capture: before engine follows the link, on the way up. */
    addEventListener("click", function (event) {
        if (event.defaultPrevented) {
            return;
        }
        var node = event.composedTarget || event.target;
        var url = null;
        /* Up through shadow roots and slots, as engine looks for a tapped link. */
        while (node && !(url = addressOf(node))) {
            node = node.flattenedTreeParentNode;
        }
        if (!url || node.isContentEditable || !/^(https?|mailto):$/.test(url.protocol)
                || url.host === content.location.host) {
            return;
        }
        event.preventDefault();
        ask(event, node.ownerDocument, url.href);
    }, { capture: true, mozSystemGroup: true }, true);

    /* `window.open` and the like, as `webxdc.js` tells it. */
    addEventListener("piirit:open", function (event) {
        if (/^(https?|mailto):/.test(event.detail)) {
            ask(event, event.target.document, event.detail);
        }
    }, { capture: true, mozSystemGroup: true }, true);
})();

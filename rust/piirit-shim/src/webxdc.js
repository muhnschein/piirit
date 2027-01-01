/*
 * `window.webxdc`, injected by webxdc_host.rs before app code (API and `selfAddr` ready at
 * first line); placeholders filled as JSON literals. Sends POST, receives long-poll. No Qt or
 * core access. XHR, not fetch: predates every Gecko this runs on.
 */
(function () {
    "use strict";

    /* `/webxdc-api/<token>`, host-filled; app files at root. */
    var API = __API__;
    var SELF_ADDR = __SELF_ADDR__;
    var SELF_NAME = __SELF_NAME__;
    var MAX_SIZE = __MAX_SIZE__;
    /* Ms before re-asking after failure; answered asks follow at once. */
    var RETRY = __RETRY__;
    /* Largest piece of realtime data, bytes. */
    var MAX_REALTIME = __MAX_REALTIME__;
    /* Of these waiting behind one in flight; then oldest goes: newest says what is now. */
    var MAX_REALTIME_WAITING = 64 * MAX_REALTIME;

    /* Listener, and how far it has been fed. */
    var listener = null;
    var lastSerial = 0;
    /* Resolves setUpdateListener's promise once existing updates are delivered. */
    var caughtUp = null;
    /* Update request in flight; one at a time, so a send can't race it. */
    var current = null;
    var timer = null;

    /* Realtime channel app is in. */
    var channel = null;
    /* Its join, sends, leave: one at a time, as asked. Requests side by side arrive in any order. */
    var realtimeQueue = [];
    var realtimeBusy = false;
    /* `weight` of all in it. */
    var realtimeWaiting = 0;

    function request(method, path, body, onDone, onFail, type) {
        var xhr = new XMLHttpRequest();
        xhr.open(method, API + path, true);
        xhr.onload = function () {
            if (xhr.status >= 200 && xhr.status < 300) {
                onDone(xhr.responseText);
            } else {
                onFail(new Error("webxdc: the app host answered " + xhr.status));
            }
        };
        xhr.onerror = function () {
            onFail(new Error("webxdc: the app host could not be reached"));
        };
        if (body === null) {
            xhr.send();
        } else {
            xhr.setRequestHeader("Content-Type",
                                 type || "application/json");
            xhr.send(body);
        }
        return xhr;
    }

    function settle() {
        if (caughtUp) {
            var resolve = caughtUp;
            caughtUp = null;
            resolve();
        }
    }

    function deliver(updates) {
        for (var i = 0; i < updates.length; i++) {
            var update = updates[i];
            if (typeof update.serial === "number" && update.serial > lastSerial) {
                lastSerial = update.serial;
            }
            if (listener) {
                try {
                    listener(update);
                } catch (err) {
                    /* Handler threw: keep looping, else app freezes. */
                    if (window.console) {
                        window.console.error(err);
                    }
                }
            }
        }
    }

    function schedule() {
        if (timer === null) {
            timer = window.setTimeout(function () {
                timer = null;
                poll();
            }, RETRY);
        }
    }

    function poll() {
        if (current !== null) {
            return;
        }
        /* Held until news, except while catching up. */
        var path = "/updates?serial=" + lastSerial + (caughtUp ? "" : "&wait=1");
        var mine = request("GET", path, null,
            function (text) {
                if (current !== mine) {
                    return;
                }
                current = null;
                var updates = [];
                try {
                    updates = JSON.parse(text) || [];
                } catch (err) {
                    updates = [];
                }
                deliver(updates);
                settle();
                /* Wait for next. */
                poll();
            },
            function () {
                /* Host gone; keep asking: dead listener is worse than a failure per RETRY. */
                if (current !== mine) {
                    return;
                }
                current = null;
                settle();
                schedule();
            });
        current = mine;
    }

    /* Bytes of a send; small ones count for more, else a slow start brings thousands of old moves. */
    function weight(next) {
        return next.path === "/realtime/send" ? Math.max(next.body.length, MAX_REALTIME / 4) : 0;
    }

    function realtime(path, body, done) {
        realtimeQueue.push({ path: path, body: body, done: done });
        realtimeWaiting += weight(realtimeQueue[realtimeQueue.length - 1]);
        for (var i = 0; realtimeWaiting > MAX_REALTIME_WAITING; i++) {
            if (weight(realtimeQueue[i]) > 0) {
                realtimeWaiting -= weight(realtimeQueue.splice(i--, 1)[0]);
            }
        }
        nextRealtime();
    }

    function nextRealtime() {
        if (realtimeBusy || realtimeQueue.length === 0) {
            return;
        }
        realtimeBusy = true;
        var next = realtimeQueue.shift();
        realtimeWaiting -= weight(next);
        function finished() {
            realtimeBusy = false;
            if (next.done) {
                next.done();
            }
            nextRealtime();
        }
        request("POST", next.path, next.body, finished, function (err) {
            if (window.console) {
                window.console.error(err);
            }
            finished();
        }, "application/octet-stream");
    }

    /* One stay in the channel. Left: spent, next join makes a new one. */
    function RealtimeChannel() {
        var self = this;
        var listener = null;
        var left = false;

        /* Host holds each ask until there is data: no busy loop. */
        function listen() {
            if (left) {
                return;
            }
            request("GET", "/realtime/receive", null, function (text) {
                var pieces = [];
                try {
                    pieces = JSON.parse(text);
                } catch (err) {
                    /* As for updates: unreadable answer must not end the listening. */
                    window.setTimeout(listen, RETRY);
                    return;
                }
                for (var i = 0; i < pieces.length && !left; i++) {
                    if (listener) {
                        try {
                            listener(new Uint8Array(pieces[i]));
                        } catch (err) {
                            /* As for updates: keep listening. */
                            if (window.console) {
                                window.console.error(err);
                            }
                        }
                    }
                }
                listen();
            }, function () {
                window.setTimeout(listen, RETRY);
            });
        }

        self.setListener = function (callback) {
            listener = callback;
        };

        /* To whoever is in; maybe nobody. */
        self.send = function (data) {
            if (left) {
                throw new Error("webxdc: the realtime channel has been left");
            }
            if (!(data instanceof Uint8Array)) {
                throw new Error("webxdc: realtime data must be a Uint8Array");
            }
            if (data.length > MAX_REALTIME) {
                throw new Error("webxdc: realtime data is larger than " + MAX_REALTIME + " bytes");
            }
            /* Copy: app may refill its array before this goes. */
            realtime("/realtime/send", new Uint8Array(data), null);
        };

        self.leave = function () {
            if (left) {
                return;
            }
            left = true;
            channel = null;
            realtime("/realtime/leave", "", null);
        };

        /* Listens once joined: earlier ask would be last stay's. */
        realtime("/realtime/join", "", listen);
    }

    window.webxdc = {
        selfAddr: SELF_ADDR,
        selfName: SELF_NAME,
        /* App sent by this user; app in a channel (readers' updates reach its owner only). */
        isAppSender: __IS_APP_SENDER__,
        isBroadcast: __IS_BROADCAST__,
        /* Core's limits; apps should respect them. */
        sendUpdateInterval: __INTERVAL__,
        sendUpdateMaxSize: MAX_SIZE,

        /*
         * Update to whole chat, own listener too (core echoes with serial). `description`
         * ignored: core dropped it.
         */
        sendUpdate: function (update, description) {
            var body = JSON.stringify(update);
            if (MAX_SIZE > 0 && body.length > MAX_SIZE) {
                throw new Error("webxdc: update is larger than sendUpdateMaxSize");
            }
            request("POST", "/send", body,
                function () {
                    /* Host wakes waiting request so app sees own move; poll too if none. */
                    poll();
                },
                function (err) {
                    if (window.console) {
                        window.console.error(err);
                    }
                });
        },

        /*
         * Updates from `serial` on. Resolves once existing ones are handed over.
         */
        setUpdateListener: function (callback, serial) {
            listener = callback;
            lastSerial = typeof serial === "number" ? serial : 0;
            return new Promise(function (resolve) {
                caughtUp = resolve;
                /* Waiting request has old serial: abort, ask now. */
                if (current !== null) {
                    var waiting = current;
                    current = null;
                    waiting.abort();
                }
                poll();
            });
        },

        /*
         * Deprecated, still first call of older apps. Empty, as other clients: such an app also
         * sets a listener, which gets every update; a list here too would apply each twice.
         */
        getAllUpdates: function () {
            return Promise.resolve([]);
        },

        /* Data to whoever has the app open now, stored nowhere (`webxdc_realtime.rs`). */
        joinRealtimeChannel: function () {
            if (channel !== null) {
                throw new Error("webxdc: already in the realtime channel, leave it first");
            }
            channel = new RealtimeChannel();
            return channel;
        },

        /*
         * Files from phone, through engine's own picker as for `<input type="file">`. Left without
         * a pick: empty list where engine says so, else no answer, as in other clients.
         */
        importFiles: function (filter) {
            var wanted = filter || {};
            var input = document.createElement("input");
            input.type = "file";
            input.accept = (wanted.extensions || []).concat(wanted.mimeTypes || []).join(",");
            input.multiple = Boolean(wanted.multiple);
            input.style.display = "none";
            return new Promise(function (resolve) {
                function picked() {
                    input.remove();
                    resolve(Array.prototype.slice.call(input.files));
                }
                input.addEventListener("change", picked);
                input.addEventListener("cancel", picked);
                document.documentElement.appendChild(input);
                input.click();
            });
        },

        /*
         * Hand file and/or text out. Spec says `sendToChat`, but app draws a download: host
         * writes file, page keeps it. Settles once host has it (last known outcome). Body is
         * the file as Blob; base64-in-JSON would hold it whole at both ends.
         */
        sendToChat: function (message) {
            return new Promise(function (resolve, reject) {
                var content = message || {};
                var file = content.file;
                var words = typeof content.text === "string" ? content.text : "";
                if (!file && words.length === 0) {
                    reject(new Error("webxdc: nothing to send"));
                    return;
                }
                if (!file) {
                    handOver("", null, words, resolve, reject);
                    return;
                }
                if (typeof file.name !== "string" || file.name.length === 0) {
                    reject(new Error("webxdc: a file needs a name"));
                    return;
                }
                var body = null;
                try {
                    if (typeof file.base64 === "string") {
                        body = fromBase64(file.base64);
                    } else if (typeof file.plainText === "string") {
                        body = new Blob([file.plainText]);
                    } else if (file.blob) {
                        body = file.blob;
                    }
                } catch (err) {
                    reject(new Error("webxdc: the file could not be read"));
                    return;
                }
                if (body === null) {
                    reject(new Error("webxdc: a file needs a blob, base64 or plainText"));
                    return;
                }
                handOver(file.name, body, words, resolve, reject);
            });
        }
    };

    /* To host, which streams body (file only) to disk and tells page; name, text in query. */
    function handOver(name, body, words, resolve, reject) {
        var path = "/to-chat?name=" + encodeURIComponent(name)
                   + "&text=" + encodeURIComponent(words);
        request("POST", path, body === null ? "" : body,
                function () { resolve(); },
                function (err) { reject(new Error(err)); },
                "application/octet-stream");
    }

    /* Ways out a tapped link's click does not show: page asks about them too, see `links.js`. */
    function askedOutside(link) {
        if (!/^(https?|mailto):/.test(link.href) || link.host === window.location.host) {
            return false;
        }
        window.dispatchEvent(new window.CustomEvent("piirit:open", { detail: link.href }));
        return true;
    }

    /* Engine opens no second window. */
    var openWindow = window.open;
    window.open = function (url) {
        var link = document.createElement("a");
        link.href = url;
        return askedOutside(link) ? null : openWindow.apply(window, arguments);
    };

    /* Link never put in document: engine follows it all the same. */
    var linkClick = window.HTMLAnchorElement.prototype.click;
    window.HTMLAnchorElement.prototype.click = function () {
        if (this.isConnected || !askedOutside(this)) {
            linkClick.call(this);
        }
    };

    /* base64 -> bytes via `atob` (char per byte) into Uint8Array for Blob. */
    function fromBase64(encoded) {
        var binary = window.atob(encoded);
        var bytes = new Uint8Array(binary.length);
        for (var i = 0; i < binary.length; i++) {
            bytes[i] = binary.charCodeAt(i);
        }
        return new Blob([bytes]);
    }
}());

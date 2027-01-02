/*
 * `window.calls` for calls-webapp, served by call host (call_host.rs) as `calls.js`.
 *
 * Page does media. Core, behind loopback host, does offer, answer, end, ICE servers, peer
 * picture: one request each. Peer's answer returns as hash command.
 *
 * No secrets, nothing templated: API key is in page's address, given only to app's own
 * WebView; another page loading this script (cross-origin allowed) reaches nothing.
 *
 * XHR, not fetch, as webxdc.js: XHR predates every Gecko this runs on.
 */
(function () {
    "use strict";

    /* From page's query. */
    var KEY = (function () {
        var found = /[?&]key=([0-9a-f]+)/.exec(window.location.search);
        return found ? found[1] : "";
    }());
    /* Core path behind host. */
    var API = "/call-api/" + KEY;
    /*
     * App connects call, not engine: engine gets to see app alone, on loopback, other end
     * app's addresses alone (call_link.rs). Not without mic: engine then hides loopback.
     */
    var linked = /[?&]piiritLink(&|$)/.test(window.location.search);
    /* Retry delay, ms, after host failure. */
    var RETRY = 1000;

    /*
     * Gecko <126 lacks RTCIceCandidate.type, needed to offer on first relay candidate
     * (else waits for gathering; slow servers time out). Parsed from candidate.
     */
    if (window.RTCIceCandidate
            && !("type" in window.RTCIceCandidate.prototype)) {
        Object.defineProperty(window.RTCIceCandidate.prototype, "type", {
            configurable: true,
            get: function () {
                var found = / typ ([a-z]+)/.exec(this.candidate || "");
                return found ? found[1] : null;
            }
        });
    }

    /*
     * VP8 first per video line. Sailfish Gecko lists hardware H264 first; peer sends first
     * one it reads here, and this engine draws H264 unreliably. Reorder only, sent copy only:
     * every codec stays. rtx stream stays beside its codec.
     */
    function preferVp8(sdp) {
        var lines = sdp.split("\r\n");
        var vp8 = {};
        var rtxOf = {};
        lines.forEach(function (line) {
            var map = /^a=rtpmap:(\d+) VP8\/90000/i.exec(line);
            if (map) {
                vp8[map[1]] = true;
            }
            var rtx = /^a=fmtp:(\d+) apt=(\d+)$/.exec(line);
            if (rtx) {
                rtxOf[rtx[1]] = rtx[2];
            }
        });
        return lines.map(function (line) {
            var media = /^(m=video \d+ [A-Z/]+) (.+)$/.exec(line);
            if (!media) {
                return line;
            }
            var types = media[2].split(" ");
            var first = types.filter(function (type) {
                return vp8[type] || vp8[rtxOf[type]];
            });
            var rest = types.filter(function (type) {
                return first.indexOf(type) < 0;
            });
            return media[1] + " " + first.concat(rest).join(" ");
        }).join("\r\n");
    }

    /*
     * One request at a time: on separate connections two arrived swapped, leaving the
     * screen (last picture report wins) stale. Unanswered holds queue at most WAIT.
     */
    var WAIT = 10000;
    var outbox = [];
    var posting = false;
    function post(path, body) {
        outbox.push({ path: path, body: body });
        if (!posting) {
            postNext();
        }
    }
    function postNext() {
        var next = outbox.shift();
        posting = Boolean(next);
        if (!next) {
            return;
        }
        var xhr = new XMLHttpRequest();
        xhr.open("POST", API + next.path, true);
        xhr.setRequestHeader("Content-Type", "text/plain; charset=utf-8");
        xhr.timeout = WAIT;
        /* Any outcome, timeout too. */
        xhr.onloadend = postNext;
        xhr.send(next.body);
    }

    /* Video (call_video.js, served ahead): hears every peer connection, takes camera commands. */
    piiritVideo.attach(post);

    /*
     * Page never reports connection state: watch each peer connection for app's
     * "Connected" and end-on-failure. Constructor returns the native object to `new`;
     * shared prototype keeps `instanceof`.
     */
    var Native = window.RTCPeerConnection;

    /*
     * Gecko <115 (ESR 91, Sailfish OS 5.0) lacks setConfiguration, which page calls after
     * getIceServers: throws, no call starts. There servers go in at construction (sync
     * fetch, local host); page's later call is a no-op.
     */
    var fixedServers = Native && !Native.prototype.setConfiguration;
    function iceServersNow() {
        try {
            var xhr = new XMLHttpRequest();
            /* Mic may yet be refused, and then engine connects. */
            xhr.open("GET", API + "/ice-early", false);
            xhr.send();
            return xhr.status === 200 ? JSON.parse(xhr.responseText) : [];
        } catch (err) {
            return [];
        }
    }

    /*
     * Gecko <113 (Sailfish OS 5.0) lacks connectionState, page's only sign of a live call:
     * their picture stayed hidden, ringback never ended. Derived from ICE state.
     */
    function speakConnectionState(connection) {
        if ("connectionState" in connection) {
            return;
        }
        Object.defineProperty(connection, "connectionState", {
            configurable: true,
            get: function () {
                var ice = connection.iceConnectionState;
                return ice === "completed" ? "connected"
                    : ice === "checking" ? "connecting" : ice;
            }
        });
        connection.addEventListener("iceconnectionstatechange", function () {
            connection.dispatchEvent(new window.Event("connectionstatechange"));
        });
    }

    /*
     * Gecko gathers a second set of addresses for RTCP (component 2), never used here. Page sends
     * its offer at first relay address: were it one of those, nobody could reach us.
     */
    function skipRtcpAddresses(connection) {
        connection.addEventListener("icecandidate", function (event) {
            if (/^candidate:\S+ 2 /.test(event.candidate?.candidate)) {
                event.stopImmediatePropagation();
            }
        });
    }

    /*
     * Page rings back as soon as offer is out of its hands. Its tone stands still until call
     * has left the phone (host: "sent"), and ends with call, page kept or not.
     */
    var over = false;
    var placing = false;
    var unsent = false;
    var tones = [];
    var NativeAudio = window.AudioContext;
    if (NativeAudio) {
        window.AudioContext = function (options) {
            var tone = new NativeAudio(options);
            if (placing) {
                tones.push(tone);
            }
            if (unsent) {
                tone.suspend();
            }
            return tone;
        };
    }
    function ringBack() {
        if (!unsent) {
            return;
        }
        unsent = false;
        tones.forEach(function (tone) {
            if (tone.state !== "closed") {
                tone.resume();
            }
        });
    }
    function hush() {
        tones.splice(0).forEach(function (tone) {
            if (tone.state !== "closed") {
                /* Page closes it itself, and twice is an error. */
                tone.suspend();
            }
        });
    }

    /* Their description as engine is to get it. */
    function theirs(description) {
        return new Promise(function (resolve, reject) {
            var xhr = new XMLHttpRequest();
            xhr.open("POST", API + "/theirs", true);
            xhr.setRequestHeader("Content-Type", "text/plain; charset=utf-8");
            xhr.onload = function () {
                if (xhr.status === 200) {
                    resolve({ type: description.type, sdp: xhr.responseText });
                } else {
                    reject(new Error("their description was not taken"));
                }
            };
            xhr.onerror = function () {
                reject(new Error("call is over"));
            };
            xhr.send(description.sdp);
        });
    }

    /* Addresses go through app, both ways. */
    function link(connection) {
        var set = connection.setRemoteDescription;
        connection.setRemoteDescription = function (description) {
            return linked ? theirs(description).then(function (ours) {
                return set.call(connection, ours);
            }) : set.apply(connection, arguments);
        };
        var add = connection.addIceCandidate;
        connection.addIceCandidate = function (candidate) {
            if (!linked) {
                return add.apply(connection, arguments);
            }
            if (candidate?.candidate) {
                post("/candidate", candidate.candidate);
            }
            return Promise.resolve();
        };
        /* Page would tell them of each. */
        var told = Object.getOwnPropertyDescriptor(Native.prototype, "onicecandidate");
        Object.defineProperty(connection, "onicecandidate", {
            configurable: true,
            get: function () {
                return told.get.call(connection);
            },
            set: function (handler) {
                told.set.call(connection, linked ? null : handler);
            }
        });
    }

    if (Native) {
        var Watched = function (configuration) {
            var settings = configuration;
            if (fixedServers) {
                settings = {};
                for (var key in configuration || {}) {
                    settings[key] = configuration[key];
                }
                settings.iceServers = iceServersNow();
            }
            var connection = new Native(settings);
            if (fixedServers) {
                connection.setConfiguration = function () {};
            }
            speakConnectionState(connection);
            skipRtcpAddresses(connection);
            piiritVideo.watch(connection);
            if (linked) {
                link(connection);
            }
            connection.addEventListener("iceconnectionstatechange", function () {
                if (piiritVideo.passes(connection)) {
                    post("/state", connection.iceConnectionState);
                }
            });
            return connection;
        };
        Watched.prototype = Native.prototype;
        if (Native.generateCertificate) {
            Watched.generateCertificate = Native.generateCertificate;
        }
        window.RTCPeerConnection = Watched;
    }

    /*
     * Mic switched from app screen over unseen page. Page owns mic state and tells peer via
     * its switch (labelled with press's effect): press it, never kill track behind page.
     * Not drawn yet: retry.
     */
    var MUTE_LABEL = "Mute microphone";
    var UNMUTE_LABEL = "Unmute microphone";
    var wantMuted = null;
    var lookingAgain = false;
    function labelled(label) {
        return document.querySelector("[aria-label=\"" + label + "\"]");
    }
    function applyMute() {
        if (wantMuted === null) {
            return;
        }
        var press = labelled(wantMuted ? MUTE_LABEL : UNMUTE_LABEL);
        if (press) {
            press.click();
            return;
        }
        if (labelled(wantMuted ? UNMUTE_LABEL : MUTE_LABEL) || lookingAgain) {
            return;
        }
        lookingAgain = true;
        window.setTimeout(function () {
            lookingAgain = false;
            applyMute();
        }, 250);
    }

    /*
     * Host's ordered queue: hash commands plus mic commands. Long poll, so answers arrive
     * promptly.
     */
    var waiting = [];
    function apply() {
        if (waiting.length === 0) {
            return;
        }
        window.location.hash = waiting.shift();
        /* One per turn: two in one turn read as last. */
        window.setTimeout(apply, 0);
    }
    function listen() {
        var xhr = new XMLHttpRequest();
        xhr.open("GET", API + "/commands", true);
        xhr.onload = function () {
            if (xhr.status === 200) {
                var commands = [];
                try {
                    commands = JSON.parse(xhr.responseText) || [];
                } catch (err) {
                    commands = [];
                }
                var switched = false;
                for (var i = 0; i < commands.length; i++) {
                    if (commands[i] === "mute" || commands[i] === "unmute") {
                        wantMuted = commands[i] === "mute";
                        switched = true;
                    } else if (commands[i] === "sent") {
                        ringBack();
                    } else if (over) {
                        /* Too late: would open camera or mic again. */
                    } else if (commands[i].startsWith("over-")) {
                        over = true;
                        hush();
                        piiritVideo.over(commands[i].slice(5));
                    } else if (!piiritVideo.take(commands[i])) {
                        waiting.push(commands[i]);
                    }
                }
                apply();
                /* Last word only: presses would undo each other. */
                if (switched) {
                    applyMute();
                }
                listen();
            } else if (xhr.status !== 404) {
                window.setTimeout(listen, RETRY);
            }
            /* 404: call over, nothing more. */
        };
        xhr.onerror = function () {
            window.setTimeout(listen, RETRY);
        };
        xhr.send();
    }

    /* Session line: two calls that cross are settled as `ours_stays` (calls.rs). */
    var MARK = "a=x-piirit-crossing:1";
    function marked(sdp) {
        return sdp.replace(/\r\nm=/, "\r\n" + MARK + "\r\nm=");
    }

    function iceServers(heard) {
        linked = linked && heard;
        return new Promise(function (resolve) {
            var xhr = new XMLHttpRequest();
            xhr.open("GET", API + (heard ? "/ice" : "/ice-alone"), true);
            xhr.onload = function () {
                resolve(xhr.status === 200 ? xhr.responseText : "[]");
            };
            xhr.onerror = function () {
                resolve("[]");
            };
            xhr.send();
        });
    }

    window.calls = {
        /* Gathered offer; core places call. */
        startCall: function (offer) {
            placing = true;
            unsent = true;
            post("/start", marked(piiritWeak.ask(preferVp8(offer), piiritWeak.THEIRS)));
        },
        /* Page's answer to call it was opened on. */
        acceptCall: function (answer) {
            post("/accept", piiritWeak.ask(preferVp8(answer), piiritWeak.THEIRS));
        },
        /* Red button, any state; app removes page. */
        endCall: function () {
            post("/end", "");
        },
        /* JSON string; fetched so TURN credentials stay behind key. */
        getIceServers: function () {
            return (linked ? piiritVideo.microphone() : Promise.resolve(true)).then(iceServers);
        },
        /* Over page's placeholder, shown if host has none. */
        getAvatar: function () {
            return API + "/avatar";
        }
    };

    listen();
}());

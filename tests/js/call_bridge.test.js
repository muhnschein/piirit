/*
 * Call page bridge (`call_weak.js`, `call_video.js`, `calls.js`, as call host serves them)
 * before stand-in page and engine. Engine's camera/peer behaviour is a phone
 * question; here: everything the bridge decides (what page gets for camera,
 * which camera and limits, sender tracks, which page switch is pressed, host
 * reports, where pictures go).
 *
 * Run by `node --test tests/js/`, via rust/piirit-shim/tests/call_bridge_js.rs.
 * Fresh context per test; both files run under own names so coverage counts.
 */
"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const v8 = require("node:v8");
const vm = require("node:vm");

const SRC = path.join(__dirname, "..", "..", "rust", "piirit-shim", "src");
const FILES = ["call_weak.js", "call_video.js", "calls.js"].map((name) => {
    const file = path.join(SRC, name);
    return { file, code: fs.readFileSync(file, "utf8") };
});

/* ---- engine's side */

class Track {
    constructor(kind, label, settings) {
        this.kind = kind;
        this.label = label;
        this.settings = settings || {};
        this.enabled = true;
        this.muted = false;
        this.readyState = "live";
        this.listeners = {};
        this.log = null;
    }
    getSettings() {
        return this.settings;
    }
    clone() {
        const copy = new Track(this.kind, this.label, this.settings);
        copy.enabled = this.enabled;
        copy.copyOf = this;
        return copy;
    }
    stop() {
        this.readyState = "ended";
        if (this.log) {
            this.log.push("stop:" + this.label);
        }
    }
    addEventListener(name, fn) {
        (this.listeners[name] = this.listeners[name] || []).push(fn);
    }
    fire(name) {
        (this.listeners[name] || []).forEach((fn) => fn({ type: name }));
    }
}

class Stream {
    constructor(tracks) {
        this.tracks = tracks.slice();
    }
    getTracks() {
        return this.tracks.slice();
    }
    getVideoTracks() {
        return this.tracks.filter((t) => t.kind === "video");
    }
    getAudioTracks() {
        return this.tracks.filter((t) => t.kind === "audio");
    }
    addTrack(track) {
        if (this.tracks.indexOf(track) < 0) {
            this.tracks.push(track);
        }
    }
    removeTrack(track) {
        this.tracks = this.tracks.filter((t) => t !== track);
    }
}

class AudioContext {
    constructor() {
        this.state = "running";
        this.destination = {};
        this.played = [];
    }
    suspend() {
        this.state = "suspended";
        return Promise.resolve();
    }
    close() {
        this.state = "closed";
        return Promise.resolve();
    }
    resume() {
        this.state = "running";
        return Promise.resolve();
    }
    createBuffer(channels, length, rate) {
        return { channels, length, rate, copyToChannel(samples) { this.samples = samples; } };
    }
    createBufferSource() {
        const source = {
            connect(to) { source.to = to; },
            start: () => this.played.push(source)
        };
        return source;
    }
}

class Element {
    constructor(tag) {
        this.tagName = tag.toUpperCase();
        this.children = [];
        this.parentElement = null;
        this.attributes = {};
        this.style = {};
        this.textContent = "";
        this.listeners = {};
    }
    appendChild(child) {
        child.parentElement = this;
        this.children.push(child);
        return child;
    }
    addEventListener(name, fn, options) {
        (this.listeners[name] = this.listeners[name] || []).push({ fn, once: Boolean(options && options.once) });
    }
    fire(name) {
        const all = this.listeners[name] || [];
        this.listeners[name] = all.filter((one) => !one.once);
        all.forEach((one) => one.fn({ type: name }));
    }
}

/* World: everything a test reads afterwards. */
function makeWorld(search, options) {
    const opts = options || {};
    const log = [];
    const requests = [];
    const timers = [];
    const videos = [];
    const buttons = {};
    const classes = new Set();
    const connections = [];
    const head = new Element("head");
    const world = {
        log, requests, timers, videos, buttons, classes, connections, head,
        streams: [],
        windowListeners: {},
        documentListeners: {},
        cameraFails: opts.cameraFails || (() => false),
        cameraDelay: null
    };

    // Phone cameras as engine lists them. Default as Gecko on phone: names
    // say nothing of facing, facingMode weighed at nothing (first camera
    // opens whatever asked), no facingMode in track settings.
    const cameras = opts.cameras || [
        { deviceId: "cam-a", label: "camera 0", facing: "user" },
        { deviceId: "cam-b", label: "camera 1", facing: "environment" },
    ];
    function camera(one) {
        const settings = { deviceId: one.deviceId, width: 640, height: 480, frameRate: 30 };
        if (opts.reportsFacing) {
            settings.facingMode = one.facing;
        }
        const track = new Track("video", "camera-" + one.facing, settings);
        track.log = log;
        return track;
    }
    function pick(video) {
        if (typeof video === "object" && video.deviceId && video.deviceId.exact) {
            return cameras.find((one) => one.deviceId === video.deviceId.exact) || null;
        }
        const wanted = typeof video === "object" && video.facingMode ? video.facingMode.ideal : "";
        const facing = opts.honoursFacing && cameras.find((one) => one.facing === wanted);
        return facing || cameras[0];
    }

    // Camera modes as Gecko weighs them: size, max frame rate. Required value
    // (min, max, exact) no mode meets: opens nothing.
    const MODES = [
        { width: 640, height: 480, frameRate: 30 },
        { width: 1280, height: 720, frameRate: 30 },
    ];
    function meets(mode, video) {
        return ["width", "height", "frameRate"].every((key) => {
            const asked = video[key];
            if (typeof asked !== "object" || asked === null) {
                return true;
            }
            const have = mode[key];
            return !(asked.min > have || asked.max < have
                     || (asked.exact !== undefined && asked.exact !== have));
        });
    }
    function refusal(name, message) {
        const err = new Error(message);
        err.name = name;
        return err;
    }

    const mediaDevices = {
        getUserMedia(asked) {
            log.push("gum:" + JSON.stringify(asked));
            if (asked.video) {
                const one = pick(asked.video);
                if (!one || (typeof asked.video === "object"
                    && !MODES.some((mode) => meets(mode, asked.video)))) {
                    return Promise.reject(refusal("OverconstrainedError", "Constraints could be not satisfied."));
                }
                if (world.cameraFails(one.facing)) {
                    return Promise.reject(refusal("NotReadableError", "Failed to allocate videosource"));
                }
                const given = new Stream([camera(one)]);
                if (world.cameraDelay) {
                    return new Promise((resolve, reject) => {
                        world.cameraDelay = (failure) => (failure ? reject(failure) : resolve(given));
                    });
                }
                return Promise.resolve(given);
            }
            if (world.micFails && world.micFails()) {
                return Promise.reject(refusal("NotReadableError", "Failed to allocate audiosource"));
            }
            world.mics = (world.mics || 0) + 1;
            const mic = new Track("audio", "mic-" + world.mics);
            mic.log = log;
            const given = new Stream([mic]);
            world.streams.push(given);
            return Promise.resolve(given);
        },
        enumerateDevices() {
            log.push("enumerate");
            return Promise.resolve([{ kind: "audioinput", deviceId: "mic", label: "mic" }]
                .concat(cameras.map((one) => ({
                    kind: "videoinput", deviceId: one.deviceId, label: one.label
                }))));
        }
    };

    const document = {
        head,
        visibilityState: opts.visibilityState,
        addEventListener(name, fn, capture) {
            (world.documentListeners[name] = world.documentListeners[name] || []).push({ fn, capture });
        },
        documentElement: {
            classList: {
                add: (name) => classes.add(name),
                remove: (name) => classes.delete(name)
            }
        },
        createElement(tag) {
            const element = new Element(tag);
            if (tag === "canvas") {
                element.getContext = () => ({ fillRect() {} });
                if (!opts.noCaptureStream) {
                    element.captureStream = (rate) => {
                        log.push("captureStream:" + rate);
                        return new Stream([new Track("video", "blank")]);
                    };
                }
            }
            return element;
        },
        querySelector(selector) {
            const found = /aria-label="([^"]+)"/.exec(selector);
            return found && buttons[found[1]] ? buttons[found[1]] : null;
        },
        getElementsByTagName(tag) {
            return tag === "video" ? videos : [];
        },
        querySelectorAll() {
            return videos;
        }
    };

    class Sender {
        constructor(track) {
            this.track = track;
            this.parameters = { encodings: [{}] };
        }
        replaceTrack(track) {
            log.push("replace:" + (track ? track.label : "null"));
            this.track = track;
            return Promise.resolve();
        }
        getParameters() {
            return JSON.parse(JSON.stringify(this.parameters));
        }
        setParameters(parameters) {
            log.push("set:" + JSON.stringify(parameters.encodings));
            this.parameters = parameters;
            return Promise.resolve();
        }
    }

    class Channel {
        constructor(label) {
            this.label = label;
            this.listeners = [];
        }
        addEventListener(name, fn) {
            if (name === "message") {
                this.listeners.push(fn);
            }
        }
        say(data) {
            this.listeners.forEach((fn) => fn({ data }));
        }
    }

    class PeerConnection {
        constructor(configuration) {
            this.configuration = configuration;
            this.transceivers = [];
            this.listeners = {};
            this.channels = {};
            this.signalingState = "have-local-offer";
            /* Descriptions set, "ours:type" or "theirs:type sound asked for". */
            this.said = [];
            // Gecko from 113 on.
            if (!opts.noConnectionState) {
                this.connectionState = "new";
            }
            this.close = () => { this.connectionState = "closed"; };
            connections.push(this);
        }
        /* As engine: only what fits state. `world.refuses`: step that fails. */
        async describe(whose, description) {
            const { type, sdp } = description;
            const step = whose + ":" + type;
            const rate = /maxaveragebitrate=(\d+)/.exec(sdp || "");
            this.said.push(step + (whose === "theirs" && rate ? " " + rate[1] : ""));
            if (world.refuses === step) {
                throw refusal("OperationError", "no");
            }
            const next = {
                stable: { "ours:offer": "have-local-offer", "theirs:offer": "have-remote-offer" },
                "have-local-offer": { "theirs:answer": "stable", "ours:rollback": "stable" },
                "have-remote-offer": { "ours:answer": "stable", "theirs:rollback": "stable" }
            }[this.signalingState][step];
            if (!next) {
                throw refusal("InvalidStateError", step + " in " + this.signalingState);
            }
            this.signalingState = next;
            this.fire("signalingstatechange");
            // Gecko: link up after any negotiation, whatever became of it.
            if (next === "stable" && type !== "rollback" && this.iceConnectionState === "disconnected") {
                this.iceConnectionState = "connected";
                this.fire("iceconnectionstatechange");
            }
            return "engine's own";
        }
        setLocalDescription(description) {
            return this.describe("ours", description);
        }
        setRemoteDescription(description) {
            return this.describe("theirs", description);
        }
        createOffer() {
            return Promise.resolve({ type: "offer", sdp: "v=0\r\n" });
        }
        createAnswer() {
            return Promise.resolve({ type: "answer", sdp: "v=0\r\n" });
        }
        setConfiguration() {}
        async addIceCandidate(candidate) {
            this.said.push("address " + candidate.candidate);
        }
        get onicecandidate() {
            return this.heardBy || null;
        }
        set onicecandidate(fn) {
            this.heardBy = fn;
        }
        addEventListener(name, fn) {
            (this.listeners[name] = this.listeners[name] || []).push(fn);
        }
        fire(name, event) {
            (this.listeners[name] || []).forEach((fn) => fn(event || {}));
        }
        dispatchEvent(event) {
            this.fire(event.type, event);
        }
        addTrack(track) {
            const transceiver = {
                sender: new Sender(track),
                receiver: { track: new Track(track.kind, "remote-" + track.kind) },
                stopped: false
            };
            this.transceivers.push(transceiver);
            return transceiver.sender;
        }
        getTransceivers() {
            return this.transceivers;
        }
        getSenders() {
            return this.transceivers.map((t) => t.sender);
        }
        createDataChannel(label) {
            const channel = new Channel(label);
            this.channels[label] = channel;
            return channel;
        }
    }

    class XMLHttpRequest {
        open(method, url, later) {
            this.method = method;
            this.url = url;
            this.later = later;
        }
        setRequestHeader() {}
        send(body) {
            this.body = body;
            requests.push(this);
            // POST answered at once unless test holds host back; GET waits
            // for test.
            if (this.later === false || (this.method === "POST" && !world.holdPosts)) {
                this.done();
            }
        }
        /* `world.replies`: route to host's words. */
        done() {
            const said = world.replies?.[this.url.split("/").pop()];
            this.status = said === undefined ? 204 : 200;
            this.responseText = said;
            this.onload?.();
            if (this.onloadend) {
                this.onloadend();
            }
        }
    }

    if (opts.oldEngine) {
        delete PeerConnection.prototype.setConfiguration;
    }

    // Media element: srcObject accessor on prototype.
    function HTMLMediaElement() {}
    Object.defineProperty(HTMLMediaElement.prototype, "srcObject", {
        configurable: true,
        enumerable: true,
        get() { return this.held; },
        set(value) { this.held = value; }
    });
    world.newVideo = () => {
        const element = new Element("video");
        Object.setPrototypeOf(element, Object.assign(Object.create(HTMLMediaElement.prototype), {
            appendChild: Element.prototype.appendChild
        }));
        return element;
    };

    const window = {
        location: { search, hash: "" },
        navigator: { mediaDevices },
        document,
        XMLHttpRequest,
        RTCPeerConnection: PeerConnection,
        HTMLMediaElement: opts.mediaElement ? HTMLMediaElement : undefined,
        AudioContext: "audioContext" in opts ? opts.audioContext : class extends AudioContext {
            constructor(options) {
                super(options);
                world.contexts.push(new WeakRef(this));
            }
        },
        Event: class { constructor(type) { this.type = type; } },
        Promise,
        JSON,
        console: {
            log(...words) { world.console.push(["log", ...words]); },
            warn(...words) { world.console.push(["warn", ...words]); },
            error(...words) { world.console.push(["error", ...words]); }
        },
        setTimeout(fn, delay) {
            // Runs when test says, whatever delay; delay kept.
            const timer = () => fn();
            timer.delay = delay;
            timers.push(timer);
            return timers.length;
        },
        addEventListener(name, fn) {
            (world.windowListeners[name] = world.windowListeners[name] || []).push(fn);
        }
    };
    window.window = window;
    world.window = window;
    world.contexts = [];
    world.console = [];
    world.context = vm.createContext(window);
    for (const { file, code } of FILES) {
        vm.runInContext(code, world.context, { filename: file });
    }
    return world;
}

/* Let promises settle. */
function settle() {
    return new Promise((resolve) => setImmediate(resolve));
}

async function settleAll() {
    for (let i = 0; i < 5; i++) {
        await settle();
    }
}

/* Run waiting timers, once. */
function runTimers(world) {
    const due = world.timers.splice(0);
    due.forEach((fn) => fn());
}

/* Bridge's posts to `path`, parsed. */
function posts(world, route) {
    return world.requests
        .filter((r) => r.method === "POST" && r.url.endsWith(route))
        .map((r) => (route === "/video" ? JSON.parse(r.body) : r.body));
}

function lastVideo(world) {
    const all = posts(world, "/video");
    return all[all.length - 1];
}

/* Feed commands as host answers long poll. */
async function command(world, ...commands) {
    const waiting = world.requests.filter(
        (r) => r.method === "GET" && r.url.endsWith("/commands") && !r.answered
    );
    assert.ok(waiting.length > 0, "the bridge is not listening for commands");
    const xhr = waiting[waiting.length - 1];
    xhr.answered = true;
    xhr.status = 200;
    xhr.responseText = JSON.stringify(commands);
    xhr.onload();
    await settleAll();
}

/*
 * Page as bridge sees it: asks camera and mic, puts stream on peer connection
 * and own picture, draws camera switch acting on video tracks as page's does.
 */
async function page(world) {
    const connection = new world.window.RTCPeerConnection({ iceServers: [] });
    connection.createDataChannel("mutedState", { negotiated: true, id: 3 });
    const stream = await world.window.navigator.mediaDevices.getUserMedia({
        video: true,
        audio: true
    });
    stream.getTracks().forEach((track) => connection.addTrack(track, stream));

    const box = new Element("div");
    const picture = box.appendChild(new Element("video"));
    picture.srcObject = stream;
    world.videos.push(picture);

    const cameraOn = world.window.location.search.indexOf("noOutgoingVideoInitially") < 0;
    const pageSwitch = { on: cameraOn };
    function draw() {
        delete world.buttons["Start camera"];
        delete world.buttons["Stop camera"];
        // Switch drawn only over stream with video.
        if (stream.getVideoTracks().length === 0) {
            return;
        }
        const label = pageSwitch.on ? "Stop camera" : "Start camera";
        world.buttons[label] = {
            click() {
                world.log.push("press:" + label);
                pageSwitch.on = !pageSwitch.on;
                stream.getVideoTracks().forEach((t) => (t.enabled = pageSwitch.on));
                draw();
            }
        };
    }
    draw();
    stream.getVideoTracks().forEach((t) => (t.enabled = pageSwitch.on));
    // Moment later: bridge looks again for what it missed before page drew it.
    runTimers(world);
    await settleAll();
    return { connection, stream, picture, box, pageSwitch };
}

function videoSender(connection) {
    return connection.transceivers.find((t) => t.receiver.track.kind === "video").sender;
}

const VOICE = "?noOutgoingVideoInitially&key=ab12";
const VIDEO = "?&key=ab12";

/* tests */

test("a voice call opens no camera, and the page still has a video track", async () => {
    const world = makeWorld(VOICE);
    const { stream } = await page(world);

    const asked = world.log.filter((line) => line.startsWith("gum:"));
    assert.deepEqual(asked, ['gum:{"audio":true}'],
        "a voice call asked the engine for a camera");
    const video = stream.getVideoTracks();
    assert.equal(video.length, 1, "the page was given no video track to switch");
    assert.equal(video[0].label, "blank");
    assert.equal(video[0].enabled, false, "the blank track is not off");
    assert.ok(world.log.includes("captureStream:0"),
        "the blank track is a canvas that may draw frames");
    assert.deepEqual(lastVideo(world),
        { local: false, remote: false, localPainted: false, remotePainted: false, front: true, failed: false });
});

test("a video call opens the front camera, asked for VGA at 24 frames and nothing it must meet", async () => {
    const world = makeWorld(VIDEO);
    const { stream } = await page(world);

    const asked = world.log.filter((line) => line.startsWith("gum:"));
    assert.equal(asked[0], 'gum:{"audio":true}');
    const video = JSON.parse(asked[1].slice(4)).video;
    assert.deepEqual(video.facingMode, { ideal: "user" });
    assert.deepEqual(video.width, { ideal: 640 });
    assert.deepEqual(video.height, { ideal: 480 });
    assert.deepEqual(video.frameRate, { ideal: 24 });
    assert.deepEqual(stream.getVideoTracks().map((t) => t.label), ["camera-user"],
        "a camera that runs at 30 frames did not open");
    assert.equal(lastVideo(world).local, true);
});

test("switched on in a voice call, the camera replaces the blank track everywhere", async () => {
    const world = makeWorld(VOICE);
    const { connection, stream, pageSwitch } = await page(world);

    await command(world, "camera-on");

    assert.deepEqual(stream.getVideoTracks().map((t) => t.label), ["camera-user"],
        "the page's stream does not carry the camera");
    assert.equal(videoSender(connection).track.label, "camera-user",
        "the sender does not carry the camera");
    assert.ok(world.log.includes("press:Start camera"),
        "the page was not told the camera is on");
    assert.equal(pageSwitch.on, true);
    assert.equal(stream.getVideoTracks()[0].enabled, true);
    assert.equal(lastVideo(world).local, true);
});

test("switched off, the camera is let go and the blank track goes back", async () => {
    const world = makeWorld(VIDEO);
    const { connection, stream, box } = await page(world);
    const live = stream.getVideoTracks()[0];

    await command(world, "camera-off");

    assert.ok(world.log.includes("press:Stop camera"),
        "the page was not told the camera is off");
    assert.equal(live.readyState, "ended", "the camera was left open");
    assert.equal(videoSender(connection).track.label, "blank");
    assert.deepEqual(stream.getVideoTracks().map((t) => t.label), ["blank"]);
    assert.equal(lastVideo(world).local, false);
    assert.equal(box.style.display, "none", "an empty picture is still drawn");
});

/* Black frames of a track that is off keep the other end's sound waiting. */
/* ICE, then DTLS: packets flow. */
function flowing(connection) {
    connection.iceConnectionState = "connected";
    connection.fire("iceconnectionstatechange");
    connection.connectionState = "connected";
    connection.fire("connectionstatechange");
}

test("with the camera off, senders carry a blank track that is on, once packets flow", async () => {
    const world = makeWorld(VOICE);
    const { connection, stream } = await page(world);
    const sender = videoSender(connection);
    const own = stream.getVideoTracks()[0];
    assert.equal(sender.track, own);

    connection.iceConnectionState = "connected";
    connection.fire("iceconnectionstatechange");
    connection.connectionState = "connecting";
    connection.fire("connectionstatechange");
    assert.equal(sender.track, own, "replaced before packets flow: times are off then too");
    flowing(connection);
    const first = sender.track;
    assert.equal(first.copyOf, own);
    assert.equal(first.enabled, true);
    assert.equal(own.enabled, false, "the page's own track says the camera is on");

    // Up again: as it was.
    connection.connectionState = "disconnected";
    connection.fire("connectionstatechange");
    flowing(connection);
    assert.equal(sender.track, first);

    await command(world, "camera-on");
    assert.equal(sender.track.label, "camera-user");
    await command(world, "camera-off");
    assert.equal(sender.track.copyOf, stream.getVideoTracks()[0]);
    assert.equal(sender.track.enabled, true);
    assert.equal(stream.getVideoTracks()[0].enabled, false);
});

test("a camera switched off before the link is up gives way to a fresh blank track then", async () => {
    const world = makeWorld(VIDEO);
    const { connection } = await page(world);
    const sender = videoSender(connection);
    await command(world, "camera-off");
    const early = sender.track;
    assert.equal(early.label, "blank");

    flowing(connection);
    assert.notEqual(sender.track, early);
    assert.equal(sender.track.label, "blank");
    assert.equal(sender.track.enabled, true);
});

test("a camera that is on is not touched when the link comes up", async () => {
    const world = makeWorld(VIDEO);
    const { connection, stream } = await page(world);
    flowing(connection);
    assert.equal(videoSender(connection).track, stream.getVideoTracks()[0]);
});

test("turned, the open camera is let go before the other is opened, by its id", async () => {
    const world = makeWorld(VIDEO);
    const { connection, picture } = await page(world);
    assert.equal(picture.style.transform, "scaleX(-1)",
        "the front camera's picture is not mirrored");
    world.log.length = 0;

    await command(world, "facing-environment");

    const stop = world.log.indexOf("stop:camera-user");
    const open = world.log.findIndex((line) => line.startsWith("gum:") && line.includes('"cam-b"'));
    assert.ok(stop >= 0 && open > stop,
        "the second camera was asked for while the first was open: " + world.log);
    assert.equal(videoSender(connection).track.label, "camera-environment");
    assert.equal(picture.style.transform, "none", "the back camera's picture is mirrored");
    assert.equal(lastVideo(world).front, false);

    await command(world, "facing-user");
    assert.equal(videoSender(connection).track.label, "camera-user");
    assert.equal(picture.style.transform, "scaleX(-1)");
    assert.equal(lastVideo(world).front, true);
});

test("through a turn the picture keeps its mirroring until the other camera is in place", async () => {
    const world = makeWorld(VIDEO);
    const { picture } = await page(world);
    world.cameraDelay = true;

    await command(world, "facing-environment");
    assert.equal(picture.style.transform, "scaleX(-1)",
        "the front camera's last frame flipped round before the turn");
    assert.equal(lastVideo(world).front, false, "the app was not told of the turn at once");

    const finish = world.cameraDelay;
    world.cameraDelay = null;
    finish();
    await settleAll();
    assert.equal(picture.style.transform, "none", "the back camera's picture is mirrored");
});

test("a camera that will not turn falls back to the one it had", async () => {
    const world = makeWorld(VIDEO, { cameraFails: (facing) => facing === "environment" });
    const { connection } = await page(world);

    await command(world, "facing-environment");

    assert.equal(videoSender(connection).track.label, "camera-user");
    assert.deepEqual(lastVideo(world),
        { local: true, remote: false, localPainted: false, remotePainted: false, front: true, failed: false });
});

test("a camera that will not open is reported, and the page told it is off", async () => {
    const world = makeWorld(VIDEO, { cameraFails: () => true });
    const { stream, pageSwitch } = await page(world);

    assert.deepEqual(stream.getVideoTracks().map((t) => t.label), ["blank"],
        "the call has no video track to switch on later");
    assert.equal(lastVideo(world).failed, true, "the failure was not reported");
    assert.equal(lastVideo(world).error, "NotReadableError: Failed to allocate videosource",
        "the app is not told why the camera would not open");
    assert.equal(lastVideo(world).local, false);
    assert.ok(world.log.includes("press:Stop camera"));
    assert.equal(pageSwitch.on, false);
});

test("a camera that will not open says so every time it is asked for", async () => {
    const world = makeWorld(VOICE, { cameraFails: () => true });
    await page(world);

    await command(world, "camera-on");
    assert.equal(lastVideo(world).failed, true, "the first failure was not reported");
    const before = posts(world, "/video").length;
    await command(world, "camera-on");
    const after = posts(world, "/video").slice(before);
    assert.ok(after.some((said) => said.failed === false)
              && after[after.length - 1].failed === true,
        "a second failure is not news to the app: " + JSON.stringify(after));
});

/* Phone's cameras named as Gecko's plugins name them; front one dead (#328). */
const NAMED_CAMERAS = [
    { deviceId: "cam-r", label: "Droid rear camera", facing: "environment" },
    { deviceId: "cam-f", label: "Droid front camera", facing: "user" },
];
const FRONT_DEAD = { cameras: NAMED_CAMERAS, cameraFails: (facing) => facing === "user" };

test("a front camera that will not open makes way for the back one, and the call faces it", async () => {
    const world = makeWorld(VIDEO, FRONT_DEAD);
    const { connection, stream, picture, pageSwitch } = await page(world);

    assert.deepEqual(stream.getVideoTracks().map((t) => t.label), ["camera-environment"],
        "the back camera was not tried when the front one would not open");
    assert.equal(videoSender(connection).track.label, "camera-environment");
    assert.ok(world.log.some((line) => line.startsWith("gum:") && line.includes('"cam-r"')),
        "the back camera was not asked for by its id: " + world.log);
    assert.deepEqual(lastVideo(world),
        { local: true, remote: false, localPainted: false, remotePainted: false, front: false, failed: false });
    assert.equal(picture.style.transform, "none", "the back camera's picture is mirrored");
    assert.equal(pageSwitch.on, true, "the page's switch went off though a camera is open");
    assert.ok(posts(world, "/log").includes(
        "camera would not open: NotReadableError: Failed to allocate videosource; trying the other camera"),
        "the log does not say why the other camera opened: " + posts(world, "/log"));
});

test("switched on later, a front camera that will not open makes way for the back one", async () => {
    const world = makeWorld(VOICE, FRONT_DEAD);
    const { connection } = await page(world);

    await command(world, "camera-on");

    assert.equal(videoSender(connection).track.label, "camera-environment");
    assert.equal(lastVideo(world).front, false);
    assert.equal(lastVideo(world).failed, false);
});

test("when neither camera opens, the first one's reason is told and the call still faces front", async () => {
    const world = makeWorld(VIDEO, {
        cameras: NAMED_CAMERAS,
        cameraFails: (facing) => facing === "user" || world.backFails(),
    });
    world.backFails = () => true;
    const { stream } = await page(world);

    assert.equal(world.log.filter((line) => line.startsWith("gum:{\"video\"")).length, 2,
        "not both cameras were tried: " + world.log);
    assert.deepEqual(stream.getVideoTracks().map((t) => t.label), ["blank"]);
    assert.equal(lastVideo(world).failed, true);
    assert.equal(lastVideo(world).front, true, "a failed fallback left the call facing back");
    assert.equal(lastVideo(world).error, "NotReadableError: Failed to allocate videosource");
});

test("with one camera, one that will not open is not asked for again", async () => {
    const world = makeWorld(VIDEO, {
        cameras: [{ deviceId: "cam-f", label: "Droid front camera", facing: "user" }],
        cameraFails: () => true,
    });
    await page(world);

    assert.equal(world.log.filter((line) => line.startsWith("gum:{\"video\"")).length, 1,
        "the only camera was asked for twice: " + world.log);
    assert.equal(lastVideo(world).failed, true);
    assert.equal(lastVideo(world).front, true);
});

test("a camera that will not turn does not try a third way, it goes back", async () => {
    const world = makeWorld(VIDEO, { cameras: NAMED_CAMERAS, cameraFails: (facing) => facing === "environment" });
    const { connection } = await page(world);
    world.log.length = 0;

    await command(world, "facing-environment");

    const asked = world.log.filter((line) => line.startsWith("gum:"));
    assert.deepEqual(asked.map((line) => JSON.parse(line.slice(4)).video.deviceId.exact), ["cam-r", "cam-f"],
        "a failed turn asked for more than the other camera and then its own: " + asked);
    assert.equal(videoSender(connection).track.label, "camera-user");
    assert.equal(lastVideo(world).front, true);
    assert.ok(posts(world, "/log").some((line) => line.startsWith("camera would not turn:"))
              && !posts(world, "/log").some((line) => line.endsWith("trying the other camera")),
        "a failed turn was taken for a camera that would not open: " + posts(world, "/log"));
});

test("cameras without names: the other one is asked for by the way it faces", async () => {
    const world = makeWorld(VIDEO, { honoursFacing: true, cameraFails: (facing) => facing === "user" });
    const { connection } = await page(world);

    const asked = world.log.filter((line) => line.startsWith("gum:{\"video\""));
    assert.deepEqual(asked.map((line) => JSON.parse(line.slice(4)).video.facingMode), [
        { ideal: "user" }, { ideal: "environment" }]);
    assert.equal(videoSender(connection).track.label, "camera-environment");
    assert.equal(lastVideo(world).front, false);
});

test("a camera switched off while it opens is let go when it does", async () => {
    const world = makeWorld(VOICE);
    const { connection } = await page(world);
    world.cameraDelay = true;

    await command(world, "camera-on");
    const finish = world.cameraDelay;
    await command(world, "camera-off");
    world.cameraDelay = null;
    finish();
    await settleAll();

    assert.ok(world.log.includes("stop:camera-user"), "the late camera was left open");
    assert.equal(videoSender(connection).track.label, "blank");
    assert.equal(lastVideo(world).local, false);
});

test("the other end's picture is reported while it comes and they have it on", async () => {
    const world = makeWorld(VIDEO);
    const { connection } = await page(world);
    const theirs = new Track("video", "theirs");
    connection.fire("track", { track: theirs, streams: [new Stream([theirs])] });
    assert.equal(lastVideo(world).remote, true, "their picture was not reported");

    connection.channels.mutedState.say(JSON.stringify({ audioEnabled: true, videoEnabled: false }));
    assert.equal(lastVideo(world).remote, false, "a camera they switched off still counts");

    connection.channels.mutedState.say(JSON.stringify({ audioEnabled: true, videoEnabled: true }));
    assert.equal(lastVideo(world).remote, true);

    // Half a word: page rejects it, not taken.
    connection.channels.mutedState.say(JSON.stringify({ videoEnabled: false }));
    assert.equal(lastVideo(world).remote, true, "a word the page rejects was taken");
    assert.deepEqual(posts(world, "/log").filter((line) => line.startsWith("their camera:")),
        ["their camera: off, they say", "their camera: on, they say"]);

    theirs.muted = true;
    theirs.fire("mute");
    assert.equal(lastVideo(world).remote, false, "a picture with no frames still counts");

    connection.channels.mutedState.say("not json");
    assert.equal(lastVideo(world).remote, false);
});

test("in a voice call their picture counts only once they say their camera is on", async () => {
    // Their switched-off camera sends black frames, often before they say it is off: a picture
    // reported then turns the call to loudspeaker.
    const world = makeWorld(VOICE);
    const { connection } = await page(world);
    const theirs = new Track("video", "theirs");
    connection.fire("track", { track: theirs, streams: [new Stream([theirs])] });
    assert.equal(lastVideo(world).remote, false, "black frames before their word count as a picture");

    connection.channels.mutedState.say(JSON.stringify({ audioEnabled: true, videoEnabled: false }));
    assert.equal(lastVideo(world).remote, false);

    connection.channels.mutedState.say(JSON.stringify({ audioEnabled: true, videoEnabled: true }));
    assert.equal(lastVideo(world).remote, true, "a camera they switched on is not shown");

    connection.channels.mutedState.say(JSON.stringify({ audioEnabled: true, videoEnabled: false }));
    assert.equal(lastVideo(world).remote, false);
});

test("what the page says of the pictures and its commands is logged, and nothing else", async () => {
    const world = makeWorld(VIDEO);
    const { connection } = await page(world);
    const said = () => posts(world, "/log").filter((line) => line.startsWith("page"));
    const { console } = world.window;
    console.log("incStream.videoTracks() muted states:", [true]);
    console.log("sending ICE candidate to remote peer", { candidate: "candidate:1 1 udp 1 192.0.2.1 9 typ host" });
    console.log("a candidate, not about incoming media at all");
    console.log("incoming media not playing, will .play() it");
    console.log("incoming media not playing, will .play() it");
    console.log("incoming media is playing");
    console.warn("cannot set source for fallback audio element: element is not mounted");
    console.error("remote sent an invalid mutedState message", { videoEnabled: 1 });
    const cyclic = {};
    cyclic.self = cyclic;
    console.error("odd", cyclic);
    world.windowListeners.unhandledrejection[0]({ reason: new TypeError("no answer") });
    world.windowListeners.error[0]({});
    assert.deepEqual(said(), [
        "page: incStream.videoTracks() muted states: [true]",
        "page: incoming media not playing, will .play() it",
        "page: incoming media is playing",
        "page warn: cannot set source for fallback audio element: element is not mounted",
        "page error: remote sent an invalid mutedState message {\"videoEnabled\":1}",
        "page error: odd [object Object]",
        "page error: TypeError: no answer",
        "page error: an error"
    ]);
    assert.equal(world.console.length, 9, "the page's console no longer says what it is told");
    assert.deepEqual(world.console[1].slice(0, 2), ["log", "sending ICE candidate to remote peer"]);

    // Call state, in order.
    connection.signalingState = "have-local-offer";
    connection.fire("signalingstatechange");
    assert.equal(posts(world, "/log").at(-1), "signalling: have-local-offer");
});

test("negotiated, every video sender is held to the bitrate and frame caps", async () => {
    const world = makeWorld(VIDEO);
    const { connection } = await page(world);
    world.log.length = 0;
    connection.signalingState = "stable";
    connection.fire("signalingstatechange");

    const sets = world.log.filter((line) => line.startsWith("set:"));
    assert.deepEqual(sets, ['set:[{"maxBitrate":700000,"maxFramerate":24,"scaleResolutionDownBy":1}]'],
        "the video sender, and only it, was not capped: " + sets);
});

test("this end's picture fills the screen until theirs comes, then a corner", async () => {
    const world = makeWorld(VIDEO);
    const { connection, box, picture } = await page(world);
    // Page floats the box, margin around it, in a row of no height, and gives picture no height.
    const placed = () => [box.style.position, box.style.margin,
        picture.style.height, picture.style.objectFit];
    assert.equal(box.style.width, "100%");
    assert.equal(box.style.top, "0");
    assert.equal(box.style.display, "block");
    assert.deepEqual(placed(), ["fixed", "0", "100%", "cover"]);

    const theirs = new Track("video", "theirs");
    connection.fire("track", { track: theirs, streams: [new Stream([theirs])] });
    assert.equal(box.style.width, "27vw");
    assert.deepEqual([box.style.left, box.style.top, box.style.right], ["auto", "10vh", "4vw"],
        "the picture is not 4% in from the right and 10% down");
    assert.deepEqual(placed(), ["fixed", "0", "100%", "cover"]);

    // Theirs gone: full screen. Back: same corner.
    theirs.muted = true;
    theirs.fire("mute");
    assert.deepEqual([box.style.left, box.style.top, box.style.right, box.style.width],
        ["0", "0", "0", "100%"]);
    theirs.muted = false;
    theirs.fire("unmute");
    assert.deepEqual([box.style.left, box.style.top, box.style.right, box.style.width],
        ["auto", "10vh", "4vw", "27vw"]);
});

test("drawn small, the call shows their picture alone, ours only until theirs comes", async () => {
    const world = makeWorld(VIDEO);
    const { connection, box } = await page(world);
    await command(world, "small");
    assert.equal(box.style.display, "block", "nobody's picture is drawn");

    const theirs = new Track("video", "theirs");
    connection.fire("track", { track: theirs, streams: [new Stream([theirs])] });
    assert.equal(box.style.display, "none", "our picture is cut off in its corner");
    await command(world, "whole");
    assert.equal(box.style.display, "block", "our picture stays away");
    await command(world, "small");
    assert.equal(box.style.display, "none");
    assert.equal(lastVideo(world).local, true, "our camera went off with its picture");
    assert.equal(world.window.location.hash || "", "", "the page was handed our command");
});

test("in the background the pictures are not drawn", async () => {
    const world = makeWorld(VOICE);
    await page(world);
    await command(world, "hidden");
    assert.ok(world.classes.has("piirit-hidden"));
    await command(world, "shown");
    assert.ok(!world.classes.has("piirit-hidden"));
    const sheet = world.head.children.find((child) => child.tagName === "STYLE");
    assert.ok(sheet && /html\.piirit-hidden video/.test(sheet.textContent));
    assert.ok(/body \* \{ visibility: hidden !important; \}/.test(sheet.textContent),
        "the page's own controls are drawn");
});

test("the page's other commands still reach it, and the microphone its switch", async () => {
    const world = makeWorld(VOICE);
    await page(world);
    let pressed = 0;
    world.buttons["Mute microphone"] = { click: () => (pressed += 1) };

    await command(world, "camera-on", "onAnswer=abc", "mute");

    assert.equal(world.window.location.hash, "onAnswer=abc",
        "a hash command was taken for the camera's");
    assert.equal(pressed, 1, "the microphone's switch was not pressed");
});

test("a page drawn late still gets its switch pressed and its picture placed", async () => {
    const world = makeWorld(VOICE);
    const connection = new world.window.RTCPeerConnection({});
    const stream = await world.window.navigator.mediaDevices.getUserMedia({
        video: true, audio: true
    });
    stream.getTracks().forEach((track) => connection.addTrack(track, stream));
    await settleAll();
    await command(world, "camera-on");
    assert.ok(world.timers.length > 0, "nothing looks again for the switch");

    world.buttons["Start camera"] = { click: () => world.log.push("press:late") };
    const box = new Element("div");
    const picture = box.appendChild(new Element("video"));
    picture.srcObject = stream;
    world.videos.push(picture);
    runTimers(world);

    assert.ok(world.log.includes("press:late"), "the late switch was never pressed");
    assert.equal(box.style.display, "block", "the late picture was never placed");
});

/* Requests for relay servers; page asks as soon as it loads. */
function asksServers(world) {
    return world.requests.filter((r) => /\/ice(-alone)?$/.test(r.url));
}

const LINKED = "?noOutgoingVideoInitially&key=ab12&piiritLink";

test("the app connects the call: engine and other end see only the app's addresses", async () => {
    const world = makeWorld(LINKED);
    world.replies = { theirs: "v=0\r\na=from-host\r\n" };
    const servers = world.window.calls.getIceServers();
    await settleAll();
    assert.equal(asksServers(world).length, 0, "asked before it is known if there is a microphone");
    const { connection } = await page(world);
    const [ask] = asksServers(world);
    assert.match(ask.url, /\/ice$/);
    Object.assign(ask, { status: 200, responseText: "[]" }).onload();
    assert.equal(await servers, "[]");

    const set = [];
    const describe = connection.describe;
    connection.describe = function (whose, description) {
        set.push([whose, description.type, description.sdp]);
        return describe.call(this, whose, description);
    };
    await connection.setRemoteDescription({ type: "answer", sdp: "v=0\r\na=theirs\r\n" });
    assert.deepEqual(posts(world, "/theirs"), ["v=0\r\na=theirs\r\n"]);
    assert.deepEqual(set, [["theirs", "answer", "v=0\r\na=from-host\r\n"]]);

    const before = connection.said.length;
    await connection.addIceCandidate({ candidate: "candidate:1 1 udp 1 192.0.2.1 5 typ host" });
    await connection.addIceCandidate({ candidate: "" });
    await connection.addIceCandidate(null);
    assert.deepEqual(posts(world, "/candidate"), ["candidate:1 1 udp 1 192.0.2.1 5 typ host"]);
    assert.equal(connection.said.length, before, "the engine was given an address of theirs");
    connection.onicecandidate = () => assert.fail("the other end is told of the engine's address");
    assert.equal(connection.onicecandidate, null);

    world.replies = {};
    await assert.rejects(connection.setRemoteDescription({ type: "answer", sdp: "no" }));
});

test("an engine that takes servers only at the start gets the real ones, microphone or not", () => {
    const world = makeWorld(LINKED, { oldEngine: true });
    world.replies = { "ice-early": "[{\"urls\":[\"turn:192.0.2.1:3478\"]}]", ice: "[]" };
    const connection = new world.window.RTCPeerConnection({});
    assert.deepEqual(connection.configuration.iceServers, [{ urls: ["turn:192.0.2.1:3478"] }]);
});

test("without a microphone, or without the app's offer, the engine connects as ever", async () => {
    for (const search of [LINKED, VOICE]) {
        const world = makeWorld(search);
        const connection = new world.window.RTCPeerConnection({});
        const servers = world.window.calls.getIceServers();
        if (search === LINKED) {
            world.micFails = () => true;
            const media = world.window.navigator.mediaDevices;
            await assert.rejects(media.getUserMedia({ video: true, audio: true }));
            await settleAll();
            assert.equal(asksServers(world).length, 0, "the page asks once more, without a camera");
            await assert.rejects(media.getUserMedia({ audio: true }));
        }
        await settleAll();
        const [ask] = asksServers(world);
        assert.match(ask.url, search === LINKED ? /\/ice-alone$/ : /\/ice$/);
        Object.assign(ask, { status: 200, responseText: "[1]" }).onload();
        assert.equal(await servers, "[1]");
        await connection.setRemoteDescription({ type: "answer", sdp: "v=0\r\n" });
        await connection.addIceCandidate({ candidate: "theirs" });
        const mine = () => {};
        connection.onicecandidate = mine;
        assert.deepEqual(connection.said, ["theirs:answer", "address theirs"]);
        assert.equal(connection.onicecandidate, mine);
        assert.deepEqual([posts(world, "/theirs"), posts(world, "/candidate")], [[], []]);
    }
});

test("a microphone that will not open leaves nothing looking for the camera switch", async () => {
    const world = makeWorld(VOICE);
    world.micFails = () => true;
    const media = world.window.navigator.mediaDevices;
    // As page: again without camera, then on with an empty stream, no switch drawn.
    await assert.rejects(media.getUserMedia({ video: true, audio: true }));
    await assert.rejects(media.getUserMedia({ audio: true }));
    await command(world, "camera-on");
    assert.deepEqual([lastVideo(world).local, lastVideo(world).failed], [false, true],
        "the app still shows the camera on");
    assert.match(lastVideo(world).error, /audiosource/);
    runTimers(world);
    assert.equal(world.timers.length, 0, "the switch is looked for all call long");
});

test("a voice call whose microphone will not open says so, and its page is muted", async () => {
    const world = makeWorld(VOICE);
    world.micFails = () => true;
    // Page told off before it goes on: its switch is dead after.
    let pressed = 0;
    world.buttons["Mute microphone"] = { click: () => (pressed += 1) };
    const media = world.window.navigator.mediaDevices;
    await assert.rejects(media.getUserMedia({ video: true, audio: true }));
    assert.equal(pressed, 0, "muted while the page still asks again");
    const pressedThen = await media.getUserMedia({ audio: true }).then(() => null, () => pressed);
    assert.equal(pressedThen, 1, "the other end is told the microphone is on");
    await settleAll();
    assert.deepEqual([lastVideo(world).microphoneFailed, lastVideo(world).failed], [true, false]);
});

test("a microphone that opens when the page asks again still brings the camera", async () => {
    for (const search of [VIDEO, VOICE]) {
        const world = makeWorld(search);
        let failures = 1;
        world.micFails = () => failures-- > 0;
        let pressed = 0;
        world.buttons["Mute microphone"] = { click: () => (pressed += 1) };
        const media = world.window.navigator.mediaDevices;
        const connection = new world.window.RTCPeerConnection({});
        await assert.rejects(media.getUserMedia({ video: true, audio: true }));
        const stream = await media.getUserMedia({ audio: true });
        stream.getTracks().forEach((track) => connection.addTrack(track, stream));
        await settleAll();
        if (search === VOICE) {
            assert.equal(stream.getVideoTracks()[0].label, "blank", "no track for the camera to take");
            await command(world, "camera-on");
        }
        assert.equal(stream.getVideoTracks()[0].label, "camera-user", "the camera never opened");
        assert.deepEqual([lastVideo(world).local, lastVideo(world).failed], [true, false]);
        assert.equal(lastVideo(world).microphoneFailed, undefined, "a working microphone is said not to");
        assert.equal(pressed, 0, "a working microphone was muted");

        // Sound moved: this stream's microphone is the one shut and put back.
        await command(world, "microphone-off", "microphone-on");
        assert.equal(audioSender(connection).track.label, "mic-2");
    }
});

test("a page that never asked for video gets sound alone", async () => {
    const world = makeWorld(VOICE);
    const stream = await world.window.navigator.mediaDevices.getUserMedia({ audio: true });
    assert.deepEqual(stream.getTracks().map((track) => track.kind), ["audio"]);
});

test("a microphone that opens is not reported missing", async () => {
    const world = makeWorld(VOICE);
    await page(world);
    assert.equal(lastVideo(world).microphoneFailed, undefined);
});

test("a video call whose microphone will not open says its camera is off", async () => {
    const world = makeWorld(VIDEO);
    world.micFails = () => true;
    const media = world.window.navigator.mediaDevices;
    await assert.rejects(media.getUserMedia({ video: true, audio: true }));
    await assert.rejects(media.getUserMedia({ audio: true }));
    await settleAll();
    assert.deepEqual([lastVideo(world).local, lastVideo(world).failed], [false, true]);
    assert.equal(lastVideo(world).microphoneFailed, true);
});

test("a camera switched on over their picture goes to the corner", async () => {
    const world = makeWorld(VOICE);
    const { connection, box } = await page(world);
    const theirs = new Track("video", "theirs");
    connection.fire("track", { track: theirs, streams: [new Stream([theirs])] });
    connection.channels.mutedState.say(JSON.stringify({ audioEnabled: true, videoEnabled: true }));
    await command(world, "camera-on");
    await settleAll();
    assert.deepEqual([box.style.position, box.style.margin, box.style.width],
        ["fixed", "0", "27vw"]);
});

test("without a canvas to stand in, a voice call goes ahead without video", async () => {
    const world = makeWorld(VOICE, { noCaptureStream: true });
    const { stream } = await page(world);
    assert.equal(stream.getVideoTracks().length, 0);
    assert.deepEqual(lastVideo(world),
        { local: false, remote: false, localPainted: false, remotePainted: false, front: true, failed: false });
    // No switch drawn, ever: nothing keeps looking.
    world.timers.length = 0;
    await command(world, "camera-off");
    assert.equal(world.timers.length, 0, "the bridge looks forever for a switch");
    // Not asked for camera: audio-only retry.
    const audio = await world.window.navigator.mediaDevices.getUserMedia({ audio: true });
    assert.equal(audio.getVideoTracks().length, 0);
});

/* Session line of an offer whose sender settles crossing calls (calls.rs `ours_stays`). */
const MARK = "a=x-piirit-crossing:1";

test("a call answered here takes VP8 first too, and is not marked", async () => {
    const world = makeWorld(VIDEO);
    await page(world);
    world.window.calls.acceptCall("v=0\r\nm=video 9 UDP/TLS/RTP/SAVPF 126 120\r\n"
        + "a=rtpmap:126 H264/90000\r\na=rtpmap:120 VP8/90000\r\n");
    assert.deepEqual(posts(world, "/accept"), ["v=0\r\nm=video 9 UDP/TLS/RTP/SAVPF 120 126\r\n"
        + "a=rtpmap:126 H264/90000\r\na=rtpmap:120 VP8/90000\r\n"]);
});

test("an engine without connectionState tells the page by the ICE state", async () => {
    const world = makeWorld(VOICE, { noConnectionState: true });
    const { connection } = await page(world);
    const heard = [];
    connection.addEventListener("connectionstatechange", () => heard.push(connection.connectionState));
    for (const state of ["checking", "connected", "completed", "disconnected", "failed"]) {
        connection.iceConnectionState = state;
        connection.fire("iceconnectionstatechange");
    }
    assert.deepEqual(heard, ["connecting", "connected", "connected", "disconnected", "failed"]);
});

test("an engine with connectionState is left to it", async () => {
    const world = makeWorld(VOICE);
    const { connection } = await page(world);
    const heard = [];
    connection.addEventListener("connectionstatechange", () => heard.push(1));
    connection.iceConnectionState = "connected";
    connection.fire("iceconnectionstatechange");
    assert.equal(connection.connectionState, "new");
    assert.deepEqual(heard, []);
});

test("the page never hears of addresses for RTCP alone, which would send its offer too soon", async () => {
    const { connection } = await page(makeWorld(VOICE));
    const heard = [];
    connection.addEventListener("icecandidate", (event) => heard.push(event.candidate?.candidate));
    const say = (candidate) => {
        let stopped = false;
        const event = { candidate, stopImmediatePropagation: () => { stopped = true; } };
        connection.listeners.icecandidate.forEach((fn) => stopped || fn(event));
    };
    const ours = "candidate:1 1 UDP 2122252543 192.0.2.7 4002 typ host";
    say({ candidate: "candidate:1 2 UDP 2122252542 192.0.2.7 4003 typ host" });
    say({ candidate: ours });
    say({ candidate: "" });
    say(null);
    assert.deepEqual(heard, [ours, "", undefined]);
});

test("the ringback tone stands still until the call has left the phone", async () => {
    const said = [];
    class Tone {
        constructor(options) {
            this.options = options;
            this.state = "running";
        }
        suspend() { said.push("still"); }
        resume() { said.push("on"); }
    }
    const world = makeWorld(VOICE, { audioContext: Tone });
    await page(world);
    said.length = 0;
    const before = new world.window.AudioContext();
    assert.ok(before instanceof Tone);
    assert.deepEqual(said, [], "a sound made before the call is out was held");

    world.window.calls.startCall("v=0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 109\r\n");
    const tone = new world.window.AudioContext({ latencyHint: "playback" });
    assert.deepEqual(tone.options, { latencyHint: "playback" });
    const gone = new world.window.AudioContext();
    gone.state = "closed";
    assert.deepEqual(said, ["still", "still"]);
    await command(world, "sent");
    assert.deepEqual(said, ["still", "still", "on"]);
    assert.equal(world.window.location.hash, "", "the page was given a command it does not know");

    // Said again, or a later sound: nothing held, nothing started twice.
    await command(world, "sent");
    assert.equal(new world.window.AudioContext().state, "running");
    assert.deepEqual(said, ["still", "still", "on"]);
});

test("a call's end stops its ringback tone, closes its links and its camera, and sounds", async () => {
    const { world, connection } = await weakCall(VIDEO);
    world.window.calls.startCall("v=0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 109\r\n");
    const waiting = new world.window.AudioContext();
    await command(world, "sent");
    const ringing = new world.window.AudioContext();
    await command(world, "over-ended");
    assert.deepEqual([waiting.state, ringing.state], ["suspended", "suspended"]);
    assert.ok(world.log.includes("stop:camera-user"), "the camera stays on");
    assert.equal(connection.connectionState, "closed");
    const held = world.contexts[0].deref();
    assert.equal(held.state, "running");
    assert.equal(held.played.length, 1);
    assert.equal(held.played[0].buffer.length, world.window.piiritWeak.samples("ended").length);
    assert.equal(world.window.location.hash, "", "the page was given a command it does not know");
});

test("nothing opens camera or mic again once the call is over", async () => {
    const { world } = await weakCall(VIDEO);
    await command(world, "over-ended");
    const before = world.log.slice();
    for (const late of ["camera-on", "microphone-on", "facing-environment", "second"]) {
        await command(world, late);
    }
    assert.deepEqual(world.log, before);
    assert.equal(world.contexts[0].deref().played.length, 1);
});

test("a sound that starts within another is not cut off with it", async () => {
    const { world } = await weakCall(VOICE);
    const held = world.contexts[0].deref();
    const ends = () => world.timers.splice(0).filter((timer) => timer.delay < 1600 && timer.delay > 400);
    await command(world, "second");
    const first = ends();
    await command(world, "over-ended");
    const last = ends();
    first.forEach((timer) => timer());
    assert.equal(held.state, "running");
    last.forEach((timer) => timer());
    assert.equal(held.state, "suspended");
});

test("someone else calling sounds three times at most, and stops once they are gone", async () => {
    const { world } = await weakCall(VOICE);
    const held = world.contexts[0].deref();
    const turn = async () => {
        world.timers.splice(0).filter((timer) => timer.delay === 4000).forEach((timer) => timer());
        await settleAll();
        return held.played.length;
    };
    await command(world, "second");
    assert.equal(held.played.length, 1);
    assert.equal(held.played[0].buffer.length, world.window.piiritWeak.samples("second").length);
    assert.deepEqual([await turn(), await turn(), await turn(), await turn()], [2, 3, 3, 3]);

    await command(world, "second");
    await command(world, "second-gone");
    assert.deepEqual([await turn(), await turn()], [4, 4]);
    // Another at once: one row of sounds, not two.
    await command(world, "second");
    await command(world, "second");
    assert.deepEqual([held.played.length, await turn()], [6, 7]);
    await command(world, "over-ended");
    assert.deepEqual([held.played.length, await turn()], [8, 8]);
    assert.equal(world.window.location.hash, "", "the page was given a command it does not know");
});

test("a call placed here offers VP8 first, its retransmissions beside it", async () => {
    const world = makeWorld(VIDEO);
    await page(world);
    // As Sailfish Gecko writes offer with hardware H264 on: H264 first, VP8
    // after, each with its retransmission type.
    const offer = [
        "v=0",
        "m=audio 9 UDP/TLS/RTP/SAVPF 109 9 0 8 101",
        "a=rtpmap:109 opus/48000/2",
        "m=video 9 UDP/TLS/RTP/SAVPF 126 127 97 98 120 124 121 125 123 122 119",
        "a=rtpmap:126 H264/90000",
        "a=rtpmap:97 H264/90000",
        "a=rtpmap:120 VP8/90000",
        "a=rtpmap:121 VP9/90000",
        "a=rtpmap:123 ulpfec/90000",
        "a=rtpmap:122 red/90000",
        "a=rtpmap:127 rtx/90000",
        "a=fmtp:127 apt=126",
        "a=rtpmap:98 rtx/90000",
        "a=fmtp:98 apt=97",
        "a=rtpmap:124 rtx/90000",
        "a=fmtp:124 apt=120",
        "a=rtpmap:125 rtx/90000",
        "a=fmtp:125 apt=121",
        "a=rtpmap:119 rtx/90000",
        "a=fmtp:119 apt=122",
        "",
    ].join("\r\n");
    world.window.calls.startCall(offer);

    const sent = posts(world, "/start");
    assert.equal(sent.length, 1, "the offer was not sent");
    const lines = sent[0].split("\r\n");
    assert.equal(lines.find((line) => line.startsWith("m=video")),
        "m=video 9 UDP/TLS/RTP/SAVPF 120 124 126 127 97 98 121 125 123 122 119",
        "VP8 is not what the other end is asked for first");
    assert.equal(lines.find((line) => line.startsWith("m=audio")),
        "m=audio 9 UDP/TLS/RTP/SAVPF 109 9 0 8 101", "the voice's codecs moved");
    assert.deepEqual(lines.filter((line) => !/^(m=|a=(fmtp:109|(max)?ptime))/.test(line)),
        offer.split("\r\n").filter((line) => !line.startsWith("m="))
            .reduce((all, line) => all.concat(line, line === "v=0" ? MARK : []), []),
        "more of the offer changed than the order of its picture's codecs, the sound asked for and the mark");

    // No VP8 in offer: goes as is.
    const noVp8 = "v=0\r\nm=video 9 UDP/TLS/RTP/SAVPF 126 97\r\na=rtpmap:126 H264/90000\r\n";
    world.window.calls.startCall(noVp8);
    assert.equal(posts(world, "/start")[1], noVp8.replace("v=0", "v=0\r\n" + MARK));
});

test("their voice is asked for small, whoever calls", async () => {
    const world = makeWorld(VOICE);
    await page(world);
    const ours = "v=0\r\na=rtpmap:109 opus/48000/2\r\na=fmtp:109 maxplaybackrate=48000;stereo=1;useinbandfec=1\r\n";
    world.window.calls.startCall(ours);
    world.window.calls.acceptCall(ours);
    const asked = "v=0\r\na=rtpmap:109 opus/48000/2\r\n"
        + "a=fmtp:109 useinbandfec=1;stereo=0;maxaveragebitrate=24000;maxplaybackrate=16000\r\n"
        + "a=ptime:60\r\na=maxptime:60\r\n";
    assert.deepEqual(posts(world, "/start"), [asked]);
    assert.deepEqual(posts(world, "/accept"), [asked]);
});

test("a camera whose name says which way it faces is the one opened for that way", async () => {
    const world = makeWorld(VIDEO, {
        cameras: [
            { deviceId: "cam-r", label: "Back camera", facing: "environment" },
            { deviceId: "cam-f", label: "Front camera", facing: "user" },
        ],
    });
    const { connection, picture } = await page(world);
    assert.equal(videoSender(connection).track.label, "camera-user",
        "the front camera was not the one opened first");
    assert.equal(picture.style.transform, "scaleX(-1)");

    await command(world, "facing-environment");
    assert.equal(videoSender(connection).track.label, "camera-environment");
    await command(world, "facing-user");
    assert.equal(videoSender(connection).track.label, "camera-user",
        "turned back, the front camera was not found by its name");
});

test("a turn logs how long the other camera took to open, and to be drawn", async () => {
    const world = makeWorld(VIDEO);
    const { picture } = await page(world);
    assert.ok(posts(world, "/log").some((line) => line === "camera open: camera-user 640x480@30"),
        "the camera the call opened with is timed as a turn: " + posts(world, "/log"));
    // Picture loading first stream: not a turn.
    picture.fire("loadeddata");
    assert.ok(!posts(world, "/log").some((line) => line.startsWith("camera drawn")),
        "a picture drawn with no turn was timed: " + posts(world, "/log"));

    await command(world, "facing-environment");
    assert.ok(posts(world, "/log").some((line) =>
        /^camera open: camera-environment 640x480@30, \d+ ms after the turn$/.test(line)),
    "the turned-to camera's opening is not timed: " + posts(world, "/log"));
    picture.fire("loadeddata");
    picture.fire("loadeddata");
    const drawn = posts(world, "/log").filter((line) => line.startsWith("camera drawn"));
    assert.equal(drawn.length, 1, "its first picture is not timed, once: " + drawn);
    assert.match(drawn[0], /^camera drawn: \d+ ms after the turn$/);

    // On after off: camera not turned.
    await command(world, "camera-off");
    await command(world, "camera-on");
    picture.fire("loadeddata");
    const opens = posts(world, "/log").filter((line) => line.startsWith("camera open"));
    assert.match(opens[opens.length - 1], /^camera open: camera-\w+ 640x480@30$/,
        "a camera switched back on is timed as a turn");
    assert.equal(posts(world, "/log").filter((line) => line.startsWith("camera drawn")).length, 1);
});

test("a turn that fails, or ends switched off, leaves nothing timed for later", async () => {
    const world = makeWorld(VIDEO, { cameraFails: (facing) => facing === "environment" });
    const { picture } = await page(world);
    await command(world, "facing-environment");
    picture.fire("loadeddata");
    assert.ok(!posts(world, "/log").some((line) => line.includes("after the turn")),
        "the camera it fell back to is timed as the turn's: " + posts(world, "/log"));

    const slow = makeWorld(VIDEO);
    const shown = await page(slow);
    slow.cameraDelay = true;
    await command(slow, "facing-environment");
    await command(slow, "camera-off");
    slow.cameraDelay();
    await settleAll();
    slow.cameraDelay = null;
    await command(slow, "camera-on");
    shown.picture.fire("loadeddata");
    const opens = posts(slow, "/log").filter((line) => line.startsWith("camera open"));
    assert.match(opens[opens.length - 1], /^camera open: camera-\w+ 640x480@30$/,
        "a camera switched on later is timed from a turn switched off");
    assert.ok(!posts(slow, "/log").some((line) => line.startsWith("camera drawn")),
        "a camera switched on later is drawn as a turn's: " + posts(slow, "/log"));
});

test("the cameras are listed until the engine names them, then not again on every turn", async () => {
    const world = makeWorld(VIDEO);
    await page(world);
    await command(world, "facing-environment");
    await command(world, "facing-user");
    assert.equal(world.log.filter((line) => line === "enumerate").length, 1,
        "named cameras were listed again: " + world.log);

    const unnamed = makeWorld(VIDEO, {
        cameras: [
            { deviceId: "cam-a", label: "", facing: "user" },
            { deviceId: "cam-b", label: "", facing: "environment" },
        ],
    });
    const { connection } = await page(unnamed);
    await command(unnamed, "facing-environment");
    await command(unnamed, "facing-user");
    assert.equal(unnamed.log.filter((line) => line === "enumerate").length, 3,
        "cameras with no names yet were kept as they were: " + unnamed.log);
    assert.equal(videoSender(connection).track.label, "camera-user");
});

test("the back camera opened is the one the host names, and the log says which", async () => {
    const cameras = [
        { deviceId: "cam-f", label: "Droid front camera", facing: "user" },
        { deviceId: "cam-w", label: "Droid rear camera", facing: "environment" },
        { deviceId: "cam-m", label: "Droid rear camera", facing: "environment" },
    ];
    const opened = (world) => world.log.filter((line) => line.startsWith("gum:{\"video\""))
        .map((line) => JSON.parse(line.slice(4)).video.deviceId.exact);
    const opens = (world) => posts(world, "/log").filter((line) => line.startsWith("camera open"));

    const told = makeWorld(VIDEO, { cameras });
    await page(told);
    await command(told, "back-camera-1");
    await command(told, "facing-environment");
    assert.deepEqual(opened(told), ["cam-f", "cam-m"], "the main lens was not the one opened");
    assert.match(opens(told)[0], /^camera open: camera-user 640x480@30$/,
        "the one front camera is numbered");
    assert.match(opens(told)[1], /^camera open: camera-environment 640x480@30 \(2 of 2\), \d+ ms after the turn$/);
    assert.equal(told.window.location.hash, "", "the lens was passed on to the page");
    await command(told, "facing-user");
    assert.match(opens(told)[2], /^camera open: camera-user 640x480@30, \d+ ms after the turn$/,
        "the back lens's number was said of the front camera");

    // Host lens is back: front camera first.
    const fronts = makeWorld(VIDEO, { cameras: [
        { deviceId: "cam-f", label: "Droid front camera", facing: "user" },
        { deviceId: "cam-g", label: "Droid front camera", facing: "user" },
        ...cameras.slice(1),
    ] });
    await page(fronts);
    await command(fronts, "back-camera-1", "camera-off", "camera-on");
    assert.equal(opened(fronts).at(-1), "cam-f");

    // No lens told: first. Past last: last.
    const untold = makeWorld(VIDEO, { cameras });
    await page(untold);
    await command(untold, "facing-environment");
    assert.equal(opened(untold)[1], "cam-w");
    assert.match(opens(untold)[1], / \(1 of 2\), /);
    const past = makeWorld(VIDEO, { cameras });
    await page(past);
    await command(past, "back-camera-5", "facing-environment");
    assert.equal(opened(past)[1], "cam-m");
});

/* Their picture's layout: size and position vs page's box. */
function zoomOf(picture) {
    const { position, width, height, left, top } = picture.style;
    return [position, width, height, left, top].join(" ");
}

test("their picture is enlarged towards filling the screen, by no more than a third", async () => {
    const world = makeWorld(VIDEO);
    const { connection, picture: ours } = await page(world);
    const holder = new Element("div");
    const picture = holder.appendChild(new Element("video"));
    const theirs = new Track("video", "theirs");
    picture.srcObject = new Stream([theirs]);
    Object.assign(picture, { videoWidth: 0, videoHeight: 0 });
    Object.assign(holder, { clientWidth: 540, clientHeight: 1200 });
    world.videos.push(picture);

    // No frame yet: no size.
    connection.fire("track", { track: theirs, streams: [picture.srcObject] });
    assert.equal(zoomOf(picture), "relative 100.0% 100.0% 0.0% 0.0%");

    // Upright phone, taller screen: filled, cropped.
    Object.assign(picture, { videoWidth: 720, videoHeight: 1280 });
    picture.fire("resize");
    assert.equal(zoomOf(picture), "relative 125.0% 125.0% -12.5% -12.5%");
    assert.equal(holder.style.overflow, "hidden", "what is enlarged past the screen is not cut");
    assert.equal(picture.style.transform, undefined,
        "their picture is scaled: one more layer for the engine to put together");
    assert.equal(ours.style.transform, "scaleX(-1)", "our own picture was fitted as theirs");
    assert.equal(ours.style.width, undefined, "our own picture was fitted as theirs");

    // Held sideways: some bars go, not half.
    Object.assign(picture, { videoWidth: 1280, videoHeight: 720 });
    picture.fire("resize");
    assert.equal(zoomOf(picture), "relative 135.0% 135.0% -17.5% -17.5%");

    // Screen's own shape: nothing to enlarge.
    Object.assign(picture, { videoWidth: 540, videoHeight: 1200 });
    picture.fire("resize");
    assert.equal(zoomOf(picture), "relative 100.0% 100.0% 0.0% 0.0%");

    // Near screen shape: not enlarged by a pixel.
    Object.assign(picture, { videoWidth: 1079, videoHeight: 2400 });
    picture.fire("resize");
    assert.equal(zoomOf(picture), "relative 100.0% 100.0% 0.0% 0.0%");

    // Phone landscape, upright picture.
    Object.assign(picture, { videoWidth: 720, videoHeight: 1280 });
    Object.assign(holder, { clientWidth: 1200, clientHeight: 540 });
    world.windowListeners.resize.forEach((fn) => fn());
    assert.equal(zoomOf(picture), "relative 135.0% 135.0% -17.5% -17.5%");
});

test("their picture is fitted the moment the page gives it its stream", async () => {
    const world = makeWorld(VIDEO, { mediaElement: true });
    await page(world);
    const holder = new Element("div");
    const picture = holder.appendChild(world.newVideo());
    Object.assign(picture, { videoWidth: 720, videoHeight: 1280 });
    Object.assign(holder, { clientWidth: 540, clientHeight: 1200 });
    world.videos.push(picture);
    picture.srcObject = new Stream([new Track("video", "theirs")]);
    runTimers(world);
    assert.equal(zoomOf(picture), "relative 125.0% 125.0% -12.5% -12.5%");
});

test("what the camera says it faces is what is mirrored and reported", async () => {
    // One back camera: front asked, back given.
    const world = makeWorld(VIDEO, {
        reportsFacing: true,
        cameras: [{ deviceId: "cam-x", label: "camera 0", facing: "environment" }],
    });
    const { picture } = await page(world);
    assert.equal(lastVideo(world).front, false, "the back camera was reported as the front");
    assert.equal(picture.style.transform, "none", "the back camera's picture is mirrored");
});

test("a picture the page draws late is placed, however often it was looked for", async () => {
    const world = makeWorld(VIDEO);
    const connection = new world.window.RTCPeerConnection({});
    const channel = connection.createDataChannel("mutedState", { negotiated: true, id: 3 });
    const stream = await world.window.navigator.mediaDevices.getUserMedia({
        video: true, audio: true
    });
    stream.getTracks().forEach((track) => connection.addTrack(track, stream));
    await settleAll();
    // Their camera reports while ours is still loading: each report looks for
    // the picture.
    for (let i = 0; i < 8; i++) {
        channel.say(JSON.stringify({ audioEnabled: true, videoEnabled: i % 2 === 0 }));
    }
    for (let round = 0; round < 8; round++) {
        runTimers(world);
    }
    const box = new Element("div");
    const picture = box.appendChild(new Element("video"));
    picture.srcObject = stream;
    world.videos.push(picture);
    runTimers(world);

    assert.equal(box.style.display, "block",
        "the looks ran out before a picture drawn two seconds late");
});

test("the moment the page puts the stream on its picture, it is placed", async () => {
    const world = makeWorld(VIDEO, { mediaElement: true });
    const connection = new world.window.RTCPeerConnection({});
    const stream = await world.window.navigator.mediaDevices.getUserMedia({
        video: true, audio: true
    });
    stream.getTracks().forEach((track) => connection.addTrack(track, stream));
    await settleAll();
    // Long after: every look spent.
    for (let round = 0; round < 60; round++) {
        runTimers(world);
    }
    const box = new Element("div");
    const picture = box.appendChild(world.newVideo());
    world.videos.push(picture);
    picture.srcObject = stream;
    assert.equal(picture.held, stream, "the page's own srcObject was not kept");
    runTimers(world);

    assert.equal(box.style.display, "block", "the picture was not placed when it was drawn");
});

test("what only a phone shows is written to the app's log", async () => {
    const world = makeWorld(VIDEO);
    const { connection } = await page(world);
    assert.ok(posts(world, "/log").some((line) => /^camera open: camera-user 640x480@30/.test(line)),
        "the camera that opened is not logged: " + posts(world, "/log"));

    connection.localDescription = { sdp: [
        "v=0",
        "m=audio 9 UDP/TLS/RTP/SAVPF 109",
        "a=rtpmap:109 opus/48000/2",
        "m=video 9 UDP/TLS/RTP/SAVPF 120 124 126",
        "a=sendrecv",
        "a=rtpmap:120 VP8/90000",
        "a=rtpmap:124 rtx/90000",
        "a=rtpmap:126 H264/90000",
    ].join("\r\n") };
    connection.remoteDescription = { sdp: [
        "v=0",
        "m=video 9 UDP/TLS/RTP/SAVPF 126",
        "a=recvonly",
        "a=rtpmap:126 H264/90000",
        "m=video 0 UDP/TLS/RTP/SAVPF 120",
        "a=rtpmap:120 VP8/90000",
    ].join("\r\n") };
    connection.signalingState = "stable";
    connection.fire("signalingstatechange");
    assert.ok(posts(world, "/log").includes(
        "video, ours: sendrecv VP8,H264 | theirs: recvonly H264; rejected VP8"),
        "the negotiated codecs are not logged: " + posts(world, "/log"));

    const track = connection.transceivers[1].receiver.track;
    track.muted = true;
    connection.fire("track", { track, streams: [] });
    track.muted = false;
    track.fire("unmute");
    const lines = posts(world, "/log");
    assert.ok(lines.includes("their picture: track muted, in no stream"), String(lines));
    assert.ok(lines.includes("their picture: frames"), String(lines));

    // No stats: connected, nothing logged.
    await connect(world, connection, "connected");
    assert.equal(statLines(world).length, 0);
});

/* Gecko getStats: RTP each way, codecs. */
function callStats(extra) {
    return new Map([
        ["c1", { id: "c1", type: "codec", mimeType: "video/VP8" }],
        ["c2", { id: "c2", type: "codec", mimeType: "video/H264" }],
        ["o1", {
            type: "outbound-rtp", kind: "video", codecId: "c1", frameWidth: 480, frameHeight: 640,
            framesEncoded: 100, bytesSent: 300000, pliCount: 2, firCount: 0, nackCount: 1
        }],
        ["o2", { type: "outbound-rtp", kind: "audio", bytesSent: 5 }],
        ["i1", {
            type: "inbound-rtp", mediaType: "video", codecId: "c2",
            framesDecoded: 50, bytesReceived: 100000, packetsLost: 3
        }],
        ["r1", { type: "inbound-rtp", kind: "video", isRemote: true, framesDecoded: 9 }],
    ].concat(extra || []));
}

function statLines(world) {
    return posts(world, "/log").filter((line) => line.startsWith("video sent:"));
}

async function connect(world, connection, state) {
    connection.iceConnectionState = state;
    connection.fire("iceconnectionstatechange");
    runTimers(world);
    await settleAll();
}

test("once the call connects, what goes each way is logged, and again when the camera turns", async () => {
    const world = makeWorld(VIDEO);
    const { connection, picture } = await page(world);
    picture.paused = false;
    picture.videoWidth = 480;
    picture.videoHeight = 640;
    picture.mozPaintedFrames = 240;
    // Theirs hidden by page; engine counts no paint.
    const holder = new Element("div");
    const theirs = holder.appendChild(new Element("video"));
    theirs.srcObject = new Stream([new Track("video", "theirs")]);
    Object.assign(theirs, { paused: false, videoWidth: 352, videoHeight: 640 });
    holder.style.display = "none";
    world.videos.push(theirs);
    connection.getStats = () => Promise.resolve(callStats());
    const line = "video sent: VP8 480x640 100 frames 3000 B/frame PLI 2 FIR 0 NACK 1"
        + " (camera on live; ours playing 480x640 painted 240; theirs hidden playing 352x640 painted ?)"
        + " | got: H264 50 frames 2000 B/frame PLI 0 FIR 0 NACK 0 lost 3";

    // Turned while connecting: nothing goes yet.
    await command(world, "facing-environment");
    runTimers(world);
    await settleAll();
    await connect(world, connection, "checking");
    assert.equal(statLines(world).length, 0, "logged before the call connected");

    await connect(world, connection, "connected");
    assert.deepEqual(statLines(world), [line, line, line]);

    // Reconnected: not a new call.
    await connect(world, connection, "completed");
    assert.equal(statLines(world).length, 3, "logged again for the same connection");

    // Turned twice before logged: one round, last.
    await command(world, "facing-user");
    await command(world, "facing-environment");
    runTimers(world);
    await settleAll();
    assert.equal(statLines(world).length, 6, String(statLines(world)));
});

test("what a sender sends is told apart, and stats that say little say what they can", async () => {
    const world = makeWorld(VOICE);
    const { connection, picture } = await page(world);
    picture.paused = true;
    connection.getStats = () => Promise.resolve(new Map([
        ["o1", { type: "outbound-rtp", kind: "video", framesEncoded: 0, keyFramesEncoded: 0 }],
    ]));
    flowing(connection);
    // First sample: blank track; others none.
    const due = world.timers.splice(0);
    due.slice(0, -2).forEach((fn) => fn());
    videoSender(connection).track = null;
    due.slice(-2).forEach((fn) => fn());
    await settleAll();
    assert.deepEqual(statLines(world).map((line) => line.replace(/.* \(|;.*/g, "")),
        ["blank on live", "nothing", "nothing"]);
    assert.equal(statLines(world)[0], "video sent: 0 frames 0 key PLI 0 FIR 0 NACK 0"
        + " (blank on live; ours hidden paused 0x0 painted ?; theirs not drawn) | got: none");

    connection.getStats = () => Promise.reject(new Error("closed"));
    await command(world, "camera-on");
    runTimers(world);
    await settleAll();
    assert.ok(posts(world, "/log").includes("video stats: closed"), String(posts(world, "/log")));
});

test("this end's picture, left paused, is asked to play until it does", async () => {
    const world = makeWorld(VIDEO);
    const { connection, picture } = await page(world);
    let plays = 0;
    picture.paused = true;
    // Refused, as engine refuses early play.
    picture.play = () => {
        plays += 1;
        return Promise.reject(new Error("NotAllowedError"));
    };
    connection.channels.mutedState.say(JSON.stringify({ audioEnabled: true, videoEnabled: true }));
    await settleAll();
    assert.equal(plays, 1, "a paused picture was not asked to play");
    runTimers(world);
    await settleAll();
    assert.equal(plays, 2, "a picture still paused was not asked again");

    picture.paused = false;
    runTimers(world);
    runTimers(world);
    assert.equal(plays, 2, "a playing picture was asked to play");
});

test("a picture that never plays is asked a bounded number of times, and logged", async () => {
    const world = makeWorld(VIDEO);
    const { connection, picture } = await page(world);
    let plays = 0;
    picture.paused = true;
    picture.play = () => {
        plays += 1;
    };
    connection.channels.mutedState.say(JSON.stringify({ audioEnabled: true, videoEnabled: false }));
    for (let round = 0; round < 60; round++) {
        runTimers(world);
    }
    // Laid out again: looks stay spent.
    connection.channels.mutedState.say(JSON.stringify({ audioEnabled: true, videoEnabled: true }));
    runTimers(world);
    assert.ok(plays > 10 && plays <= 42, "asked to play " + plays + " times");
    assert.deepEqual(posts(world, "/log").filter((line) => line.startsWith("our picture:")),
        ["our picture: it never played"]);
});

test("what goes to the host goes one request at a time, in the order it was said", async () => {
    const world = makeWorld(VIDEO);
    world.holdPosts = true;
    await page(world);
    const sent = () => world.requests.filter((r) => r.method === "POST");
    assert.equal(sent().length, 1, "a request went before the one ahead of it was answered");
    assert.ok(sent()[0].timeout > 0, "a request never answered would hold the rest for good");

    // Answered, failed, or given up: next goes.
    while (sent().some((r) => r.status === undefined)) {
        const waiting = sent().filter((r) => r.status === undefined);
        assert.equal(waiting.length, 1, "two requests in flight at once");
        waiting[0].done();
    }
    const said = sent().map((r) => r.url.replace(/.*\//, "/") + " " + r.body);
    assert.ok(/^\/log camera open: /.test(said[0]), String(said));
    assert.equal(said[said.length - 2], '/log reported: {"local":true,"remote":false,"localPainted":false,"remotePainted":false,"front":true,"failed":false}');
    assert.equal(said[said.length - 1], '/video {"local":true,"remote":false,"localPainted":false,"remotePainted":false,"front":true,"failed":false}');

    // Nothing waiting: next sent at once.
    world.holdPosts = false;
    world.window.console.warn("later");
    assert.equal(sent().at(-1).body, "page warn: later");
});

/*
 * Their picture: own box, playing, sized, `painted` frames painted (undefined:
 * none said). Each time stream given to it is counted.
 */
function theirPicture(world, connection, painted) {
    const holder = new Element("div");
    const picture = holder.appendChild(new Element("video"));
    const track = new Track("video", "theirs");
    const stream = new Stream([track]);
    const seen = { given: 0, moves: [], onGiven: () => {} };
    let source = stream;
    Object.defineProperty(picture, "srcObject", {
        get: () => source,
        set(value) {
            source = value;
            seen.given += 1;
            seen.onGiven();
        }
    });
    stream.removeTrack = (one) => {
        seen.moves.push("off:" + one.label);
        Stream.prototype.removeTrack.call(stream, one);
    };
    stream.addTrack = (one) => {
        seen.moves.push("on:" + one.label);
        Stream.prototype.addTrack.call(stream, one);
    };
    Object.assign(picture, { paused: false, videoWidth: 352, videoHeight: 640 });
    if (painted !== undefined) {
        picture.mozPaintedFrames = painted;
    }
    world.videos.push(picture);
    connection.fire("track", { track, streams: [stream] });
    return { picture, holder, seen };
}

function paintLines(world) {
    return posts(world, "/log").filter((line) => / picture( put back|: still)/.test(line));
}

test("a picture on the screen that paints nothing is put back, and only so often", async () => {
    const world = makeWorld(VIDEO);
    const { connection, picture: ours, stream } = await page(world);
    Object.assign(ours, { paused: false, videoWidth: 480, videoHeight: 640, mozPaintedFrames: 0 });
    const moves = [];
    const removeTrack = stream.removeTrack.bind(stream);
    stream.removeTrack = (one) => {
        moves.push("off:" + one.label);
        removeTrack(one);
    };
    // Theirs paints all along.
    const { picture, seen } = theirPicture(world, connection, 10);
    // Said again before look: still one look a round.
    for (let i = 0; i < 4; i++) {
        connection.channels.mutedState.say(JSON.stringify({ audioEnabled: true, videoEnabled: i % 2 === 0 }));
    }
    connection.channels.mutedState.say(JSON.stringify({ audioEnabled: true, videoEnabled: true }));

    // One look to see where each stands; next finds ours unpainted.
    runTimers(world);
    picture.mozPaintedFrames += 24;
    assert.equal(paintLines(world).length, 0, "put back before it had a look's time to paint");
    runTimers(world);
    // Looked at soon while yet to show.
    assert.deepEqual(paintLines(world), ["our picture put back: nothing painted in 0.5 s"]);
    assert.deepEqual(moves, ["off:camera-user"], "our picture's frames were not taken off and put on");
    assert.deepEqual(stream.getVideoTracks().map((t) => t.label), ["camera-user"]);
    assert.equal(ours.srcObject, stream);
    // Put back: own look's time to paint.
    picture.mozPaintedFrames += 24;
    runTimers(world);
    assert.equal(paintLines(world).length, 1, "put back again without a look's time to paint");

    // Painting again: left as is.
    for (let round = 0; round < 4; round++) {
        ours.mozPaintedFrames += 24;
        picture.mozPaintedFrames += 24;
        runTimers(world);
    }
    assert.equal(paintLines(world).length, 1, String(paintLines(world)));

    // Never paints: put back three times in all, said once, then left.
    for (let round = 0; round < 20; round++) {
        picture.mozPaintedFrames += 24;
        runTimers(world);
    }
    // Once shown, looked at less often.
    assert.deepEqual(paintLines(world), [
        "our picture put back: nothing painted in 0.5 s",
        "our picture put back: nothing painted in 2 s",
        "our picture put back: nothing painted in 2 s",
        "our picture: still not painted"
    ]);
    assert.equal(seen.given, 0, "their picture, painting, was put back");

    // Theirs stops painting: counted on own.
    for (let round = 0; round < 20; round++) {
        runTimers(world);
    }
    assert.deepEqual(paintLines(world).slice(4), [
        "their picture put back: nothing painted in 2 s",
        "their picture put back: nothing painted in 2 s",
        "their picture put back: nothing painted in 2 s",
        "their picture: still not painted"
    ]);
    assert.equal(seen.given, 3);
});

test("a picture hidden, paused, or with no frame yet is not put back", async () => {
    const world = makeWorld(VIDEO);
    const { connection, box, picture: ours } = await page(world);
    Object.assign(ours, { paused: true, videoWidth: 480, videoHeight: 640, mozPaintedFrames: 0 });
    const { picture, holder, seen } = theirPicture(world, connection, 0);
    // Frame, then none: look time restarts on next.
    runTimers(world);
    picture.videoWidth = 0;
    for (let round = 0; round < 6; round++) {
        runTimers(world);
    }
    // New picture: own look's time.
    picture.videoWidth = 352;
    runTimers(world);
    const again = theirPicture(world, connection, 0);
    world.videos.splice(world.videos.indexOf(picture), 1);
    runTimers(world);
    assert.deepEqual(paintLines(world), [], "a picture drawn anew was put back at once");
    again.holder.style.display = "none";
    box.style.display = "none";
    ours.paused = false;
    for (let round = 0; round < 6; round++) {
        runTimers(world);
    }
    assert.deepEqual(paintLines(world), []);
    assert.equal(seen.given + again.seen.given, 0);
    assert.equal(world.timers.length, 0, "nothing on the screen, and still looked at");
});

test("where the engine does not count what it paints, each picture is put back once", async () => {
    const world = makeWorld(VIDEO);
    const { connection, picture: ours } = await page(world);
    Object.assign(ours, { paused: false, videoWidth: 480, videoHeight: 640 });
    const { seen } = theirPicture(world, connection);
    for (let round = 0; round < 12; round++) {
        runTimers(world);
    }
    assert.deepEqual(paintLines(world).sort(), [
        "our picture put back: the engine does not say what it painted",
        "their picture put back: the engine does not say what it painted"
    ]);
    assert.equal(seen.given, 1);
    assert.deepEqual(seen.moves, ["off:theirs", "on:theirs"]);
});

test("a picture put back is asked to play until it does: it carries their voice", async () => {
    const world = makeWorld(VOICE);
    const { connection } = await page(world);
    const { picture, seen } = theirPicture(world, connection);
    let plays = 0;
    picture.play = () => {
        plays += 1;
        return Promise.reject(new Error("NotAllowedError"));
    };
    // Given stream again: starts paused.
    seen.onGiven = () => {
        picture.paused = true;
    };
    runTimers(world);
    runTimers(world);
    assert.equal(seen.given, 1);
    assert.equal(plays, 1, "a picture put back paused was not asked to play");
    runTimers(world);
    runTimers(world);
    await settleAll();
    assert.equal(plays, 3, "a picture still paused was not asked again");
    picture.paused = false;
    runTimers(world);
    runTimers(world);
    assert.equal(plays, 3, "a playing picture was asked to play");
});

test("in the background, or with the page held hidden, the pictures are not looked at", async () => {
    const world = makeWorld(VIDEO, { visibilityState: "visible" });
    const { connection, picture: ours } = await page(world);
    assert.equal(posts(world, "/log")[0], "visibility: visible");
    Object.assign(ours, { paused: false, videoWidth: 480, videoHeight: 640, mozPaintedFrames: 0 });
    theirPicture(world, connection, 0);
    await command(world, "hidden");
    for (let round = 0; round < 6; round++) {
        runTimers(world);
    }
    assert.deepEqual(paintLines(world), []);
    assert.equal(world.timers.length, 0, "looked at in the background");

    // In front again: looked at again.
    await command(world, "shown");
    runTimers(world);
    runTimers(world);
    assert.equal(paintLines(world).length, 2, String(paintLines(world)));

    // Engine holds page hidden: said, not looked at.
    world.window.document.visibilityState = "hidden";
    world.documentListeners.visibilitychange.forEach((one) => one.fn());
    assert.equal(posts(world, "/log").at(-1), "visibility: hidden");
    for (let round = 0; round < 6; round++) {
        runTimers(world);
    }
    assert.equal(paintLines(world).length, 2, String(paintLines(world)));
    assert.equal(world.timers.length, 0);
    world.window.document.visibilityState = "visible";
    world.documentListeners.visibilitychange.forEach((one) => one.fn());
    assert.ok(world.timers.length > 0, "shown again, and nothing looks");
});

test("every press of one of the page's buttons is logged, and by whom", async () => {
    const world = makeWorld(VOICE);
    await page(world);
    const [press] = world.documentListeners.click;
    assert.equal(press.capture, true, "a press the page stops would go unlogged");
    const button = new Element("button");
    button.getAttribute = (name) => (name === "aria-label" ? "Mute microphone" : null);
    const icon = button.appendChild(new Element("svg"));
    icon.getAttribute = () => null;
    press.fn({ target: icon, isTrusted: true });
    press.fn({ target: button, isTrusted: false });
    press.fn({ target: new Element("div"), isTrusted: true });
    assert.deepEqual(posts(world, "/log").filter((line) => line.startsWith("pressed: ")), [
        "pressed: Mute microphone, by a touch",
        "pressed: Mute microphone, by the app"
    ]);
});

test("a picture is said to show once it paints a frame, and black until then", async () => {
    const world = makeWorld(VIDEO);
    const { connection, picture: ours } = await page(world);
    Object.assign(ours, { paused: false, videoWidth: 480, videoHeight: 640, mozPaintedFrames: 7 });
    // Turned: other camera given, yet to show, whatever it painted before.
    await command(world, "facing-environment");
    assert.equal(lastVideo(world).localPainted, false);
    runTimers(world);
    assert.equal(lastVideo(world).localPainted, false, "said to show what it has not painted");
    ours.mozPaintedFrames += 1;
    runTimers(world);
    assert.equal(lastVideo(world).localPainted, true, "a picture that painted is still said to be black");
    // Turned back: black until paints.
    await command(world, "facing-user");
    assert.equal(lastVideo(world).localPainted, false, "turned, the picture is still said to show");
    ours.mozPaintedFrames += 1;
    runTimers(world);
    assert.equal(lastVideo(world).localPainted, true);

    // Theirs comes: black first.
    const { picture } = theirPicture(world, connection, 3);
    assert.equal(lastVideo(world).remote, true);
    assert.equal(lastVideo(world).remotePainted, false);
    runTimers(world);
    assert.equal(lastVideo(world).remotePainted, false);
    picture.mozPaintedFrames += 1;
    runTimers(world);
    assert.equal(lastVideo(world).remotePainted, true);
    assert.equal(lastVideo(world).localPainted, true, "theirs coming made ours black");

    // Hidden: nothing shown; back: paints again.
    picture.parentElement.style.display = "none";
    runTimers(world);
    assert.equal(lastVideo(world).remotePainted, false, "a hidden picture is said to show");
    picture.parentElement.style.display = "block";
    runTimers(world);
    assert.equal(lastVideo(world).remotePainted, false, "shown again, said to show before it painted");
    assert.deepEqual(paintLines(world).filter((line) => line.startsWith("their")), [],
        "shown again, put back without a look's time to paint");
    picture.mozPaintedFrames += 1;
    runTimers(world);
    assert.equal(lastVideo(world).remotePainted, true);

    // Drawn anew: black until it paints.
    world.videos.splice(world.videos.indexOf(picture), 1);
    const again = theirPicture(world, connection, 9).picture;
    assert.equal(lastVideo(world).remotePainted, false, "a picture drawn anew is said to show");
    again.mozPaintedFrames += 1;
    runTimers(world);
    assert.equal(lastVideo(world).remotePainted, true);
});

test("a picture yet to show is looked at sooner than one that shows", async () => {
    const world = makeWorld(VIDEO);
    const { connection, picture: ours } = await page(world);
    Object.assign(ours, { paused: false, videoWidth: 480, videoHeight: 640, mozPaintedFrames: 0 });
    await command(world, "shown");
    ours.mozPaintedFrames += 1;
    runTimers(world);
    assert.equal(lastVideo(world).localPainted, true);
    // Said again: still one look to come.
    const timers = world.timers.length;
    for (let i = 0; i < 4; i++) {
        connection.channels.mutedState.say(JSON.stringify({ audioEnabled: true, videoEnabled: true }));
    }
    assert.equal(world.timers.length, timers, "each report started a look of its own");

    // Theirs never paints: looked at sooner, put back after a look.
    const { picture } = theirPicture(world, connection, 0);
    assert.equal(world.timers.at(-1).delay, 500, "the look due was left to come in its own time");
    ours.mozPaintedFrames += 1;
    runTimers(world);
    assert.deepEqual(paintLines(world), [], "put back without a look's time to paint");
    ours.mozPaintedFrames += 1;
    runTimers(world);
    assert.deepEqual(paintLines(world), ["their picture put back: nothing painted in 0.5 s"]);

    // Theirs gone, ours stops: looked at as shown ones.
    world.videos.splice(world.videos.indexOf(picture), 1);
    ours.mozPaintedFrames += 1;
    runTimers(world);
    runTimers(world);
    assert.deepEqual(paintLines(world).slice(1), ["our picture put back: nothing painted in 2 s"]);
});

test("turned, this end's picture is black from the turn until the other camera paints, however slow", async () => {
    const world = makeWorld(VIDEO);
    const { connection, picture: ours } = await page(world);
    Object.assign(ours, { paused: false, videoWidth: 480, videoHeight: 640, mozPaintedFrames: 7 });
    await command(world, "facing-environment");
    runTimers(world);
    ours.mozPaintedFrames += 1;
    runTimers(world);
    assert.equal(lastVideo(world).localPainted, true);
    // Theirs paints nothing while camera turns.
    theirPicture(world, connection, 3);

    world.cameraDelay = true;
    await command(world, "facing-user");
    assert.equal(lastVideo(world).localPainted, false,
        "said to show from the turn until the other camera is given");
    // Looks while camera loads; last frame held.
    for (let i = 0; i < 10; i++) {
        runTimers(world);
    }
    assert.equal(lastVideo(world).localPainted, false, "a camera slow to turn was given up on");
    assert.deepEqual(paintLines(world).filter((line) => line.startsWith("our")), [],
        "a camera on its way was put back");
    assert.ok(paintLines(world).some((line) => line.startsWith("their picture put back")),
        "their picture was not looked after while this camera turned");

    const finish = world.cameraDelay;
    world.cameraDelay = null;
    finish();
    await settleAll();
    runTimers(world);
    assert.equal(lastVideo(world).localPainted, false, "said to show before the other camera painted");
    ours.mozPaintedFrames += 1;
    runTimers(world);
    assert.equal(lastVideo(world).localPainted, true);
    assert.equal(lastVideo(world).front, true);
});

test("a picture that never shows is given up on, rather than waited for", async () => {
    const world = makeWorld(VIDEO);
    const { picture: ours } = await page(world);
    Object.assign(ours, { paused: false, videoWidth: 480, videoHeight: 640, mozPaintedFrames: 0 });
    await command(world, "shown");
    // Put back 3 times, a look apart; looked at once more.
    for (let round = 0; round < 7; round++) {
        runTimers(world);
    }
    assert.equal(paintLines(world).length, 3, String(paintLines(world)));
    assert.equal(lastVideo(world).localPainted, false);
    runTimers(world);
    assert.equal(paintLines(world).at(-1), "our picture: still not painted");
    assert.equal(lastVideo(world).localPainted, true, "a picture given up on is still waited for");
});

test("where the engine does not count what it paints, a picture with a frame shows", async () => {
    const world = makeWorld(VIDEO);
    const { picture: ours } = await page(world);
    Object.assign(ours, { paused: true, videoWidth: 480, videoHeight: 640 });
    await command(world, "shown");
    runTimers(world);
    assert.equal(lastVideo(world).localPainted, false, "a paused picture is said to show");
    Object.assign(ours, { paused: false, videoWidth: 0 });
    runTimers(world);
    assert.equal(lastVideo(world).localPainted, false, "a picture with no frame is said to show");
    ours.videoWidth = 480;
    runTimers(world);
    assert.equal(lastVideo(world).localPainted, true);
});

test("their picture given a new stream has yet to show it, and given the same one again still shows", async () => {
    const world = makeWorld(VIDEO, { mediaElement: true });
    const { connection, stream } = await page(world);
    const holder = new Element("div");
    const picture = holder.appendChild(world.newVideo());
    Object.assign(picture, { paused: false, videoWidth: 352, videoHeight: 640, mozPaintedFrames: 50 });
    world.videos.push(picture);
    const track = new Track("video", "theirs");
    const first = new Stream([track]);
    connection.fire("track", { track, streams: [first] });
    picture.srcObject = first;
    runTimers(world);
    picture.mozPaintedFrames += 1;
    runTimers(world);
    assert.equal(lastVideo(world).remotePainted, true);

    // Given again, as a put-back picture is: still showing.
    const reports = posts(world, "/video").length;
    picture.srcObject = first;
    runTimers(world);
    assert.equal(lastVideo(world).remotePainted, true, "the same stream given again is said to be black");
    assert.equal(posts(world, "/video").length, reports);

    // Our stream on picture: unrelated to theirs.
    const mine = world.newVideo();
    mine.srcObject = stream;
    runTimers(world);
    assert.equal(lastVideo(world).remotePainted, true, "our stream given made their picture black");

    // New stream: black until paints.
    picture.srcObject = new Stream([new Track("video", "theirs-again")]);
    runTimers(world);
    assert.equal(lastVideo(world).remotePainted, false, "a new stream is said to show before it painted");
    picture.mozPaintedFrames = 0;
    runTimers(world);
    picture.mozPaintedFrames += 1;
    runTimers(world);
    assert.equal(lastVideo(world).remotePainted, true, "a picture counted afresh is never said to show");
});

/* ---- microphone, shut while call's sound moves */

function audioSender(connection) {
    return connection.transceivers.find((t) => t.receiver.track.kind === "audio").sender;
}

function asks(world) {
    return world.log.filter((line) => line === 'gum:{"audio":true}').length;
}

test("shut for the sound to move, the microphone is stopped and taken off its sender, then opened in its place", async () => {
    for (const search of [VOICE, VIDEO]) {
        const world = makeWorld(search);
        const { connection, stream } = await page(world);
        const mic = stream.getAudioTracks()[0];
        const sender = audioSender(connection);
        const others = connection.getSenders().filter((one) => one !== sender);
        const carried = others.map((one) => one.track);

        await command(world, "microphone-off");
        assert.equal(mic.readyState, "ended", "the microphone was not stopped: the engine keeps it open");
        assert.equal(sender.track, null, "the sender still carries the stopped microphone");
        assert.deepEqual(others.map((one) => one.track), carried, "a sender of something else was emptied");
        assert.deepEqual(stream.getAudioTracks(), [mic],
            "the page's own switch has no microphone left to turn");
        assert.equal(asks(world), 1, "the microphone was asked for while shut");
        // Reader mutes while shut: page switch acts on track it holds.
        mic.enabled = false;

        await command(world, "microphone-on");
        const now = stream.getAudioTracks();
        assert.equal(now.length, 1, "the page's stream has more or fewer microphones than one");
        assert.notEqual(now[0], mic, "the stopped microphone was left in place");
        assert.equal(now[0].readyState, "live");
        assert.equal(now[0].enabled, false, "the new microphone is not off as the page last had it");
        assert.equal(sender.track, now[0], "the sender does not carry the new microphone");
        assert.deepEqual(others.map((one) => one.track), carried,
            "a sender of something else was given the microphone");
        assert.equal(asks(world), 2, "the microphone was not asked for again, once");
        assert.ok(world.requests.some((r) => r.url.endsWith("/log") && r.body === "microphone: open again"),
            "the microphone opening again is not in the log");
    }
});

test("a microphone of two tracks, one of them off, comes back off", async () => {
    const world = makeWorld(VOICE);
    const { stream } = await page(world);
    const extra = new Track("audio", "extra");
    extra.enabled = false;
    stream.addTrack(extra);

    await command(world, "microphone-off", "microphone-on");
    const now = stream.getAudioTracks();
    assert.equal(now.length, 1, "the stopped tracks were not both replaced by the one opened");
    assert.equal(now[0].enabled, false, "a microphone the page had off in part came back on");
});

test("the page asking while the microphone is shut waits until it opens", async () => {
    const world = makeWorld(VOICE);
    await settleAll();
    await command(world, "microphone-off");
    let given = null;
    world.window.navigator.mediaDevices.getUserMedia({ audio: true }).then((stream) => {
        given = stream;
    });
    await settleAll();
    assert.equal(given, null, "the page was given the microphone while it is shut");
    assert.equal(asks(world), 0, "the engine was asked for the microphone while it is shut");

    await command(world, "microphone-on");
    assert.ok(given, "the page's ask never went on");
    assert.equal(asks(world), 1);

    // Its mic is the one shut next time.
    await command(world, "microphone-off");
    assert.equal(given.getAudioTracks()[0].readyState, "ended",
        "a microphone asked for alone is not the one shut");
});

test("shut again while it opens, the new microphone goes too, and the next opening has it", async () => {
    const world = makeWorld(VOICE);
    const { connection, stream } = await page(world);
    const sender = audioSender(connection);

    await command(world, "microphone-off", "microphone-on", "microphone-off");
    const opened = world.log.filter((line) => /^stop:mic-/.test(line));
    assert.deepEqual(opened, ["stop:mic-1", "stop:mic-2"],
        "the microphone opened while shut again was left open");
    assert.equal(sender.track, null, "the sender carries a microphone while it is shut");
    assert.equal(stream.getAudioTracks()[0].label, "mic-1");

    await command(world, "microphone-on");
    assert.equal(sender.track.label, "mic-3", "the next opening did not put a microphone back");
    assert.deepEqual(stream.getAudioTracks().map((t) => t.label), ["mic-3"]);
});

test("a microphone that will not open again is asked for again, a second apart, a few times", async () => {
    const world = makeWorld(VOICE);
    const { connection } = await page(world);
    let failures = 2;
    world.micFails = () => failures-- > 0;

    await command(world, "microphone-off", "microphone-on");
    assert.equal(world.timers.filter((fn) => fn.delay === 1000).length, 1,
        "a microphone that would not open is not asked for again");
    runTimers(world);
    await settleAll();
    runTimers(world);
    await settleAll();
    assert.equal(audioSender(connection).track.label, "mic-2",
        "asked again, the microphone was not put back");

    world.micFails = () => true;
    let pressed = 0;
    world.buttons["Mute microphone"] = { click: () => (pressed += 1) };
    await command(world, "microphone-off", "microphone-on");
    runTimers(world);
    await settleAll();
    assert.deepEqual([lastVideo(world).microphoneFailed, pressed], [undefined, 0],
        "given up while it is still asked for");
    for (let i = 0; i < 5; i++) {
        runTimers(world);
        await settleAll();
    }
    const failed = world.requests.filter((r) => r.url.endsWith("/log")
        && r.body.startsWith("microphone: would not open again")).length;
    assert.equal(failed, 2 + 3, "a microphone that will not open is asked for more or fewer than three times");
    assert.equal(world.timers.length, 0, "it is asked for again without end");
    assert.equal(lastVideo(world).microphoneFailed, true, "nobody hears the caller, and nothing says so");
    assert.equal(pressed, 1, "the other end is told the microphone is on");
});

test("lost while the reader is muted, the microphone's switch is left alone", async () => {
    const world = makeWorld(VOICE);
    await page(world);
    let pressed = 0;
    world.buttons["Unmute microphone"] = { click: () => (pressed += 1) };
    world.micFails = () => true;
    await command(world, "microphone-off", "microphone-on");
    for (let i = 0; i < 3; i++) {
        runTimers(world);
        await settleAll();
    }
    assert.equal(lastVideo(world).microphoneFailed, true);
    assert.equal(pressed, 0, "the other end is told the microphone is on");
});

test("moved while the camera opens, the sound goes out once the call is made", async () => {
    const world = makeWorld(VIDEO);
    world.cameraDelay = () => {};
    const connection = new world.window.RTCPeerConnection({});
    const asked = world.window.navigator.mediaDevices.getUserMedia({ video: true, audio: true });
    await settleAll();
    await command(world, "microphone-off");
    world.cameraDelay();
    // Page sends what it got: microphone stopped.
    const stream = await asked;
    stream.getTracks().forEach((track) => connection.addTrack(track, stream));
    await command(world, "microphone-on");
    assert.equal(audioSender(connection).track.label, "mic-2", "nobody hears the caller");
});

test("shut while the page's ask opens it, the microphone goes at once and comes back", async () => {
    const world = makeWorld(VOICE);
    const connection = new world.window.RTCPeerConnection({});
    const asked = world.window.navigator.mediaDevices.getUserMedia({ video: true, audio: true });
    // Asked for, not here yet.
    while (asks(world) === 0) {
        await Promise.resolve();
    }
    const shut = command(world, "microphone-off");
    const stream = await asked;
    assert.equal(stream.getAudioTracks()[0].readyState, "ended", "open while the sound moves");
    await shut;
    stream.getTracks().forEach((track) => connection.addTrack(track, stream));
    await command(world, "microphone-on");
    assert.equal(audioSender(connection).track.label, "mic-2");
});

test("shut again while an opening fails, it is not tried again until opened, and then at once", async () => {
    const world = makeWorld(VOICE);
    const { connection } = await page(world);
    world.micFails = () => true;

    await command(world, "microphone-off", "microphone-on", "microphone-off");
    assert.equal(world.timers.filter((fn) => fn.delay === 1000).length, 0,
        "a microphone that failed to open while shut is tried again while shut");
    world.micFails = () => false;
    await command(world, "microphone-on");
    assert.equal(audioSender(connection).track?.label, "mic-2",
        "opened again, the microphone was not put back at once");
});

test("shut while a failed opening waits to try again, it is not tried until opened", async () => {
    const world = makeWorld(VOICE);
    const { connection } = await page(world);
    let failures = 1;
    world.micFails = () => failures-- > 0;

    await command(world, "microphone-off", "microphone-on");
    await command(world, "microphone-off");
    runTimers(world);
    await settleAll();
    assert.equal(audioSender(connection).track, null, "a microphone was opened while shut");

    await command(world, "microphone-on");
    assert.equal(audioSender(connection).track.label, "mic-2");
});

test("one silent audio context is held while the page is up, and closed when it goes", async () => {
    v8.setFlagsFromString("--expose_gc");
    const gc = vm.runInNewContext("gc");
    const world = makeWorld(VOICE);
    const loose = new WeakRef(new AudioContext());
    // WeakRef keeps its target until the turn ends.
    for (let i = 0; i < 20 && loose.deref(); i++) {
        await settle();
        gc();
    }
    assert.equal(loose.deref(), undefined, "collector ran");
    assert.equal(world.contexts.length, 1);
    const held = world.contexts[0].deref();
    assert.ok(held, "collected: engine's audio can stay on after the call (#386)");
    assert.equal(held.state, "suspended", "makes no sound, and costs nothing in the call");

    world.windowListeners.pagehide.forEach((fn) => fn({ type: "pagehide" }));
    assert.equal(held.state, "closed");
});

test("an engine with no audio context to give still gets its microphone, and the page goes quietly", async () => {
    class Refused {
        constructor() {
            throw new Error("no more contexts");
        }
    }
    for (const audioContext of [undefined, Refused]) {
        const world = makeWorld(VOICE, { audioContext });
        const stream = await world.window.navigator.mediaDevices.getUserMedia({ audio: true });
        assert.equal(stream.getAudioTracks().length, 1);
        world.windowListeners.pagehide.forEach((fn) => fn({ type: "pagehide" }));
    }
});

test("their picture, drawn by the page just after their word, is said to show once it paints", async () => {
    const world = makeWorld(VOICE);
    const { connection } = await page(world);
    const { picture, holder } = theirPicture(world, connection, 3);
    const say = (on) => connection.channels.mutedState.say(
        JSON.stringify({ audioEnabled: true, videoEnabled: on }));
    // Voice call: page keeps their box hidden.
    holder.style.display = "none";
    say(false);
    runTimers(world);
    // Their camera goes on: bridge hears it first, page shows the box after.
    say(true);
    assert.equal(lastVideo(world).remote, true);
    runTimers(world);
    runTimers(world);
    holder.style.display = "block";
    for (let i = 0; i < 50; i++) {
        picture.mozPaintedFrames += 1;
        runTimers(world);
    }
    assert.equal(lastVideo(world).remotePainted, true, "50 frames painted, still reported black");
    // Word before frames: page waits for both.
    const track = picture.srcObject.getVideoTracks()[0];
    holder.style.display = "none";
    say(false);
    track.muted = true;
    say(true);
    runTimers(world);
    track.muted = false;
    track.listeners.unmute.forEach((fn) => fn());
    holder.style.display = "block";
    for (let i = 0; i < 50; i++) {
        picture.mozPaintedFrames += 1;
        runTimers(world);
    }
    assert.equal(lastVideo(world).remotePainted, true, "frames came after the word, still reported black");
    // Off, on, box never shown: not looked for all call long.
    holder.style.display = "none";
    say(false);
    say(true);
    for (let i = 0; i < 60; i++) {
        runTimers(world);
    }
    assert.equal(world.timers.length, 0, "no box, and still looked for");
});

/* ---- weak connection */

/* What phone's engine says on a link losing `out` of ours, `got` of their sound, round trip `trip`
 * s: nothing on our sound itself (other end not Gecko), or `about` that. `old`: engine 91. */
function lossy(connection) {
    const link = { out: 0, got: 0, trip: 0.05, about: "video", made: 0, lost: 0, came: 0 };
    let at = 0;
    connection.getStats = () => {
        at += 1;
        link.made += link.got * 96000;
        link.lost += link.out * 100;
        link.came += 100 - link.out * 100;
        return Promise.resolve(new Map([
            ["v", {
                type: "remote-inbound-rtp", kind: link.about, timestamp: at,
                packetsLost: link.lost, packetsReceived: link.came, roundTripTime: link.trip
            }],
            ["i", {
                type: "inbound-rtp", kind: "audio", packetsReceived: at * 100,
                ...(link.old ? {} : { totalSamplesReceived: at * 96000, concealedSamples: link.made })
            }],
        ]));
    };
    return link;
}

/* Nothing comes through, or only their `sound`: engine keeps showing what it had. Answers how to
 * end it: `early`, reports are back before engine calls link up. */
async function outage(connection, sound) {
    const flowing = connection.getStats;
    const last = await flowing();
    connection.getStats = () => flowing().then((now) => (sound
        ? new Map([["v", last.get("v")], ["i", now.get("i")]]) : last));
    connection.iceConnectionState = "disconnected";
    return (early) => {
        connection.getStats = flowing;
        connection.iceConnectionState = early ? "disconnected" : "completed";
    };
}

/* Pass `looks` looks at lost sound. */
async function pass(world, looks) {
    for (let i = 0; i < looks; i += 1) {
        const due = world.timers.filter((timer) => timer.delay === 2000);
        const kept = world.timers.filter((timer) => timer.delay !== 2000);
        world.timers.splice(0, world.timers.length, ...kept);
        due.forEach((fn) => fn());
        await settleAll();
    }
}

/* `answered`: they called, page answers. */
async function weakCall(search, options, answered) {
    const world = makeWorld(search, options);
    const { connection, stream, pageSwitch } = await page(world);
    const link = lossy(connection);
    const THEIR_SDP = "v=0\r\na=rtpmap:111 opus/48000/2\r\na=fmtp:111 minptime=10;useinbandfec=1\r\n";
    connection.signalingState = "stable";
    if (answered) {
        await connection.setRemoteDescription({ type: "offer", sdp: THEIR_SDP });
        await connection.setLocalDescription(await connection.createAnswer());
    } else {
        await connection.setLocalDescription(await connection.createOffer());
        await connection.setRemoteDescription({ type: "answer", sdp: THEIR_SDP });
    }
    connection.said.length = 0;
    connection.iceConnectionState = "connected";
    connection.fire("iceconnectionstatechange");
    const theirs = new Element("video");
    theirs.srcObject = new Stream([new Track("audio", "their voice")]);
    theirs.volume = 1;
    world.videos.push(theirs);
    return { world, connection, stream, pageSwitch, link, theirs };
}

function scaleSent(connection) {
    return videoSender(connection).parameters.encodings[0].scaleResolutionDownBy;
}

test("on a weak connection the picture is sent smaller, then the camera is let go and they are told", async () => {
    const { world, connection, stream, pageSwitch, link } = await weakCall(VIDEO);
    await pass(world, 5);
    assert.equal(scaleSent(connection), 1);
    assert.equal(lastVideo(world).weak, undefined, "a good connection called weak");

    link.out = 0.4;
    await pass(world, 1);
    assert.equal(scaleSent(connection), 4);
    assert.equal(lastVideo(world).weak, true);
    assert.equal(lastVideo(world).local, true);
    assert.equal(lastVideo(world).paused, undefined);

    await pass(world, 5);
    assert.ok(world.log.includes("stop:camera-user"), "the camera was not let go");
    assert.equal(stream.getVideoTracks()[0].label, "blank");
    assert.equal(pageSwitch.on, false, "the other end is not told the camera is off");
    assert.equal(scaleSent(connection), 1, "the 2x2 stand-in is made smaller still");
    assert.deepEqual([lastVideo(world).local, lastVideo(world).weak, lastVideo(world).paused],
        [false, true, true]);
});

test("the stand-in for a camera switched off is not sent smaller", async () => {
    const { world, connection, link } = await weakCall(VIDEO);
    await pass(world, 1);
    link.out = 0.4;
    await pass(world, 1);
    link.out = 0;
    assert.equal(scaleSent(connection), 4);
    await command(world, "camera-off");
    assert.equal(scaleSent(connection), 1, "2x2 made smaller still");
    await command(world, "camera-on");
    assert.equal(scaleSent(connection), 4, "camera back on forgets the connection is weak");
});

test("while only the round trip stays long the camera waits, and comes back after it", async () => {
    const { world, stream, link } = await weakCall(VIDEO);
    await pass(world, 2);
    link.out = 0.4;
    await pass(world, 8);
    assert.equal(lastVideo(world).paused, true);
    link.out = 0;
    link.trip = 0.4;
    await pass(world, 20);
    assert.equal(lastVideo(world).paused, true);
    link.trip = 0.05;
    await pass(world, 11);
    assert.equal(stream.getVideoTracks()[0].label, "camera-user");
});

test("a round trip that stays long is found out with the camera open: a black picture goes out meanwhile", async () => {
    const { world, stream, link, connection } = await weakCall(VIDEO);
    await pass(world, 2);
    const camera = stream.getVideoTracks()[0];
    const sender = videoSender(connection);
    link.trip = 0.6;
    let held = 0;
    for (let i = 0; i < 8; i += 1) {
        await pass(world, 1);
        if (sender.track !== camera) {
            held += 1;
            assert.deepEqual([sender.track.label, sender.track.enabled, scaleSent(connection)], ["blank", true, 1]);
        }
        assert.equal(lastVideo(world)?.paused, undefined);
    }
    assert.ok(held > 0 && held < 4, String(held));
    assert.equal(sender.track, camera);
    assert.equal(camera.readyState, "live");
    assert.deepEqual([scaleSent(connection), lastVideo(world).weak], [1, undefined]);
    for (let i = 0; i < 12; i += 1) {
        await pass(world, 1);
        assert.deepEqual([scaleSent(connection), lastVideo(world).weak], [1, undefined]);
    }
    // Link gone and back, by a longer way: found out anew.
    const back = await outage(connection);
    await pass(world, 3);
    link.trip = 0.9;
    back();
    held = 0;
    for (let i = 0; i < 12; i += 1) {
        await pass(world, 1);
        held += sender.track === camera ? 0 : 1;
    }
    assert.ok(held > 0);
    assert.deepEqual([sender.track, scaleSent(connection), lastVideo(world).weak], [camera, 1, undefined]);
});

test("a black picture does not stay when the link goes down meanwhile and hardly a report comes after", async () => {
    const { world, stream, link, connection } = await weakCall(VIDEO);
    await pass(world, 2);
    link.trip = 0.6;
    const sender = videoSender(connection);
    for (let i = 0; i < 8 && sender.track.label !== "blank"; i += 1) {
        await pass(world, 1);
    }
    assert.equal(sender.track.label, "blank");
    for (let i = 0; i < 4; i += 1) {
        const back = await outage(connection);
        await pass(world, 4);
        back(true);
        await pass(world, 1);
    }
    assert.equal(sender.track, stream.getVideoTracks()[0]);
    assert.equal(sender.track.label, "camera-user");
});

test("a camera switched off and on while a black picture stands in goes out again", async () => {
    const { world, stream, link, connection } = await weakCall(VIDEO);
    await pass(world, 2);
    link.trip = 0.6;
    const sender = videoSender(connection);
    for (let i = 0; i < 8 && sender.track.label !== "blank"; i += 1) {
        await pass(world, 1);
    }
    await command(world, "camera-off");
    await command(world, "camera-on");
    await pass(world, 12);
    assert.equal(stream.getVideoTracks()[0].label, "camera-user");
    assert.deepEqual([sender.track.label, scaleSent(connection)], ["camera-user", 1]);
});

test("a black copy is stopped once another track took its place", async () => {
    const world = makeWorld(VOICE);
    const { connection } = await page(world);
    flowing(connection);
    const copy = videoSender(connection).track;
    await command(world, "camera-on");
    await settleAll();
    assert.equal(copy.readyState, "ended");
});

test("in a voice call over a long way the notice goes, and does not come back", async () => {
    const { world, link } = await weakCall(VOICE);
    link.trip = 0.6;
    await pass(world, 5);
    assert.equal(lastVideo(world).weak, true);
    await pass(world, 5);
    for (let i = 0; i < 20; i += 1) {
        await pass(world, 1);
        assert.equal(lastVideo(world).weak, undefined, "look " + i);
    }
});

test("a size is not judged by the report that covers the one before", async () => {
    const { world, connection, link } = await weakCall(VIDEO);
    link.out = 0.2;
    await pass(world, 3);
    assert.equal(scaleSent(connection), 2);
    await pass(world, 2);
    assert.equal(scaleSent(connection), 2);
    await pass(world, 1);
    assert.equal(scaleSent(connection), 4);
});

/* Camera paused by weak link, then link good for long enough. */
async function mend(world, link) {
    link.out = 0.4;
    await pass(world, 8);
    assert.equal(lastVideo(world).paused, true);
    link.out = 0;
    await pass(world, 12);
}

test("the camera that comes back is the one that was on, though names tell nothing", async () => {
    const { world, connection, link } = await weakCall(VIDEO);
    await command(world, "facing-environment");
    assert.equal(videoSender(connection).track.label, "camera-environment");
    await mend(world, link);
    assert.equal(videoSender(connection).track.label, "camera-environment", "their face, unasked");
    assert.equal(lastVideo(world).front, false);
    // Same by hand, and on return from background.
    await command(world, "camera-off", "camera-on");
    assert.equal(videoSender(connection).track.label, "camera-environment");
    await command(world, "hidden", "camera-off");
    await command(world, "shown", "camera-on");
    assert.equal(videoSender(connection).track.label, "camera-environment");
});

test("turned while paused, or while off, the other camera comes back", async () => {
    const { world, connection, link } = await weakCall(VIDEO);
    link.out = 0.4;
    await pass(world, 8);
    await command(world, "facing-environment");
    link.out = 0;
    await pass(world, 12);
    assert.equal(videoSender(connection).track.label, "camera-environment");
    await command(world, "camera-off", "facing-user", "camera-on");
    assert.equal(videoSender(connection).track.label, "camera-user");
});

test("a camera that will not come back by itself is not swapped for the other one", async () => {
    const { world, stream, link } = await weakCall(VIDEO, { cameras: NAMED_CAMERAS });
    link.out = 0.4;
    await pass(world, 8);
    world.cameraFails = (facing) => facing === "user";
    link.out = 0;
    await pass(world, 12);
    assert.equal(stream.getVideoTracks()[0].label, "blank");
    assert.deepEqual([lastVideo(world).failed, lastVideo(world).front], [true, true]);
    // By hand the other is fair: call then faces it.
    await command(world, "camera-on");
    assert.equal(stream.getVideoTracks()[0].label, "camera-environment");
    assert.equal(lastVideo(world).front, false);
});

test("a camera that will not open on return from background is not swapped for the other one", async () => {
    for (const cameras of [undefined, NAMED_CAMERAS]) {
        for (const paused of [false, true]) {
            const { world, stream, link } = await weakCall(VIDEO, cameras ? { cameras } : {});
            await command(world, "facing-environment");
            if (paused) {
                await mend(world, link);
            }
            assert.equal(stream.getVideoTracks()[0].label, "camera-environment");
            await command(world, "hidden", "camera-off");
            world.cameraFails = (facing) => facing === "environment";
            await command(world, "shown", "camera-on");
            assert.equal(stream.getVideoTracks()[0].label, "blank", "their face, unasked");
            assert.deepEqual([lastVideo(world).failed, lastVideo(world).front], [true, false]);
            // App then calls it off: failure is not told twice. By hand the other is fair.
            await command(world, "camera-off");
            assert.equal(lastVideo(world).failed, false);
            await command(world, "camera-on");
            assert.equal(stream.getVideoTracks()[0].label, "camera-user");
            assert.deepEqual([lastVideo(world).failed, lastVideo(world).front], [false, true]);
        }
    }
});

test("only the return itself is held to the same camera, not what the reader does after", async () => {
    const world = makeWorld(VIDEO, { cameras: NAMED_CAMERAS });
    const { stream } = await page(world);
    await command(world, "hidden", "camera-off");
    world.cameraFails = (facing) => facing === "user";
    await command(world, "shown", "camera-on");
    assert.equal(stream.getVideoTracks()[0].label, "blank");
    await command(world, "camera-on");
    assert.equal(stream.getVideoTracks()[0].label, "camera-environment");
});

test("in background a paused camera is not called good again, and does not open on return", async () => {
    const { world, stream, link } = await weakCall(VIDEO);
    link.out = 0.4;
    await pass(world, 8);
    assert.equal(lastVideo(world).paused, true);
    link.out = 0;
    await command(world, "hidden", "camera-off");
    await pass(world, 3);
    assert.equal(lastVideo(world).weak, true);
    assert.equal(world.contexts[0].deref().played.length, 1);
    await command(world, "shown", "camera-on");
    assert.equal(stream.getVideoTracks()[0].label, "blank");
    assert.equal(lastVideo(world).paused, true);
    await pass(world, 10);
    assert.equal(stream.getVideoTracks()[0].label, "camera-user");
    // Off by reader in front: a choice, not a rest.
    link.out = 0.4;
    await pass(world, 8);
    await command(world, "camera-off");
    link.out = 0;
    await pass(world, 6);
    assert.equal(lastVideo(world).weak, undefined);
});

test("a camera switched off while paused stays the reader's choice in background too", async () => {
    const { world, link } = await weakCall(VIDEO);
    link.out = 0.4;
    await pass(world, 8);
    await command(world, "camera-off", "hidden", "camera-off");
    link.out = 0;
    await pass(world, 6);
    assert.equal(lastVideo(world).weak, undefined);
});

test("the camera counts as paused till its picture is there again", async () => {
    const { world, link } = await weakCall(VIDEO);
    link.out = 0.4;
    await pass(world, 8);
    link.out = 0;
    world.cameraDelay = true;
    await pass(world, 10);
    assert.equal(world.log.filter((line) => line.startsWith("gum:") && line.includes("video")).length, 2);
    assert.equal(lastVideo(world).paused, true);
    world.cameraDelay();
    await settleAll();
    assert.deepEqual([lastVideo(world).paused, lastVideo(world).local], [undefined, true]);
});

test("a camera that will not come back is unavailable, not paused", async () => {
    const { world, link } = await weakCall(VIDEO);
    link.out = 0.4;
    await pass(world, 8);
    world.cameraFails = () => true;
    link.out = 0;
    await pass(world, 10);
    assert.deepEqual([lastVideo(world).paused, lastVideo(world).failed], [undefined, true]);
});

test("once sound is good again the camera opens by itself, small first", async () => {
    const { world, connection, pageSwitch, link } = await weakCall(VIDEO);
    link.out = 0.4;
    await pass(world, 6);
    assert.equal(lastVideo(world).paused, true);
    link.out = 0;
    await pass(world, 12);
    assert.equal(pageSwitch.on, true);
    assert.equal(videoSender(connection).track.label, "camera-user");
    assert.equal(scaleSent(connection), 4);
    assert.equal(lastVideo(world).local, true);
    assert.equal(lastVideo(world).paused, undefined);
    await pass(world, 60);
    assert.equal(scaleSent(connection), 1);
    assert.equal(lastVideo(world).weak, undefined);
});

test("a camera switched off while paused stays off, however good the connection gets", async () => {
    const { world, stream, pageSwitch, link } = await weakCall(VIDEO);
    link.out = 0.4;
    await pass(world, 6);
    await command(world, "camera-off");
    assert.equal(lastVideo(world).paused, undefined);
    link.out = 0;
    await pass(world, 60);
    assert.equal(stream.getVideoTracks()[0].label, "blank");
    assert.equal(lastVideo(world).paused, undefined);
    assert.equal(pageSwitch.on, false);
    await command(world, "camera-on");
    assert.equal(stream.getVideoTracks()[0].label, "camera-user");
    assert.equal(pageSwitch.on, true);
});

test("a camera still opening when the connection gives out is let go, not sent", async () => {
    const { world, stream, link } = await weakCall(VOICE);
    link.out = 0.4;
    world.cameraDelay = true;
    await command(world, "camera-on");
    await pass(world, 8);
    assert.equal(lastVideo(world).paused, true);
    world.cameraDelay();
    await settleAll();
    assert.equal(stream.getVideoTracks()[0].label, "blank");
    assert.ok(world.log.includes("stop:camera-user"));
});

test("a camera is let go at the small size it had: no large picture on the way out", async () => {
    const { world, connection, link } = await weakCall(VIDEO);
    const sender = videoSender(connection);
    const sent = [];
    const engine = sender.setParameters;
    sender.setParameters = (given) => {
        sent.push([sender.track.label, given.encodings[0].scaleResolutionDownBy]);
        return engine.call(sender, given);
    };
    link.out = 0.4;
    await pass(world, 8);
    assert.equal(lastVideo(world).paused, true);
    assert.deepEqual(sent.filter(([label]) => label === "camera-user").map(([, by]) => by), [4]);
});

test("while the camera is paused it is not opened, nor the page's switch asked about again and again", async () => {
    const { world, link } = await weakCall(VIDEO);
    link.out = 0.4;
    await pass(world, 8);
    const opened = () => world.log.filter((line) => line.startsWith("gum:") && line.includes("video")).length;
    const before = opened();
    await command(world, "camera-on");
    assert.equal(opened(), before);
    assert.equal(world.timers.filter((timer) => timer.delay === 250).length, 0);
});

test("a camera that fails to open when the connection has given out is paused, not unavailable", async () => {
    const { world, link } = await weakCall(VOICE);
    link.out = 0.4;
    world.cameraDelay = true;
    await command(world, "camera-on");
    await pass(world, 8);
    const fail = world.cameraDelay;
    world.cameraDelay = null;
    world.cameraFails = () => true;
    fail(new Error("Failed to allocate videosource"));
    await settleAll();
    assert.deepEqual([lastVideo(world).paused, lastVideo(world).failed], [true, false]);
});

test("the notice goes though the camera is switched off, or fails, just as it came back", async () => {
    for (const end of ["off", "fails"]) {
        const { world, link } = await weakCall(VIDEO);
        link.out = 0.4;
        await pass(world, 8);
        world.cameraFails = () => end === "fails";
        link.out = 0;
        await pass(world, 10);
        if (end === "off") {
            await command(world, "camera-off");
        }
        await pass(world, 6);
        assert.equal(lastVideo(world).weak, undefined, end);
    }
});

test("an engine that once does not answer is asked again", async () => {
    const { world, connection, link } = await weakCall(VOICE);
    const engine = connection.getStats;
    connection.getStats = () => new Promise(() => {});
    await pass(world, 3);
    connection.getStats = engine;
    link.got = 0.3;
    await pass(world, 6);
    assert.equal(lastVideo(world).weak, true);
});

test("what was lost while the connection was down does not count against it", async () => {
    for (const early of [false, true]) {
        const { world, connection, link } = await weakCall(VIDEO);
        await pass(world, 2);
        const up = await outage(connection);
        await pass(world, 5);
        up(early);
        link.out = 0.9;
        // Other route, longer.
        link.trip = 0.3;
        await pass(world, 1);
        link.out = 0;
        await pass(world, 5);
        assert.equal(scaleSent(connection), 1);
        assert.equal(lastVideo(world).weak, undefined);
    }
});

test("a queue full since the end of an outage is not taken for the route's own", async () => {
    const { world, connection, link } = await weakCall(VIDEO);
    await pass(world, 2);
    const up = await outage(connection);
    await pass(world, 5);
    up();
    link.trip = 0.4;
    await pass(world, 5);
    assert.equal(scaleSent(connection), 2);
});

test("an outage while the camera is paused does not keep it off for a route's own long trip", async () => {
    const { world, connection, stream, link } = await weakCall(VIDEO);
    await pass(world, 2);
    link.trip = 0.6;
    link.out = 0.4;
    await pass(world, 10);
    assert.equal(lastVideo(world).paused, true);
    link.out = 0;
    const up = await outage(connection);
    await pass(world, 5);
    up();
    await pass(world, 13);
    assert.equal(stream.getVideoTracks()[0].label, "camera-user");
});

test("their sound is judged without any report on ours, a link called down only if much is lost", async () => {
    for (const [state, got, said] of [
        ["connected", 0.5, true], ["connected", 0.2, true], ["disconnected", 0.5, true], ["disconnected", 0.2, undefined],
    ]) {
        const { world, connection, link } = await weakCall(VOICE);
        await outage(connection, true);
        connection.iceConnectionState = state;
        link.got = got;
        await pass(world, 6);
        assert.equal(lastVideo(world)?.weak, said);
    }
});

test("reports missing for one look only are no outage", async () => {
    const { world, connection, link } = await weakCall(VIDEO);
    await pass(world, 2);
    link.out = 0.5;
    const up = await outage(connection);
    await pass(world, 1);
    up(true);
    await pass(world, 1);
    assert.equal(scaleSent(connection), 4);
});

test("a link so bad that the engine calls it down is still judged while word comes through", async () => {
    for (const about of ["video", "audio"]) {
        const { world, connection, link } = await weakCall(VIDEO);
        link.about = about;
        await pass(world, 2);
        link.out = 0.5;
        connection.iceConnectionState = "disconnected";
        await pass(world, 5);
        assert.equal(lastVideo(world).paused, true);
        // Down for good meanwhile, then as before: nothing held against it, waited for as ever.
        const up = await outage(connection);
        await pass(world, 20);
        assert.equal(lastVideo(world).paused, true, "camera opened into nothing");
        up();
        link.out = 0;
        await pass(world, 12);
        assert.equal(lastVideo(world).paused, undefined);
    }
});

test("what an outage lost is not held against the link, when only the app knows of it", async () => {
    for (const told of [false, true]) {
        const { world, connection, link } = await weakCall(VIDEO);
        await pass(world, 5);
        const up = await outage(connection, true);
        connection.iceConnectionState = "connected";
        link.out = 0.5;
        if (told) {
            await command(world, "link-down");
        }
        await pass(world, 4);
        up();
        link.out = 0;
        if (told) {
            await command(world, "link-up");
        }
        await pass(world, 2);
        assert.equal(lastVideo(world).weak, told ? undefined : true);
    }
});

test("the warning sounds in the call's own audio, over a quieter voice, and is put to rest", async () => {
    const { world, link, theirs } = await weakCall(VOICE);
    const held = world.contexts[0].deref();
    const ours = world.videos[0];
    ours.volume = 1;
    link.got = 0.3;
    await pass(world, 6);
    assert.equal(world.contexts.length, 1, "a second audio context: a second stream to the sound server");
    assert.equal(held.played.length, 1);
    const knocks = held.played[0];
    assert.equal(knocks.to, held.destination);
    assert.equal(knocks.buffer.samples.length, knocks.buffer.length);
    assert.equal(held.state, "running");
    assert.deepEqual([theirs.volume, ours.volume], [0.3, 1]);

    const over = world.timers.find((timer) => timer.delay > 1290 && timer.delay < 1500);
    over();
    assert.equal(held.state, "suspended");
    assert.equal(theirs.volume, 1, "the other end stays quiet");

    link.got = 0;
    await pass(world, 20);
    assert.equal(held.played.length, 2);
    assert.ok(held.played[1].buffer.length < knocks.buffer.length, "the warning again, not the all-clear");
});

test("no warning sounds while the sound moves: the microphone is shut", async () => {
    const { world, link, theirs } = await weakCall(VOICE);
    await command(world, "microphone-off");
    link.got = 0.3;
    await pass(world, 6);
    assert.equal(world.contexts[0].deref().played.length, 0);
    assert.equal(theirs.volume, 1);
});

test("an audio context the engine will not start leaves the voice as loud as it was", async () => {
    const { world, link, theirs } = await weakCall(VOICE);
    world.contexts[0].deref().resume = () => new Promise(() => {});
    link.got = 0.3;
    await pass(world, 6);
    assert.equal(theirs.volume, 1);
});

test("without an audio context a weak connection is still said", async () => {
    const world = makeWorld(VOICE, { audioContext: undefined });
    const { connection } = await page(world);
    lossy(connection).got = 0.3;
    connection.iceConnectionState = "connected";
    connection.fire("iceconnectionstatechange");
    await pass(world, 6);
    assert.equal(lastVideo(world).weak, true);
    assert.deepEqual(posts(world, "/log").filter((line) => line.startsWith("weak connection:")), []);
});

test("with both ways full the camera goes off although hardly a report comes through", async () => {
    const { world, connection, link } = await weakCall(VIDEO);
    await pass(world, 2);
    await outage(connection, true);
    link.got = 0.8;
    // First look still has a report.
    await pass(world, 5);
    assert.equal(lastVideo(world).paused, true);
});

test("both ways full right after an outage, with one report only: the camera goes off too", async () => {
    const { world, connection, link } = await weakCall(VIDEO);
    await pass(world, 2);
    const back = await outage(connection);
    await pass(world, 3);
    back();
    await pass(world, 1);
    await outage(connection, true);
    connection.iceConnectionState = "connected";
    link.got = 0.8;
    await pass(world, 7);
    assert.equal(lastVideo(world).paused, true);
});

/* One look each: G all is well, g too but no report; else half is lost both ways: N nothing comes, S sound of theirs
 * only, O report only, R both. */
async function looks(world, connection, link, each) {
    const flowing = connection.getStats;
    let last = await flowing();
    for (const kind of each) {
        Object.assign(link, kind.toUpperCase() === "G" ? { got: 0, out: 0 } : { got: 0.5, out: 0.5 });
        const now = await flowing();
        last = new Map([["v", ("GRO".includes(kind) ? now : last).get("v")], ["i", ("NO".includes(kind) ? last : now).get("i")]]);
        connection.getStats = async () => last;
        await pass(world, 1);
    }
    connection.getStats = flowing;
}

test("empty looks among full ones do not add up to an outage", async () => {
    const { world, connection, link } = await weakCall(VIDEO);
    connection.iceConnectionState = "disconnected";
    // No good report yet, or one such look would do.
    await looks(world, connection, link, "NSNR");
    assert.equal(scaleSent(connection), 4, "report taken for the end of an outage");
});

test("sound is looked at till the call is over, and never after it", async () => {
    const { world, connection, link } = await weakCall(VOICE);
    link.got = 0.2;
    const up = await outage(connection);
    await pass(world, 5);
    assert.equal(lastVideo(world)?.weak, undefined, "a dropped connection is said by the call screen, not judged");
    up();
    await pass(world, 4);
    assert.equal(lastVideo(world).weak, true);
    connection.getStats = () => Promise.reject(new Error("no"));
    await pass(world, 1);
    assert.ok(posts(world, "/log").includes("weak connection: no"));
    connection.iceConnectionState = "closed";
    await pass(world, 1);
    assert.equal(world.timers.filter((timer) => timer.delay === 2000).length, 0, "looks on after the call");
});

test("in a voice call our voice goes small while the connection is weak, and full again after a clean minute", async () => {
    for (const [answered, small, full] of [
        [false, ["ours:offer", "theirs:answer 16000"], ["ours:offer", "theirs:answer"]],
        [true, ["theirs:offer 16000", "ours:answer"], ["theirs:offer", "ours:answer"]],
    ]) {
        const { world, connection, link } = await weakCall(VOICE, {}, answered);
        await pass(world, 5);
        assert.deepEqual(connection.said, [], "changed on a good connection");
        link.out = 0.4;
        await pass(world, 6);
        assert.deepEqual(connection.said, small);
        assert.equal(connection.signalingState, "stable");
        link.out = 0;
        await pass(world, 30);
        assert.deepEqual(connection.said, small, "full again too soon");
        await pass(world, 10);
        assert.deepEqual(connection.said, small.concat(full));
        // Weak again at once: small for rest of call.
        link.out = 0.4;
        await pass(world, 6);
        link.out = 0;
        await pass(world, 200);
        assert.deepEqual(connection.said, small.concat(full, small));
        assert.deepEqual(
            posts(world, "/log").filter((line) => line.startsWith("weak connection: voice")),
            ["small", "full", "small"].map((how) => "weak connection: voice " + how)
        );
    }
});

test("in a video call our voice stays full until the camera is off", async () => {
    const { world, connection, link } = await weakCall(VIDEO);
    link.out = 0.4;
    while (!lastVideo(world).paused) {
        assert.deepEqual(connection.said, [], "the voice gave way before the picture");
        await pass(world, 1);
    }
    await pass(world, 1);
    assert.deepEqual(connection.said, ["ours:offer", "theirs:answer 16000"]);
    // Camera is back: voice waits for clean minute.
    link.out = 0;
    await pass(world, 20);
    assert.equal(lastVideo(world).paused, undefined);
    assert.equal(connection.said.length, 2);
    await pass(world, 60);
    assert.deepEqual(connection.said.slice(2), ["ours:offer", "theirs:answer"]);
});

test("our voice goes small as soon as the connection drops, not while the picture is sent", async () => {
    for (const [search, times] of [[VOICE, 2], [VIDEO, 0]]) {
        const { world, connection } = await weakCall(search);
        await outage(connection);
        connection.fire("iceconnectionstatechange");
        await pass(world, 1);
        assert.equal(connection.said.length, times);
    }
});

test("our voice goes small once the app says the link is slow, not while the picture is sent", async () => {
    for (const [search, times] of [[VOICE, 2], [VIDEO, 0]]) {
        const { world, connection } = await weakCall(search);
        await pass(world, 2);
        assert.equal(connection.said.length, 0);
        await command(world, "link-slow");
        await pass(world, 1);
        assert.equal(connection.said.length, times);
        await command(world, "link-well");
        await pass(world, 35);
        assert.equal(connection.said.length, 2 * times);
    }
});

test("a dead connection is not called up for our voice having gone small", async () => {
    // Just begun, or under way: then a last report from before the drop is still to be read.
    for (const [answered, looks] of [[false, 0], [false, 5], [true, 0], [true, 5]]) {
        const { world, connection } = await weakCall(VOICE, {}, answered);
        await pass(world, looks);
        const states = () => posts(world, "/state").join();
        const before = states();
        const end = await outage(connection);
        connection.fire("iceconnectionstatechange");
        await pass(world, 10);
        assert.equal(connection.said.length, 2);
        assert.equal(connection.iceConnectionState, "connected");
        assert.equal(states(), before + ",disconnected");
        end();
        await pass(world, 1);
        assert.equal(states(), before + ",disconnected,connected");
        // What outage lost is not held against link: full again after a clean minute.
        await pass(world, 32);
        assert.equal(connection.said.length, 4);
        assert.equal(states(), before + ",disconnected,connected");
        // Once more, now from full again.
        await pass(world, 5);
        await outage(connection);
        connection.fire("iceconnectionstatechange");
        await pass(world, 10);
        assert.equal(connection.said.length, 6);
        assert.equal(states(), before + ",disconnected,connected,disconnected");
        connection.iceConnectionState = "failed";
        connection.fire("iceconnectionstatechange");
        assert.equal(states(), before + ",disconnected,connected,disconnected,failed");
    }
});

test("the app is told that sound is back, and gone again, where the engine never says so", async () => {
    for (const search of [VOICE, VIDEO]) {
        for (const state of ["checking", "disconnected"]) {
            const { world, connection } = await weakCall(search);
            await pass(world, 5);
            const before = posts(world, "/state").length;
            const told = () => posts(world, "/state").slice(before)
                .filter((one) => one !== "checking").join();
            const drop = async () => {
                const end = await outage(connection);
                return () => {
                    end();
                    connection.iceConnectionState = state;
                };
            };
            let end = await drop();
            connection.fire("iceconnectionstatechange");
            await pass(world, 5);
            assert.equal(told(), "disconnected");
            end();
            connection.fire("iceconnectionstatechange");
            await pass(world, 2);
            assert.match(told(), /^disconnected,(disconnected,)?connected$/, state);
            await pass(world, 40);
            assert.match(told(), /,connected$/, state);
            // Good link, whatever engine calls it: our voice is full again.
            assert.equal(connection.said.length, search === VOICE ? 4 : 0, state);

            const here = told();
            end = await drop();
            connection.iceConnectionState = state;
            // First look still finds news from before.
            await pass(world, 4);
            end();
            await pass(world, 2);
            assert.equal(told(), here, "a few reports lost are no outage");
            end = await drop();
            connection.iceConnectionState = state;
            await pass(world, 5);
            assert.equal(told(), here + ",disconnected");
            await pass(world, 10);
            assert.equal(told(), here + ",disconnected", "said once");
            end();
            await pass(world, 2);
            assert.equal(told(), here + ",disconnected,connected");
        }
    }
});

/* What the app was told since the call began, without what it ignores. */
function toldStates(world) {
    return posts(world, "/state").filter((one) => one !== "checking").slice(1).join();
}

function engineSays(connection, state) {
    connection.iceConnectionState = state;
    connection.fire("iceconnectionstatechange");
}

test("a report from before the link went down calls nothing up, after an earlier drop neither", async () => {
    for (const [looks, between] of [[0, 0], [1, 0], [1, 3]]) {
        const { world, connection } = await weakCall(VIDEO);
        await pass(world, 5);
        engineSays(connection, "disconnected");
        await pass(world, looks);
        engineSays(connection, "connected");
        await pass(world, between);
        await outage(connection);
        engineSays(connection, "disconnected");
        await pass(world, 9);
        assert.equal(toldStates(world), "disconnected,connected,disconnected");
    }
});

test("their sound tells where no report ever comes", async () => {
    for (const old of [false, true]) {
        const { world, connection, link } = await weakCall(VOICE);
        Object.assign(link, { about: "nothing", old });
        await pass(world, 3);
        engineSays(connection, "checking");
        await pass(world, 20);
        assert.equal(toldStates(world), "");
        const end = await outage(connection);
        engineSays(connection, "disconnected");
        await pass(world, 9);
        assert.equal(toldStates(world), "disconnected");
        end();
        connection.iceConnectionState = "checking";
        await pass(world, 3);
        assert.equal(toldStates(world), "disconnected,connected");
    }
});

test("while their sound comes, reports are waited for longer", async () => {
    for (const old of [false, true]) {
        const { world, connection, link } = await weakCall(VIDEO);
        link.old = old;
        await pass(world, 5);
        await outage(connection, true);
        engineSays(connection, "checking");
        // First look still finds news from before.
        await pass(world, 8);
        assert.equal(toldStates(world), "");
        await pass(world, 1);
        assert.equal(toldStates(world), "disconnected");
    }
});

test("sound back a look before the first report: the outage's loss shrinks nothing", async () => {
    const { world, connection, link } = await weakCall(VIDEO);
    await pass(world, 5);
    connection.iceConnectionState = "disconnected";
    await looks(world, connection, link, "GNNNSR");
    link.got = 0;
    link.out = 0;
    await pass(world, 3);
    assert.deepEqual([scaleSent(connection), lastVideo(world)?.weak], [1, undefined]);
});

test("a gap too short for the engine to notice shrinks nothing, but only after a good report", async () => {
    for (const [each, scale] of [["GNNSR", 1], ["GNSR", 1], ["GNR", 1], ["GNRNR", 4], ["GNRGGNR", 1], ["GNNRNNRNNR", 4]]) {
        const { world, connection, link } = await weakCall(VIDEO);
        await pass(world, 5);
        await looks(world, connection, link, each);
        link.got = 0;
        link.out = 0;
        await pass(world, 3);
        assert.equal(scaleSent(connection), scale, each);
    }
});

test("an outage called so by the engine is over with the first report, whatever came before", async () => {
    for (const each of ["NNR", "NNNR"]) {
        const { world, connection, link } = await weakCall(VIDEO);
        connection.iceConnectionState = "disconnected";
        await looks(world, connection, link, each);
        assert.equal(scaleSent(connection), 1, each);
    }
});

test("an outage is over with the first report, also if the engine calls the link up before it", async () => {
    const { world, connection, link } = await weakCall(VIDEO);
    await pass(world, 2);
    await looks(world, connection, link, "GNR");
    connection.iceConnectionState = "disconnected";
    await looks(world, connection, link, "NNN");
    connection.iceConnectionState = "connected";
    await looks(world, connection, link, "R");
    assert.equal(scaleSent(connection), 1);
    // Forgiven once: that it was down says nothing of later reports.
    await looks(world, connection, link, "RNNR");
    assert.equal(scaleSent(connection), 4);
});

test("an empty look after a bad report is no gap: the camera goes as fast as without", async () => {
    for (const about of ["video", "audio"]) {
        const { world, connection, link } = await weakCall(VIDEO);
        link.about = about;
        await pass(world, 2);
        await looks(world, connection, link, "GGRNRR");
        assert.equal(lastVideo(world).paused, true, about);
    }
});

test("camera that went before a hole is back soon after it, smallest first", async () => {
    // Not back: too short, nothing in a row, much lost still, or lost again.
    for (const [hole, back] of [["NNNNGGG", true], ["NNNNGgG", true], ["NNNGGGG", false], ["NNGNNGGG", false],
        ["NNNNGSGG", false], ["NNNNGGGRRR", false]]) {
        const { world, connection, link } = await weakCall(VIDEO);
        await pass(world, 2);
        await looks(world, connection, link, "GRRRRR");
        assert.equal(lastVideo(world).paused, true, "camera is not off");
        connection.iceConnectionState = "disconnected";
        await looks(world, connection, link, hole);
        assert.deepEqual([Boolean(lastVideo(world).paused), scaleSent(connection)], back ? [false, 4] : [true, 1], hole);
    }
});

test("a report missing while their sound comes is no gap, link or not", async () => {
    for (const each of ["GSR", "GgR", "GNGGGgR"]) {
        const { world, connection, link } = await weakCall(VIDEO);
        await pass(world, 2);
        connection.iceConnectionState = "checking";
        await looks(world, connection, link, each);
        assert.equal(scaleSent(connection), 4, each);
    }
});

test("much of their sound lost after an outage, and no report: the camera goes", async () => {
    const { world, connection, link } = await weakCall(VIDEO);
    await pass(world, 2);
    connection.iceConnectionState = "disconnected";
    await looks(world, connection, link, "GNNSSSSSSS");
    assert.equal(lastVideo(world).paused, true);
});

test("their sound gone for good after a gap is no gap for ever", async () => {
    const { world, connection, link } = await weakCall(VIDEO);
    await pass(world, 5);
    await looks(world, connection, link, "GNNONNONNO");
    assert.equal(scaleSent(connection), 4);
});

test("where their sound never came, its absence is no gap", async () => {
    const { world, connection, link } = await weakCall(VIDEO);
    const flowing = connection.getStats;
    connection.getStats = async () => new Map([["v", (await flowing()).get("v")]]);
    await pass(world, 2);
    const last = await connection.getStats();
    const reporting = connection.getStats;
    connection.getStats = async () => last;
    await pass(world, 3);
    connection.getStats = reporting;
    link.out = 0.5;
    await pass(world, 1);
    assert.equal(scaleSent(connection), 4);
});

test("with Piirit at the other end the smallest picture goes out before none", async () => {
    for (const [origin, scale] of [["o=mozilla...THIS_IS_SDPARTA-99.0 1 0 IN IP4 0.0.0.0", 4], ["o=- 1 2 IN IP4 127.0.0.1\r\ns=not mozilla", 1]]) {
        const { world, connection, link } = await weakCall(VIDEO);
        connection.remoteDescription = { sdp: `v=0\r\n${origin}\r\ns=-\r\n` };
        await looks(world, connection, link, "SSSSS");
        assert.deepEqual([scaleSent(connection), lastVideo(world)?.paused], [scale, scale === 1 ? true : undefined]);
    }
});

test("one look without their sound among many with it does not make the link gone", async () => {
    const { world, connection, link } = await weakCall(VIDEO);
    await pass(world, 5);
    engineSays(connection, "checking");
    await looks(world, connection, link, "GSSSSSNS");
    assert.equal(toldStates(world), "");
});

test("looks in vain are counted anew once the engine has its link back", async () => {
    const { world, connection } = await weakCall(VIDEO);
    await pass(world, 5);
    await outage(connection);
    engineSays(connection, "checking");
    await pass(world, 4);
    engineSays(connection, "connected");
    await pass(world, 1);
    engineSays(connection, "checking");
    await pass(world, 3);
    assert.equal(toldStates(world), "connected");

    // Back while statistics are on their way.
    const last = await connection.getStats();
    let late;
    connection.getStats = () => new Promise((resolve) => {
        late = resolve;
    });
    await pass(world, 1);
    engineSays(connection, "connected");
    late(last);
    await settleAll();
    assert.equal(toldStates(world), "connected,connected");
});

test("an engine that is right about the link is believed at once", async () => {
    const { world, connection } = await weakCall(VIDEO);
    const before = posts(world, "/state").length;
    const fire = (state) => {
        connection.iceConnectionState = state;
        connection.fire("iceconnectionstatechange");
    };
    await pass(world, 5);
    fire("disconnected");
    fire("connected");
    await pass(world, 3);
    assert.deepEqual(posts(world, "/state").slice(before), ["disconnected", "connected"]);

    // Looks for a route while sound flows: no outage.
    const voice = await weakCall(VOICE);
    await pass(voice.world, 5);
    voice.connection.iceConnectionState = "checking";
    voice.connection.fire("iceconnectionstatechange");
    await pass(voice.world, 3);
    assert.deepEqual(voice.connection.said, []);
});

test("once our voice has changed without the engine's blessing, reports tell, then the engine again", async () => {
    for (const dies of [true, false]) {
        const { world, connection, link } = await weakCall(VOICE);
        const engine = (state) => {
            connection.iceConnectionState = state;
            connection.fire("iceconnectionstatechange");
        };
        await pass(world, 5);
        engine("disconnected");
        await pass(world, 40);
        assert.equal(posts(world, "/state").pop(), "connected");
        connection.iceConnectionState = "disconnected";
        connection.said.length = 0;
        link.out = 0.4;
        const flowing = connection.getStats;
        let last;
        connection.getStats = async () => {
            last = await flowing();
            return last;
        };
        for (let at = 0; at < 9 && connection.said.length < 2; at += 1) {
            await pass(world, 1);
        }
        assert.equal(connection.iceConnectionState, "connected");
        if (dies) {
            connection.getStats = () => Promise.resolve(last);
            await pass(world, 6);
            assert.equal(posts(world, "/state").pop(), "disconnected");
        } else {
            await pass(world, 3);
            engine("disconnected");
            engine("connected");
            assert.equal(posts(world, "/state").pop(), "connected");
        }
    }
});

test("a dead connection is not called up by a last report read late", async () => {
    // First look at statistics after the drop fails, never ends, or one from before it ends last.
    const missed = [() => Promise.reject(new Error("no")), () => new Promise(() => {})];
    for (const answered of [false, true]) {
        for (const miss of missed) {
            const { world, connection } = await weakCall(VOICE, {}, answered);
            await pass(world, 5);
            await outage(connection);
            connection.fire("iceconnectionstatechange");
            const dead = connection.getStats;
            connection.getStats = miss;
            await pass(world, 1);
            connection.getStats = dead;
            await pass(world, 9);
            assert.equal(posts(world, "/state").pop(), "disconnected");
        }
    }
    const { world, connection } = await weakCall(VOICE);
    await pass(world, 5);
    const old = await connection.getStats();
    let late;
    connection.getStats = () => new Promise((resolve) => {
        late = resolve;
    });
    await pass(world, 1);
    await outage(Object.assign(connection, { getStats: () => Promise.resolve(old) }));
    const last = new Map([["v", Object.assign({}, old.get("v"), { packetsReceived: 1e6 })]]);
    connection.getStats = () => Promise.resolve(last);
    connection.fire("iceconnectionstatechange");
    const speak = connection.createOffer;
    connection.createOffer = () => {
        late(old);
        return speak.call(connection);
    };
    await pass(world, 9);
    assert.equal(posts(world, "/state").pop(), "disconnected");
});

test("a dead connection that fails after our voice went small says so", async () => {
    const { world, connection } = await weakCall(VOICE);
    await outage(connection);
    await pass(world, 3);
    connection.iceConnectionState = "failed";
    connection.fire("iceconnectionstatechange");
    assert.equal(posts(world, "/state").pop(), "failed");
});

test("the page hears from the engine as if we were not there", async () => {
    const { connection } = await weakCall(VOICE);
    assert.equal(await connection.setRemoteDescription({ type: "offer", sdp: "v=0\r\n" }), "engine's own");
    await assert.rejects(connection.setRemoteDescription({ type: "offer", sdp: "v=0\r\n" }), /InvalidState|have-remote/);
});

test("our voice is left alone while the page negotiates, and before they have answered", async () => {
    const { world, connection, link } = await weakCall(VOICE);
    link.out = 0.4;
    connection.signalingState = "have-local-offer";
    await pass(world, 6);
    assert.deepEqual(connection.said, []);
    connection.signalingState = "stable";
    await pass(world, 1);
    assert.equal(connection.said.length, 2);

    const early = makeWorld(VOICE);
    const unanswered = (await page(early)).connection;
    lossy(unanswered).out = 0.4;
    unanswered.signalingState = "stable";
    unanswered.iceConnectionState = "connected";
    unanswered.fire("iceconnectionstatechange");
    await pass(early, 6);
    assert.deepEqual(unanswered.said, []);
});

test("an engine that will not make our voice small is put back as it was, and not asked again", async () => {
    for (const [answered, refuses, said] of [
        [false, "theirs:answer", ["ours:offer", "theirs:answer 16000", "ours:rollback"]],
        [false, "ours:offer", ["ours:offer"]],
        [true, "ours:answer", ["theirs:offer 16000", "ours:answer", "theirs:rollback"]],
        [true, "theirs:offer", ["theirs:offer 16000"]],
    ]) {
        const { world, connection, link } = await weakCall(VOICE, {}, answered);
        world.refuses = refuses;
        link.out = 0.4;
        await pass(world, 6);
        assert.deepEqual(connection.said, said);
        assert.equal(connection.signalingState, "stable");
        world.refuses = null;
        await pass(world, 20);
        assert.deepEqual(connection.said, said, "asked again");
        assert.ok(posts(world, "/log").includes("weak connection: voice stays: OperationError: no"));
    }
});

test("our voice is not changed twice at once", async () => {
    const { world, connection, link } = await weakCall(VOICE);
    let answer;
    connection.createOffer = () => new Promise((resolve) => {
        assert.equal(answer, undefined, "asked again while the first is on its way");
        answer = resolve;
    });
    link.out = 0.4;
    await pass(world, 10);
    answer({ type: "offer", sdp: "v=0\r\n" });
    await settleAll();
    assert.deepEqual(connection.said, ["ours:offer", "theirs:answer 16000"]);
});

/*
 * Weak connection (`call_weak.js`): what lost sound does to picture's size, to reader's notice
 * and to warning sounds. No page, no engine: looks in, decisions out. How phone's engine reports
 * lost sound is a phone question.
 */
"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const FILE = path.join(__dirname, "..", "..", "rust", "piirit-shim", "src", "call_weak.js");
const context = vm.createContext({});
vm.runInContext(fs.readFileSync(FILE, "utf8"), context, { filename: FILE });
const weak = context.piiritWeak;

const FULL = 0;
const HALF = 1;
const QUARTER = 2;
const SECOND = 1000 / weak.LOOK;

/*
 * A call of `looks` looks over a link: `link(look, level)` says what is lost, a new report each
 * look. Answers changes as
 * [look, what]: level numbers, "weak"/"fine" for notice, "knock"/"chime" for sounds.
 */
function call(looks, link) {
    const judge = weak.judge();
    const changes = [];
    let level = 0;
    let told = false;
    for (let look = 0; look < looks; look += 1) {
        const seen = Object.assign({ out: 0, unseen: null, got: 0, picture: true }, link(look, level));
        const now = judge(seen);
        if (now.level !== level) {
            level = now.level;
            changes.push([look, level]);
        }
        if (now.weak !== told) {
            told = now.weak;
            changes.push([look, told ? "weak" : "fine"]);
        }
        if (now.sound) {
            changes.push([look, now.sound === "weak" ? "knock" : "chime"]);
        }
    }
    return changes;
}

function only(changes, kinds) {
    return changes.filter(([, what]) => kinds.includes(what)).map(([, what]) => what);
}

function lookOf(changes, what) {
    const found = changes.find(([, one]) => one === what);
    return found ? found[0] : -1;
}

test("a good connection changes nothing, nor does loss sound survives", () => {
    assert.deepEqual(call(600, () => ({ out: 0, got: 0 })), []);
    assert.deepEqual(call(600, (look) => ({ out: 0.05, got: look % 2 ? 0.05 : 0 })), []);
    assert.deepEqual(call(600, () => ({ out: null, got: null })), []);
});

test("sound lost to them shrinks the picture one size, or straight to a quarter when much is lost", () => {
    assert.deepEqual(call(9, (_, level) => ({ out: level < HALF ? 0.12 : 0 })).slice(0, 2),
        [[1, HALF], [1, "weak"]]);
    assert.deepEqual(call(9, (_, level) => ({ out: level < QUARTER ? 0.4 : 0 })).slice(0, 2),
        [[0, QUARTER], [0, "weak"]]);
});

test("one bad report is chance: it neither shrinks nor stops the picture", () => {
    assert.deepEqual(call(300, (look) => ({ out: look % 3 ? 0 : 0.2 })), []);
    // Small picture, few packets: even a heavy one alone does not end it.
    const changes = call(60, (look, level) => ({ out: look === 0 || (level === QUARTER && look % 3 === 0) ? 0.4 : 0 }));
    assert.equal(lookOf(changes, weak.OFF), -1);
});

test("each size gets its own bad reports before the next is tried, and last the picture goes", () => {
    const sizes = call(20, () => ({ out: 0.12 })).filter(([, what]) => typeof what === "number");
    assert.deepEqual(sizes, [[1, HALF], [3, QUARTER], [5, weak.OFF]]);
});

test("only the picture going is worth a warning sound; it shrinking is said in words", () => {
    const shrunk = call(60, (_, level) => ({ out: level < QUARTER ? 0.4 : 0 }));
    assert.deepEqual(only(shrunk, ["knock", "chime"]), []);
    assert.deepEqual(only(shrunk, ["weak", "fine"]), ["weak", "fine"]);

    const gone = call(20, () => ({ out: 0.4 }));
    assert.equal(lookOf(gone, "knock"), lookOf(gone, weak.OFF));
    assert.deepEqual(only(gone, ["knock"]), ["knock"], "warned more than once");
});

test("while the picture is gone the notice stays, though the sound is good", () => {
    const changes = call(12, (_, level) => ({ out: level < weak.OFF ? 0.4 : 0 }));
    assert.ok(lookOf(changes, weak.OFF) > 0);
    assert.equal(lookOf(changes, "fine"), -1);
});

test("the picture comes back a size at a time, and that is told and heard once it holds", () => {
    const changes = call(120, (look, level) => ({ out: look < 6 && level < weak.OFF ? 0.4 : 0 }));
    const levels = changes.filter(([, what]) => typeof what === "number").map(([, what]) => what);
    assert.deepEqual(levels, [QUARTER, weak.OFF, QUARTER, HALF, FULL]);
    assert.ok(lookOf(changes, "fine") > lookOf(changes, weak.OFF));
    assert.equal(lookOf(changes, "chime"), lookOf(changes, "fine"));
    assert.deepEqual(only(changes, ["chime"]), ["chime"]);
});

test("a larger picture that harms the sound goes at once, unsaid, and is tried ever later", () => {
    const changes = call(600, (_, level) => ({ out: level < QUARTER ? 0.4 : 0 }));
    const tries = changes.filter(([, what]) => what === HALF).map(([look]) => look);
    assert.ok(tries.length >= 4, String(tries));
    for (const at of tries) {
        assert.deepEqual(changes.find(([look]) => look > at), [at + 1, QUARTER]);
    }
    const waits = tries.slice(1).map((at, i) => at - tries[i]);
    for (let i = 1; i < waits.length; i += 1) {
        assert.ok(waits[i] >= waits[i - 1]);
    }
    assert.ok(waits[1] > waits[0], "tried again just as soon");
    assert.ok(Math.max(...waits) <= 190 * SECOND, "a mended link is found out too late");
    assert.ok(Math.max(...waits) >= 150 * SECOND, "the camera flashes on for them too often");
    assert.deepEqual(only(changes, ["weak", "fine"]), ["weak", "fine"], "the notice flickers");
});

test("once a size has held, the next trouble starts with short waits again", () => {
    // Half fails twice, then link is good, then as before.
    const first = (changes, from) => changes.find(([look, what]) => look > from && what === HALF)[0] - from;
    const changes = call(400, (look, level) => ({
        out: (look < 40 || look >= 300) && level < QUARTER ? 0.4 : 0
    }));
    const again = changes.find(([look, what]) => look >= 300 && what === QUARTER)[0];
    assert.equal(first(changes, again), first(changes, 0), JSON.stringify(changes));
});

test("trouble long after a larger picture came back is not blamed on it", () => {
    // Quarter at once, half back, then trouble: soon after, or a good while after.
    const wait = (later) => {
        let back = -1;
        const changes = call(120, (look, level) => {
            if (back < 0 && look > 0 && level === HALF) {
                back = look;
            }
            // Never clean for long enough to go on to full size.
            const held = back > 0 && look > back && (look - back) % 5 === 0;
            const bad = look === 0 || (back > 0 && look >= back + later && level === HALF);
            return { out: bad ? 0.4 : held && level === HALF ? 0.1 : 0 };
        });
        const down = changes.filter(([, what]) => what === QUARTER)[1][0];
        return changes.find(([look, what]) => look > down && what === HALF)[0] - down;
    };
    assert.ok(wait(3) > wait(14), "harm within the trial, and after it, are waited out alike");
});

test("sound reported every third look is enough to warn, in a voice call and under a clean picture", () => {
    for (const picture of [false, true]) {
        const changes = call(40, (look) => ({
            out: look % 3 ? null : 0.2, unseen: picture ? 0.02 : null, picture
        }));
        assert.ok(lookOf(changes, "weak") >= 3, "one bad report is no weak connection");
        assert.ok(lookOf(changes, "weak") <= 6, JSON.stringify(changes));
        assert.equal(lookOf(changes, HALF) > 0, picture);
        assert.equal(lookOf(changes, "fine"), -1);
    }
});

test("lost picture stands for lost sound, but takes more, as its reports cover little", () => {
    assert.deepEqual(call(300, () => ({ out: null, unseen: 0.1 })), []);
    assert.deepEqual(call(9, (_, level) => ({ out: null, unseen: level < HALF ? 0.16 : 0 })).slice(0, 2),
        [[1, HALF], [1, "weak"]]);
    assert.equal(lookOf(call(9, () => ({ out: null, unseen: 0.4 })), QUARTER), 0);
});

test("a picture still losing now and then is not made larger", () => {
    const link = (every) => (look) => ({ out: look === 0 ? 0.4 : 0, unseen: look % every ? 0 : 0.16 });
    assert.equal(lookOf(call(100, link(5)), HALF), -1);
    assert.ok(lookOf(call(100, link(40)), HALF) > 0);
});

test("good again needs no report on our sound, which may be long in coming", () => {
    const changes = call(12, (look) => ({ out: null, got: look < 4 ? 0.5 : 0, picture: false }));
    assert.deepEqual(only(changes, ["fine", "chime"]), ["fine", "chime"]);
});

test("light loss that sound survives leaves the camera on, though small pictures are reported on in few packets", () => {
    // Packets a report covers, by size; sound's every third look. Seeded: same draw each run.
    const packets = [70, 35, 24, 0];
    let seed = 7;
    const chance = () => {
        seed = (seed * 48271) % 2147483647;
        return seed / 2147483647;
    };
    const lost = (count) => {
        let gone = 0;
        for (let i = 0; i < count; i += 1) {
            gone += chance() < 0.05 ? 1 : 0;
        }
        return gone / count;
    };
    const changes = call(20 * 60 * SECOND * 5, (look, level) => ({
        out: look % 3 ? null : lost(300), unseen: packets[level] ? lost(packets[level]) : null
    }));
    assert.deepEqual(only(changes, [weak.OFF, "knock"]), []);
});

test("a camera off soon after it came back does not leave the notice standing", () => {
    for (const resting of [false, true]) {
        const judge = weak.judge();
        let now = { level: 0 };
        const see = (out, picture) => {
            now = judge({ out, unseen: null, got: 0, picture, resting: resting && !picture });
        };
        for (let look = 0; look < 10 && now.level < weak.OFF; look += 1) {
            see(0.4, true);
        }
        for (let look = 0; look < 20 && now.level === weak.OFF; look += 1) {
            see(0, true);
        }
        assert.equal(now.level, QUARTER);
        see(0, true);
        const sounds = [];
        for (let look = 0; look < 6; look += 1) {
            see(0, false);
            sounds.push(now.sound);
        }
        assert.equal(now.weak, false);
        assert.deepEqual(sounds.filter(Boolean), ["good"]);
    }
});

test("nothing coming from them is neither good nor bad news", () => {
    // Bad, then silence: no "good again" into it.
    const silent = call(40, (look) => (look < 5 ? { out: null, got: 0.5 } : { out: null, got: null }));
    assert.equal(lookOf(silent, "fine"), -1);
    // Breaking up between outages.
    const broken = call(20, (look) => ({ out: null, got: look % 2 ? null : 0.6, picture: false }));
    assert.deepEqual(only(broken, ["weak", "knock", "fine"]), ["weak", "knock"]);
    // Camera waits for word from them, not for time.
    const deaf = call(80, (look) => (look < 6 ? { out: 0.4 } : { out: look === 6 ? 0 : null, got: null }));
    assert.ok(lookOf(deaf, weak.OFF) > 0);
    assert.equal(deaf.filter(([look, what]) => look > 6 && typeof what === "number").length, 0);
});

test("in a voice call, and for their sound, the warning comes once it lasts", () => {
    for (const link of [{ out: 0.3, picture: false }, { got: 0.3 }]) {
        const changes = call(40, (look) => (look >= 5 && look < 20 ? link : { picture: link.picture !== false }));
        assert.deepEqual(changes.map(([, what]) => what), ["weak", "knock", "fine", "chime"]);
        assert.ok(changes[0][0] > 5, "one bad look is no weak connection");
        assert.ok(changes[1][0] <= 7);
        assert.ok(changes[2][0] > 21, "good again after a single good look");
    }
    assert.deepEqual(call(40, (look) => ({ got: look === 5 ? 0.9 : 0 })), []);
    // Four seconds of theirs: told, not knocked about.
    assert.deepEqual(only(call(40, (look) => ({ got: look === 5 || look === 6 ? 0.9 : 0 })),
        ["weak", "knock", "chime"]), ["weak"]);
});

test("their lost sound leaves this end's picture alone", () => {
    const changes = call(60, () => ({ got: 0.5 }));
    assert.deepEqual(changes.filter(([, what]) => typeof what === "number"), []);
});

test("their lost sound does not keep this end's picture from coming back", () => {
    const changes = call(120, (look, level) => ({ out: look < 6 && level < weak.OFF ? 0.4 : 0, got: 0.5 }));
    assert.equal(changes.filter(([, what]) => typeof what === "number").pop()[1], FULL);
    assert.equal(lookOf(changes, "fine"), -1);
});

test("good again is not said while the picture that came back is on trial", () => {
    // Harm shows late in trial.
    let since = 0;
    let before = 0;
    const changes = call(60, (look, level) => {
        since = level === before ? since + 1 : 0;
        before = level;
        return { out: level === weak.OFF || (level === QUARTER && look > 10 && since < 6) ? 0 : 0.4 };
    });
    assert.ok(lookOf(changes, weak.OFF) > 0);
    assert.deepEqual(only(changes, ["fine", "chime"]), []);
});

test("a link that keeps failing is not knocked about more than every half minute", () => {
    const knocks = call(400, (look) => ({ got: look % 12 < 4 ? 0.5 : 0 }))
        .filter(([, what]) => what === "knock").map(([look]) => look);
    assert.ok(knocks.length > 3);
    for (let i = 1; i < knocks.length; i += 1) {
        assert.ok(knocks[i] - knocks[i - 1] >= 30 * SECOND, String(knocks));
    }
});

test("no size is judged before a report on it", () => {
    const changes = call(200, (look) => ({ out: look < 1 ? 0.4 : null }));
    assert.deepEqual(changes.filter(([, what]) => typeof what === "number"), [[0, QUARTER]]);
});

/* Judge whose picture is gone. */
function pausedJudge() {
    const judge = weak.judge();
    for (let look = 0; look < 10; look += 1) {
        judge({ out: 0.4, unseen: null, got: 0, picture: true });
    }
    return judge;
}

test("a camera switched off while paused starts small when it is on again, and that size is judged", () => {
    const judge = pausedJudge();
    const clean = { out: 0, unseen: null, got: 0 };
    for (let look = 0; look < 30; look += 1) {
        assert.equal(judge({ ...clean, picture: false }).level, QUARTER);
    }
    for (let look = 0; look < 9; look += 1) {
        assert.equal(judge({ ...clean, picture: true }).level, QUARTER, "larger before this size is known to hold");
    }
    assert.equal(judge({ ...clean, picture: true }).level, QUARTER);
    assert.equal(judge({ ...clean, picture: true }).level, HALF);
});

test("in background a paused camera stays paused, and nothing is called good", () => {
    const judge = pausedJudge();
    const clean = { out: 0, unseen: null, got: 0 };
    for (let look = 0; look < 30; look += 1) {
        assert.deepEqual({ ...judge({ ...clean, picture: false, resting: true }) },
            { level: weak.OFF, weak: true, sound: "" });
    }
    assert.equal(judge({ ...clean, picture: true }).level, QUARTER, "link held all along: no need to wait");
});

/* ---- statistics */

function report(kind, fractionLost, timestamp) {
    return { type: "remote-inbound-rtp", kind, fractionLost, timestamp };
}

function theirs(packets, all, made, silent) {
    return {
        type: "inbound-rtp", kind: "audio", packetsReceived: packets, totalSamplesReceived: all,
        concealedSamples: made, silentConcealedSamples: silent
    };
}

function read(reader, ...stats) {
    return { ...reader.read(stats, true) };
}

test("each report of theirs on our sound and picture is told once", () => {
    const reader = weak.reader();
    assert.deepEqual(read(reader), { out: null, unseen: null, got: null });
    const first = [report("audio", 0.02, 1), report("video", 0.4, 1)];
    assert.deepEqual(read(reader, ...first), { out: 0.02, unseen: 0.4, got: null });
    // Engine keeps showing old reports.
    assert.deepEqual(read(reader, ...first), { out: null, unseen: null, got: null });
    assert.deepEqual(read(reader, report("audio", 0.3, 2), first[1]), { out: 0.3, unseen: null, got: null });
});

test("reports on the stand-in for the camera say nothing", () => {
    const reader = weak.reader();
    assert.deepEqual({ ...reader.read([report("audio", 0, 1), report("video", 1, 1)], false) },
        { out: 0, unseen: null, got: null });
});

test("the report after a change of size covers the size before too, and is passed over", () => {
    const reader = weak.reader();
    const old = report("audio", 0.5, 1);
    assert.equal(read(reader, old).out, 0.5);
    reader.forget();
    assert.equal(read(reader, old).out, null);
    assert.deepEqual(read(reader, report("audio", 0.5, 2), report("video", 0.6, 2)),
        { out: null, unseen: null, got: null });
    assert.deepEqual(read(reader, report("audio", 0.2, 3), report("video", 0.1, 3)),
        { out: 0.2, unseen: 0.1, got: null });
});

test("reports that say no loss figure, or on neither sound nor picture, are passed over", () => {
    const reader = weak.reader();
    assert.equal(read(reader, { type: "remote-inbound-rtp", kind: "audio", timestamp: 1 },
        report("data", 0.9, 1), { type: "codec" }).out, null);
    assert.equal(read(reader, { type: "remote-inbound-rtp", mediaType: "video", fractionLost: 0.2, timestamp: 1 }).unseen, 0.2);
});

test("their sound counts as lost where it was made up here, silence aside", () => {
    const reader = weak.reader();
    assert.equal(read(reader, theirs(100, 96000, 9600, 0)).got, null, "nothing to compare with yet");
    assert.equal(read(reader, theirs(200, 192000, 19200, 0)).got, 0.1);
    assert.equal(read(reader, theirs(300, 288000, 67200, 48000)).got, 0);
    // Nothing comes; what was made up meanwhile is told once something does.
    assert.equal(read(reader, theirs(300, 384000, 163200, 48000)).got, null);
    assert.equal(read(reader, theirs(400, 480000, 163200, 48000)).got, 0.5);
});

/* ---- sounds */

/* Loudness of `hz` in samples from `from` to `to` s. */
function strength(samples, hz, from, to) {
    let re = 0;
    let im = 0;
    const start = Math.round(from * weak.RATE);
    const end = Math.round(to * weak.RATE);
    for (let i = start; i < end; i += 1) {
        re += samples[i] * Math.cos(2 * Math.PI * hz * i / weak.RATE);
        im += samples[i] * Math.sin(2 * Math.PI * hz * i / weak.RATE);
    }
    return 2 * Math.hypot(re, im) / (end - start);
}

function rms(samples, from, to) {
    const part = samples.slice(Math.round(from * weak.RATE), Math.round(to * weak.RATE));
    return Math.sqrt(part.reduce((sum, one) => sum + one * one, 0) / part.length);
}

test("the warning is three knocks, the last lower and ringing on", () => {
    const sound = weak.samples("weak");
    assert.ok(Math.abs(sound.length / weak.RATE - 1.29) < 0.01);
    for (const [from, high] of [[0.02, true], [0.22, true], [0.46, false]]) {
        const up = strength(sound, 392, from, from + 0.1);
        const down = strength(sound, 294, from, from + 0.1);
        assert.equal(up > down, high, "knock at " + from);
    }
    // Between first two it dies away; last still sounds where a short knock is over.
    assert.ok(rms(sound, 0.17, 0.19) < rms(sound, 0.02, 0.04) / 2);
    assert.ok(rms(sound, 0.75, 0.8) > 0.1);
    assert.ok(rms(sound, 1.288, 1.29) < 0.002, "cut off");
});

test("good again rises, is shorter and quieter, and neither sound clips", () => {
    const good = weak.samples("good");
    const bad = weak.samples("weak");
    assert.ok(strength(good, 392, 0.02, 0.12) > strength(good, 587, 0.02, 0.12));
    assert.ok(strength(good, 587, 0.2, 0.3) > strength(good, 392, 0.2, 0.3));
    assert.ok(good.length < bad.length / 2);
    const top = (samples) => samples.reduce((most, one) => Math.max(most, Math.abs(one)), 0);
    assert.ok(top(good) < top(bad) && top(bad) < 0.5);
});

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

/* Report as `reader` gives it: share `lost` of 100 packets, or none. `thin`: spread too thinly to
 * be called harm. */
function report(lost, late, few, thin) {
    return lost === null ? null : {
        harm: thin ? 0 : lost >= 0.25 ? 2 : lost >= 0.1 ? 1 : 0, few, late,
        lost: lost * 100, all: 100
    };
}

/* What judge is shown: sound's loss reported (`out`), picture's (`unseen`), theirs (`got`). */
function look(given) {
    const { out, unseen, got, picture, resting, late, few, thin } = Object.assign(
        {
            out: 0, unseen: null, got: 0, picture: true, resting: false, late: false, few: false, thin: false
        }, given
    );
    return {
        sound: report(out, late, few, thin), picture: report(unseen, late, few, thin), got, wanted: picture, resting
    };
}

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
    for (let at = 0; at < looks; at += 1) {
        const now = judge(look(link(at, level)));
        if (now.level !== level) {
            level = now.level;
            changes.push([at, level]);
        }
        if (now.weak !== told) {
            told = now.weak;
            changes.push([at, told ? "weak" : "fine"]);
        }
        if (now.sound) {
            changes.push([at, now.sound === "weak" ? "knock" : "chime"]);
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
    assert.deepEqual(sizes, [[1, HALF], [3, QUARTER], [6, weak.OFF]]);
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

test("lost picture stands for lost sound, of which the engine may tell nothing", () => {
    assert.deepEqual(call(9, (_, level) => ({ out: null, unseen: level < HALF ? 0.1 : 0 })).slice(0, 2),
        [[1, HALF], [1, "weak"]]);
    assert.equal(lookOf(call(9, () => ({ out: null, unseen: 0.4 })), QUARTER), 0);
});

test("a long round trip shrinks the picture too, but while their sound breaks up never takes the camera", () => {
    const sizes = (link) => call(60, link).filter(([, what]) => typeof what === "number");
    assert.deepEqual(sizes((_, level) => ({ out: null, unseen: 0, late: level < HALF }))[0], [1, HALF]);
    const both = sizes((_, level) => ({ out: null, unseen: 0, late: level < QUARTER, got: 0.3 }));
    assert.deepEqual(both.slice(0, 2), [[1, HALF], [3, QUARTER]]);
    // Nor is it called good.
    assert.deepEqual(sizes(() => ({ out: null, unseen: 0, late: true, got: 0.3 })), [[1, HALF], [3, QUARTER]]);
    assert.ok(sizes(() => ({ out: null, unseen: 0, late: true })).some(([, what]) => what === weak.OFF));
    // Camera off: nothing but round trip tells.
    const gone = (after) => sizes((at, level) => ({
        out: null, unseen: level === weak.OFF ? 0 : 0.4, late: level === weak.OFF && at < after
    }));
    const back = (changes) => changes.find(([at, what]) => at > 4 && what === QUARTER)[0];
    assert.ok(back(gone(30)) >= 39);
    assert.ok(back(gone(0)) < 20);
});

test("one long trip alone does not start the wait for a larger picture anew, two do", () => {
    const back = (spike, got = 0) => call(60, (at) => ({ out: null, unseen: at === 0 ? 0.4 : 0, late: spike(at), got }))
        .find(([, what]) => what === HALF)[0];
    const plain = back(() => false);
    assert.equal(back((at) => at === 6), plain + 1);
    assert.equal(back((at) => at === 6 || at === 7), plain + 7);
    // May be their way's.
    assert.equal(back((at) => at === 6 || at === 7, 0.3), plain + 2);
});

test("long trips far apart are not a row, though reports between are on few packets", () => {
    const spikes = (apart) => call(60, (at) => (
        { out: null, unseen: 0, few: true, late: at % apart === 0, picture: false }
    ));
    assert.deepEqual(spikes(5), []);
    assert.deepEqual(only(spikes(1), ["weak"]), ["weak"]);
    // Nor do they stand in for lost packets, or a verdict end up with those of before.
    const mixed = call(60, (at) => (
        { out: null, unseen: at < 2 ? 0.12 : 0, late: at > 20 && at % 5 === 0, few: at > 3, picture: false }
    ));
    assert.deepEqual(only(mixed, ["weak", "fine"]), ["weak", "fine"]);
});

test("few packets keep a row that has lost ones in it, and none from the size before", () => {
    // By look: "lost", "late", "few", or "" for a clean one.
    const sizes = (row) => call(row.length, (at) => ({
        out: null, unseen: row[at] === "much" ? 0.4 : row[at] === "lost" ? 0.12 : 0,
        late: row[at] === "late", few: row[at] === "few"
    })).filter(([, what]) => typeof what === "number");
    assert.deepEqual(sizes(["much", "lost", "late", "few", "lost"]), [[0, QUARTER], [4, weak.OFF]]);
    assert.deepEqual(sizes(["lost", "lost", "late", "few", "late", "few"]), [[1, HALF]]);
});

test("not good again while picture stays small for what is lost", () => {
    const said = (rest) => only(call(200, (look) => (
        { out: null, unseen: look < 1 ? 0.4 : rest, thin: look > 0 }
    )), ["weak", "fine"]);
    assert.deepEqual(said(0.13), ["weak"]);
    assert.deepEqual(said(0.07), ["weak", "fine"]);
});

test("in a voice call sound that comes late but whole is told, not knocked about", () => {
    const link = (loss) => call(20, () => ({ out: null, unseen: loss, late: true, picture: false }));
    assert.deepEqual(link(0).map(([, what]) => what), ["weak"]);
    assert.deepEqual(link(0.1).map(([, what]) => what), ["weak", "knock"]);
});

test("one that never sends sound does not keep the notice up", () => {
    const changes = call(40, (at) => ({ out: null, unseen: at < 2 ? 0.1 : 0, got: null }));
    assert.deepEqual(only(changes, ["weak", "fine"]), ["weak", "fine"]);
});

test("without word on ours the camera stays off, whatever comes in", () => {
    const changes = call(80, (at) => ({ out: null, unseen: at < 6 ? 0.4 : at === 6 ? 0 : null }));
    assert.equal(changes.filter(([at, what]) => at > 6 && typeof what === "number").length, 0);
    // Nor is the picture made larger when nothing at all is heard.
    const deaf = call(80, (at) => ({ out: null, unseen: at === 0 ? 0.4 : at === 1 ? 0 : null, got: null }));
    assert.deepEqual(deaf.filter(([, what]) => typeof what === "number"), [[0, QUARTER]]);
});

test("the smallest picture gets longer to settle before the camera goes", () => {
    const off = (lost) => lookOf(call(12, (_, level) => ({ out: level < QUARTER ? 0.4 : lost })), weak.OFF);
    assert.equal(off(0.1), 3);
    assert.equal(off(0.4), 2);
});

test("a picture still losing now and then is not made larger", () => {
    const link = (every) => (look) => ({ out: look === 0 ? 0.4 : 0, unseen: look % every ? 0 : 0.16 });
    assert.equal(lookOf(call(100, link(5)), HALF), -1);
    assert.ok(lookOf(call(100, link(40)), HALF) > 0);
});

test("loss spread thinly keeps the picture from growing, and much of it makes it smaller", () => {
    const sizes = (thinly) => call(100, (look, level) => ({
        out: null, unseen: look < 2 ? 0.12 : level === FULL ? 0 : thinly, thin: look >= 2
    })).filter(([, what]) => typeof what === "number");
    assert.equal(sizes(0.04).pop()[1], FULL);
    assert.deepEqual(sizes(0.07), [[1, HALF]]);
    const much = sizes(0.11);
    assert.deepEqual(much.map(([, what]) => what), [HALF, QUARTER], "or camera taken for it");
    assert.equal(much[1][0], 11);
    // Found out at full size too, however long all was well.
    const later = call(200, (look) => ({ out: null, unseen: look < 150 ? 0 : 0.13, thin: true }));
    assert.ok(lookOf(later, HALF) > 155 && lookOf(later, HALF) < 170, JSON.stringify(later));
    // Old loss fades.
    const share = (look) => (look < 2 ? 0.12 : look < 12 ? 0.07 : 0);
    assert.deepEqual(call(60, (look) => ({ out: null, unseen: share(look), thin: look >= 2 }))
        .filter(([, what]) => typeof what === "number"), [[1, HALF], [14, FULL]]);
    const once = call(60, (look, level) => ({
        out: null, unseen: look < 2 || look === 3 ? 0.12 : 0, thin: look === 3, got: level === HALF ? 0 : null
    }));
    assert.ok(lookOf(once, FULL) > 0);
});

test("a report on a few packets is no news of the picture: trouble goes on being counted", () => {
    const link = (few) => call(40, (look, level) => {
        const luck = look >= 20 || (level === QUARTER && look % 2);
        return { out: null, unseen: luck ? 0 : 0.12, few: few && luck };
    });
    assert.ok(lookOf(link(true), weak.OFF) > 0);
    assert.equal(lookOf(link(false), weak.OFF), -1);
    // Nor good news, whatever it says.
    const odd = (unseen) => call(60, (look) => (
        { out: null, unseen: look < 1 ? 0.4 : look < 11 && look % 2 ? unseen : 0, few: look % 2 > 0, thin: look > 0 }
    ));
    assert.deepEqual(odd(0.5), odd(0));
    assert.equal(lookOf(call(60, (look) => ({ out: null, unseen: look ? 0 : 0.4, few: look > 0 })), HALF), -1);
    // Without camera few is all there is.
    const voice = (few) => only(call(20, (look) => (
        { out: null, unseen: look < 2 ? 0.12 : 0, few: look >= 2 && look !== few, picture: false }
    )), ["weak", "fine"]);
    assert.deepEqual(voice(12), ["weak", "fine"]);
    assert.deepEqual(voice(-1), ["weak"]);
});

test("camera's stand-in, a packet or two, says enough for the camera to come back", () => {
    for (const idle of [{ unseen: 0, few: true }, { unseen: 0.5, thin: true }]) {
        const sizes = call(60, (look, level) => (
            { out: null, unseen: look < 6 ? 0.4 : 0, ...(level === weak.OFF ? idle : {}) }
        )).filter(([, what]) => typeof what === "number");
        const [[gone], [small], [half]] = sizes.slice(sizes.findIndex(([, what]) => what === weak.OFF));
        assert.deepEqual([small - gone, half - small], [10, 10], JSON.stringify(idle));
    }
});

test("a middle size that loses a little too much is left, and tried ever later", () => {
    const changes = call(900, (look, level) => ({
        out: null, unseen: look < 1 ? 0.4 : level < QUARTER ? 0.12 : 0, thin: look > 0
    }));
    const tries = changes.filter(([, what]) => what === HALF).map(([look]) => look);
    assert.ok(tries.length > 3 && tries.length < 13, String(tries));
    assert.ok(tries[3] - tries[2] > tries[1] - tries[0]);
});

test("a size that held with some loss does not make the next wait short", () => {
    // Half fails at once, then holds its trial at 7 %, or without loss, then fails.
    const wait = (some) => {
        let tries = 0;
        let since = 0;
        let before = FULL;
        const changes = call(300, (look, level) => {
            tries += level === HALF && before === QUARTER ? 1 : 0;
            since = level === before ? since + 1 : 0;
            before = level;
            const fails = look < 1 || (level === HALF && (tries < 2 || since > 11));
            return { out: null, unseen: fails ? 0.4 : level === HALF ? some : 0, thin: !fails };
        });
        const downs = changes.filter(([, what]) => what === QUARTER).map(([look]) => look);
        return changes.find(([look, what]) => look > downs[2] && what === HALF)[0] - downs[2];
    };
    assert.equal(wait(0.07), 20);
    assert.equal(wait(0.04), 10);
});

test("long round trips take the camera even if their sound breaks up now and then", () => {
    const changes = call(60, (look) => ({ out: null, unseen: 0, late: true, got: look % 5 ? 0 : 0.15 }));
    assert.ok(lookOf(changes, weak.OFF) > 0);
});

test("round trip alone takes the camera much later than lost sound does", () => {
    const off = (lost, late) => lookOf(call(30, (_, level) => (
        level < QUARTER ? { out: 0.4 } : { out: null, unseen: lost, late }
    )), weak.OFF);
    assert.equal(off(0.12, false), 3);
    assert.equal(off(0, true), 8);
});

test("good again needs no report on our sound, which may be long in coming", () => {
    const changes = call(12, (look) => ({ out: null, got: look < 4 ? 0.5 : 0, picture: false }));
    assert.deepEqual(only(changes, ["fine", "chime"]), ["fine", "chime"]);
});

test("a camera off soon after it came back does not leave the notice standing", () => {
    for (const resting of [false, true]) {
        const judge = weak.judge();
        let now = { level: 0 };
        const see = (out, picture) => {
            now = judge(look({ out, picture, resting: resting && !picture }));
        };
        for (let i = 0; i < 10 && now.level < weak.OFF; i += 1) {
            see(0.4, true);
        }
        for (let i = 0; i < 20 && now.level === weak.OFF; i += 1) {
            see(0, true);
        }
        assert.equal(now.level, QUARTER);
        see(0, true);
        const sounds = [];
        for (let i = 0; i < 6; i += 1) {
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
        assert.deepEqual([changes[0][0], changes[1][0]], [6, 7], "one bad look is no weak connection, three are");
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
    for (let i = 0; i < 10; i += 1) {
        judge(look({ out: 0.4 }));
    }
    return judge;
}

test("a camera switched off while paused starts small when it is on again, and that size is judged", () => {
    const judge = pausedJudge();
    for (let i = 0; i < 30; i += 1) {
        assert.equal(judge(look({ picture: false })).level, QUARTER);
    }
    for (let i = 0; i < 9; i += 1) {
        assert.equal(judge(look({})).level, QUARTER, "larger before this size is known to hold");
    }
    assert.equal(judge(look({})).level, QUARTER);
    assert.equal(judge(look({})).level, HALF);
});

test("in background a paused camera stays paused, and nothing is called good", () => {
    const judge = pausedJudge();
    for (let i = 0; i < 30; i += 1) {
        assert.deepEqual({ ...judge(look({ picture: false, resting: true })) },
            { level: weak.OFF, weak: true, sound: "" });
    }
    assert.equal(judge(look({})).level, QUARTER, "link held all along: no need to wait");
});

/* ---- statistics */

/* Their reports on one kind: counts go on from report to report, `trip` in s. */
function ledger(kind) {
    const one = { type: "remote-inbound-rtp", kind, timestamp: 0, packetsReceived: 0, packetsLost: 0 };
    return (came, lost, trip) => {
        one.timestamp += 1;
        one.packetsReceived += came;
        one.packetsLost += lost;
        one.roundTripTime = trip;
        return { ...one };
    };
}

function theirs(packets, all, made, silent) {
    return {
        type: "inbound-rtp", kind: "audio", packetsReceived: packets, totalSamplesReceived: all,
        concealedSamples: made, silentConcealedSamples: silent
    };
}

function read(reader, ...stats) {
    const { sound, picture, got } = reader.read(stats);
    return { sound: sound && { ...sound }, picture: picture && { ...picture }, got };
}

const NOTHING = { sound: null, picture: null, got: null };

test("each report of theirs on our sound and picture is told once, counted from the one before", () => {
    const reader = weak.reader();
    const sound = ledger("audio");
    const picture = ledger("video");
    assert.deepEqual(read(reader), NOTHING);
    // First: lost since call began, not now.
    assert.deepEqual(read(reader, sound(100, 90), picture(100, 90)), NOTHING);
    const second = [sound(200, 0), picture(60, 40)];
    assert.deepEqual(read(reader, ...second),
        {
            sound: { harm: 0, few: false, lost: 0, all: 200, late: false },
            picture: { harm: 2, few: false, lost: 40, all: 100, late: false }, got: null
        });
    // Engine keeps showing old reports.
    assert.deepEqual(read(reader, ...second), NOTHING);
    assert.deepEqual(read(reader, sound(160, 40), second[1]),
        { sound: { harm: 1, few: false, lost: 40, all: 200, late: false }, picture: null, got: null });
    const old = ledger("video");
    old(100, 0);
    const named = { ...old(60, 40), kind: undefined, mediaType: "video", timestamp: 9 };
    const other = weak.reader();
    read(other, { ...named, packetsLost: 0, timestamp: 8 });
    assert.equal(read(other, named).picture.harm, 2);
});

test("few packets need more loss to count than many: what chance makes of a harmless link does not", () => {
    const harmOf = (came, lost) => {
        const reader = weak.reader();
        const picture = ledger("video");
        read(reader, picture(100, 0));
        return read(reader, picture(came, lost)).picture.harm;
    };
    assert.equal(harmOf(300, 0), 0);
    assert.equal(harmOf(270, 30), 0);
    assert.equal(harmOf(255, 45), 1);
    // Quarter size.
    assert.equal(harmOf(21, 3), 0);
    assert.equal(harmOf(19, 5), 0);
    assert.equal(harmOf(25, 7), 1);
    assert.equal(harmOf(16, 8), 2);
    // Stand-in for camera: packet or two.
    assert.equal(harmOf(0, 2), 0);
});

test("few packets are put together until there are enough for a verdict", () => {
    const reader = weak.reader();
    const picture = ledger("video");
    read(reader, picture(100, 0));
    const first = picture(9, 1, 0.05);
    assert.deepEqual(read(reader, first).picture, { harm: 0, few: true, lost: 1, all: 10, late: false });
    // Same report again is still known.
    assert.deepEqual(read(reader, first), NOTHING);
    assert.deepEqual(read(reader, picture(8, 2, 0.05)).picture,
        { harm: 0, few: false, lost: 3, all: 20, late: false });
    // Counted anew from there; plain loss needs no waiting.
    assert.equal(read(reader, picture(5, 2)).picture.few, true);
    assert.deepEqual(read(reader, picture(1, 4)).picture, { harm: 2, few: false, lost: 6, all: 12, late: false });
    assert.equal(read(reader, picture(10, 0)).picture.few, true);
});

test("counts that begin anew are counted from there", () => {
    const reader = weak.reader();
    read(reader, ledger("video")(9000, 0));
    const picture = ledger("video");
    assert.deepEqual(read(reader, picture(60, 40)), NOTHING);
    assert.equal(read(reader, picture(60, 40)).picture.harm, 2);
});

test("the report after a change of size covers the size before too, and is only counted from", () => {
    const reader = weak.reader();
    const picture = ledger("video");
    const sound = ledger("audio");
    read(reader, picture(100, 0), sound(100, 0));
    assert.equal(read(reader, picture(50, 50), sound(100, 0)).picture.harm, 2);
    reader.forget();
    assert.deepEqual(read(reader, picture(50, 50), sound(50, 50)), NOTHING);
    const next = read(reader, picture(50, 0), sound(100, 0));
    assert.deepEqual([next.picture.harm, next.sound.harm], [0, 0]);
});

test("a round trip is long against the call's best, which slowly makes room for a new route", () => {
    const reader = weak.reader();
    const picture = ledger("video");
    const late = (trip) => read(reader, picture(20, 0, trip)).picture?.late;
    // Queue full from the start: best is not what is found then.
    late(0.36);
    assert.equal(late(0.36), true);
    assert.equal(late(0.34), false);
    assert.equal(late(0.1), false);
    assert.equal(late(0.23), false);
    assert.equal(late(0.27), true);
    // Size changed: best stays.
    reader.forget();
    late(0.3);
    assert.equal(late(0.3), true);
    let looks = 0;
    while (looks < 1000 && late(0.35)) {
        looks += 1;
    }
    assert.ok(looks > 60 * SECOND && looks < 240 * SECOND, String(looks));
    // Without picture: what is found is the route's own.
    reader.forget(Infinity);
    late(0.9);
    assert.equal(late(1), false);
    assert.equal(late(undefined), false);
});

test("light loss that sound survives leaves the camera on, with as few packets as small pictures send", () => {
    // Packets a look, by size, stand-in last. Seeded: same draw each run.
    const packets = [160, 90, 24, 2];
    let seed = 7;
    const chance = () => {
        seed = (seed * 48271) % 2147483647;
        return seed / 2147483647;
    };
    for (const camera of [true, false]) {
        const reader = weak.reader();
        const picture = ledger("video");
        const changes = call(100 * 60 * SECOND, (_, level) => {
            const sent = packets[camera ? level : weak.OFF];
            let lost = 0;
            for (let i = 0; i < sent; i += 1) {
                lost += chance() < 0.05 ? 1 : 0;
            }
            const seen = read(reader, picture(sent - lost, lost, 0.05));
            return { out: null, unseen: seen.picture && [0, 0.1, 0.4][seen.picture.harm], picture: camera };
        });
        assert.deepEqual(only(changes, [weak.OFF, "weak", "knock"]), []);
    }
});

test("a report on which nothing of ours got there is no news", () => {
    const reader = weak.reader();
    const picture = ledger("video");
    read(reader, picture(100, 0));
    assert.deepEqual(read(reader, picture(0, 0, 0.05)), NOTHING);
    assert.equal(read(reader, picture(0, 60)).picture.harm, 2);
});

test("reports on neither sound nor picture are passed over", () => {
    const reader = weak.reader();
    const data = ledger("data");
    read(reader, data(100, 0));
    assert.deepEqual(read(reader, data(0, 100), { type: "codec" }), NOTHING);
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

test("a call's end falls, one that broke off lower and slower, and neither clips or is cut off", () => {
    const ended = weak.samples("ended");
    const lost = weak.samples("lost");
    for (const [sound, high, low, second] of [[ended, 392, 294, 0.34], [lost, 294, 220, 0.6]]) {
        assert.ok(strength(sound, high, 0.02, 0.12) > strength(sound, low, 0.02, 0.12));
        assert.ok(strength(sound, low, second + 0.02, second + 0.12) > strength(sound, high, second + 0.02, second + 0.12));
        assert.ok(sound.every((one) => Math.abs(one) < 0.5));
        const end = sound.length / weak.RATE;
        assert.ok(rms(sound, end - 0.002, end) < 0.005, "cut off");
        // Page is kept for 2 s (calls.rs `CLOSING`), its sound's way out included.
        assert.ok(end < 1.6, String(end));
    }
    assert.ok(lost.length > ended.length);
});

/* Looks as string: "x" trouble, "." none, capitals ("X", ":") with picture sent. Answers same
 * length: "s" small, "-" full. */
function speaking(looks) {
    const speaker = weak.speaker();
    return Array.from(looks, (one) => (speaker("xX".includes(one), "X:".includes(one)) ? "s" : "-")).join("");
}

test("our voice is small from the first trouble until a clean minute, picture first", () => {
    assert.equal(speaking("..x" + ".".repeat(31)), "--" + "s".repeat(30) + "--");
    assert.equal(speaking("x" + ".".repeat(29) + "x" + ".".repeat(30)), "s".repeat(60) + "-", "minute starts anew");
    assert.equal(speaking("XXX:x"), "----s");
    // Picture back does not make it full any sooner, or later.
    assert.equal(speaking("x" + ":".repeat(30)), "s".repeat(30) + "-");
});

test("our voice stays small if full did not work, and has another chance if it did for long", () => {
    const once = "x" + ".".repeat(30);
    assert.equal(speaking(once + ".".repeat(59) + "x" + ".".repeat(300)).slice(90), "s".repeat(301));
    // Trouble that goes on does not wear that off.
    assert.equal(speaking(once + "x".repeat(100) + ".".repeat(100)).slice(31), "s".repeat(200));
    assert.equal(speaking(once + ".".repeat(60) + "x" + ".".repeat(31)).slice(91), "s".repeat(30) + "--");
});

test("sound is asked for in the Opus line alone, whatever was there", () => {
    const chromium = [
        "v=0", "m=audio 9 UDP/TLS/RTP/SAVPF 111 63 9", "a=ptime:20", "a=rtpmap:9 G722/8000",
        "a=rtpmap:111 opus/48000/2",
        "a=rtcp-fb:111 transport-cc", "a=fmtp:111 minptime=10; maxaveragebitrate=64000; useinbandfec=1", "a=maxptime:120",
        "a=rtpmap:63 red/48000/2", "a=fmtp:63 111/111", "m=video 9 UDP/TLS/RTP/SAVPF 96", "a=rtpmap:96 VP8/90000", ""
    ].join("\r\n");
    const small = [
        "v=0", "m=audio 9 UDP/TLS/RTP/SAVPF 111 63 9", "a=rtpmap:9 G722/8000", "a=rtpmap:111 opus/48000/2",
        "a=fmtp:111 minptime=10; useinbandfec=1;stereo=0;maxaveragebitrate=16000", "a=ptime:60", "a=maxptime:60",
        "a=rtcp-fb:111 transport-cc",
        "a=rtpmap:63 red/48000/2", "a=fmtp:63 111/111", "m=video 9 UDP/TLS/RTP/SAVPF 96", "a=rtpmap:96 VP8/90000", ""
    ].join("\r\n");
    assert.equal(weak.ask(chromium, weak.OURS), small);
    assert.equal(weak.ask(small, weak.OURS), small);
    // Other Piirit asks for less already: goes lower, stays as narrow.
    const piirit = weak.ask("a=rtpmap:109 OPUS/48000/2\n", weak.THEIRS);
    assert.equal(piirit, "a=rtpmap:109 OPUS/48000/2\r\n"
        + "a=fmtp:109 stereo=0;maxaveragebitrate=24000;maxplaybackrate=16000\r\na=ptime:60\r\na=maxptime:60\r\n");
    assert.match(weak.ask(piirit, weak.OURS), /fmtp:109 maxplaybackrate=16000;stereo=0;maxaveragebitrate=16000\r/);
    assert.equal(weak.ask("a=rtpmap:0 PCMU/8000\na=ptime:20\n", weak.THEIRS), "a=rtpmap:0 PCMU/8000\na=ptime:20\n");
});

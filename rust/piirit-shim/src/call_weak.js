/*
 * Weak connection: voice before picture. `judge` reads lost sound both ways, says how much
 * picture to send, when to tell reader, when to knock. `reader` takes lost sound from
 * engine statistics. `samples` makes warning sounds. `speaker` says when own voice goes small,
 * `ask` puts smaller sound into call's description.
 *
 * Needed as Gecko 115 floors video rate by picture size (VideoStreamFactory.cpp: 150 kbit/s
 * at VGA, 40 at 160x120), and its rate control never sees lost sound: on thin link picture
 * starves voice. Lower `maxBitrate` lowers floor too, but pins rate there; smaller picture
 * leaves room above.
 *
 * Served ahead of `call_video.js`, which acts on all this.
 */
var piiritWeak = (function () {
    "use strict";

    /* Ms between looks. Rest counts looks, or reports. */
    var LOOK = 2000;
    /* Lost share that hurts sound; above HEAVY half size won't do. */
    var LOST = 0.1;
    var HEAVY = 0.25;
    /* Larger picture is tried only below this. */
    var EASY = 0.05;
    /* Share of older packets kept at each report: sums look back some TRY_AFTER looks. */
    var FADE = 0.9;
    /* Packets that make a verdict; fewer wait for more, unless loss is plain. */
    var ENOUGH = 20;
    /* Round trip this many s over call's best: queue ahead of slow link is full. Best starts at
     * TRIP: call may begin with queue full. */
    var LATE = 0.15;
    var TRIP = 0.2;
    /* Best forgets this much a look, so new route's longer trip is no trouble for ever. */
    var FORGET = 0.001;
    /* Bad reports in a row that count: one may be chance, or a hiccup long over. Report on few
     * packets breaks no row of lost ones. */
    var TWICE = 2;
    /* Same before camera goes, or warning: smallest picture may yet settle. */
    var LONG = 3;
    /* Same before camera goes for long round trip alone: sound is late, but may be whole. */
    var PATIENT = 8;
    /* Bad looks in a row at their sound before reader is told, then warned. */
    var TOLD = 2;
    var WARNED = 3;
    /* Clean looks before larger picture is tried, doubled each failed try up to most. */
    var TRY_AFTER = 10;
    var TRY_MOST = 90;
    /* Try failed if sound suffers within this many looks. */
    var TRIAL = 12;
    /* Clean looks before reader is told connection is good. */
    var CALM = 4;
    /* Looks between warnings: 30 s. */
    var QUIET = 15;

    /* Looks without trouble before own voice is full again; trouble again this soon after: small
     * for rest of call. */
    var CLEAR = 30;
    var SOON = 60;

    /*
     * Sound to ask for: Opus parameters, ms a packet (each has some 60 bytes of headers). Full
     * queue swallows ICE checks, 30 s without answer end call. THEIRS holds for whole call: can't
     * ask later. 24000 has room for Opus's own repair of lost packets only up to 16 kHz.
     */
    var PACKET = 60;
    var THEIRS = { stereo: 0, maxaveragebitrate: 24000, maxplaybackrate: 16000 };
    var OURS = { stereo: 0, maxaveragebitrate: 16000 };

    /* Divisors of picture size, best first; past last: no picture. */
    var SCALES = [1, 2, 4];
    var OFF = SCALES.length;

    function judge() {
        var level = 0;
        /* Ours: bad reports in a row (sound's rarer, so apart from picture's), looks since last
         * bad one, any report on this size. */
        var bad = { sound: 0, picture: 0 };
        /* Lost packets among those, not only long trips. */
        var hurt = { sound: false, picture: false };
        var clean = 0;
        var heard = false;
        /* Packets of clean stretch, older ones fading. */
        var lost = 0;
        var all = 0;
        /* Theirs: bad looks in a row, looks since. */
        var badHere = 0;
        var cleanHere = CALM;
        var tryAfter = TRY_AFTER;
        var trial = 0;
        var pictured = false;
        var weak = false;
        var warned = false;
        var sinceWarning = QUIET;

        function change(to) {
            level = to;
            bad = { sound: 0, picture: 0 };
            hurt = { sound: false, picture: false };
            heard = false;
            spoil();
        }

        /* Clean stretch starts anew. */
        function spoil() {
            clean = 0;
            lost = 0;
            all = 0;
        }

        /* Count report, if any: "fine", "bad", or "odd": one long trip alone, too few packets of
         * picture to tell, or smallest picture and long trip while their sound breaks up. That may
         * be their way's: no reason to take camera off. */
        function count(which, report, look) {
            if (!report) {
                return "";
            }
            heard = true;
            if (!report.few) {
                lost = lost * FADE + report.lost;
                all = all * FADE + report.all;
            }
            if (report.harm > 0 || (report.late && (look.got < LOST || level < OFF - 1))) {
                bad[which] += 1;
                hurt[which] = hurt[which] || report.harm > 0;
                return report.harm > 0 || bad[which] >= TWICE ? "bad" : "odd";
            }
            if (!report.late && !(report.few && hurt[which])) {
                bad[which] = 0;
                hurt[which] = false;
            }
            return report.late || (report.few && look.wanted && level < OFF) ? "odd" : "fine";
        }

        function easy() {
            return lost <= EASY * all;
        }

        function suffers(times) {
            return bad.sound >= times || bad.picture >= times;
        }

        /* What came since last look, both ways. */
        function hear(look) {
            var news = count("sound", look.sound, look) + count("picture", look.picture, look);
            if (news.includes("bad")) {
                spoil();
            } else if (news ? !news.includes("odd") : look.got !== null && level < OFF) {
                /* Without report on ours, theirs coming in will do, but not to open camera. */
                clean += 1;
            }
            /* Nothing came: neither good nor bad news. */
            if (look.got !== null) {
                badHere = look.got >= LOST ? badHere + 1 : 0;
                cleanHere = look.got >= LOST ? 0 : cleanHere + 1;
            }
        }

        function shrink(heavy) {
            if (trial > 0) {
                /* Larger picture did harm. */
                tryAfter = Math.min(tryAfter * 2, TRY_MOST);
                trial = 0;
                change(level + 1);
            } else {
                change(heavy ? Math.max(level + 1, OFF - 1) : level + 1);
            }
        }

        /* Down on bad sound, up on long clean one. */
        function resize(harm) {
            /* Bad looks it takes, by harm. */
            var times = (level === OFF - 1 ? [PATIENT, LONG, TWICE] : [TWICE, TWICE, 1])[harm];
            if (level < OFF && suffers(times)) {
                shrink(harm > 1);
            } else if (level < OFF - 1 && clean >= TRY_AFTER && lost > LOST * all) {
                /* Too thinly spread for any one report. */
                shrink(false);
            } else if (level > 0 && heard && clean >= tryAfter && (level === OFF || easy())) {
                change(level - 1);
                trial = TRIAL + 1;
            }
            if (trial > 0) {
                trial -= 1;
                if (trial === 0 && easy()) {
                    tryAfter = TRY_AFTER;
                }
            }
        }

        function size(look, harm) {
            if (look.wanted) {
                if (!pictured && level > 0 && level < OFF) {
                    /* On again: what was said without picture says nothing of this size. */
                    change(level);
                }
                resize(harm);
            } else {
                trial = 0;
                if (level === OFF && !look.resting) {
                    /* Switched off by reader: small when on again. */
                    change(OFF - 1);
                }
            }
            pictured = look.wanted;
        }

        /* Sets `weak`, answers sound. `trouble`: picture gone, or smaller and not on trial;
         * `harm`: sound is lost, not just late. */
        function tell(trouble, harm) {
            sinceWarning += 1;
            if (trouble || suffers(TWICE) || badHere >= TOLD) {
                weak = true;
            } else if (weak && trial === 0 && clean >= CALM && cleanHere >= CALM
                    && lost <= LOST * all) {
                weak = false;
                if (warned) {
                    warned = false;
                    return "good";
                }
            }
            /* While picture can shrink, or sound is late but whole, words are enough. */
            if (!warned && sinceWarning >= QUIET
                    && (level === OFF || (harm && suffers(LONG)) || badHere >= WARNED)) {
                warned = true;
                sinceWarning = 0;
                return "weak";
            }
            return "";
        }

        /*
         * One look, as `reader` reads it, with `wanted`: reader wants camera on; `resting`: so,
         * but app is in background. Answers `level` (index into SCALES, or OFF), `weak` (tell
         * reader), `sound` ("weak", "good", "").
         */
        return function (look) {
            /* Trial's harm is ours, undone at once: not told. */
            var trying = trial > 0;
            var before = level;
            var harm = Math.max(look.sound?.harm || 0, look.picture?.harm || 0);
            hear(look);
            size(look, harm);
            var sound = tell(level === OFF || (level > before && !trying), harm > 0);
            return { level: level, weak: weak, sound: sound };
        };
    }

    /* One look: is own voice to be small? `trouble`: link weak or down; `picture`: one is sent,
     * and gives way first. */
    function speaker() {
        var small = false;
        var clear = 0;
        var since = SOON;
        var stays = false;
        return function (trouble, picture) {
            since += 1;
            clear = trouble ? 0 : clear + 1;
            if (!small && trouble && !picture) {
                small = true;
                stays = since <= SOON;
            } else if (small && !stays && clear >= CLEAR) {
                small = false;
                since = 0;
            }
            return small;
        };
    }

    /* `sdp` with `wish` for sound to its writer. Without Opus: as is. */
    function ask(sdp, wish) {
        var found = /^a=rtpmap:(\d+) opus\//im.exec(sdp);
        if (!found) {
            return sdp;
        }
        var map = "a=rtpmap:" + found[1] + " ";
        var fmtp = "a=fmtp:" + found[1] + " ";
        var given = [];
        var lines = sdp.split(/\r?\n/).filter(function (line) {
            if (line.startsWith(fmtp)) {
                given = line.slice(fmtp.length).split(";").filter(function (one) {
                    return !(one.split("=")[0].trim() in wish);
                });
                return false;
            }
            return !/^a=(max)?ptime:/.test(line);
        });
        var wished = Object.keys(wish).map(function (name) {
            return name + "=" + wish[name];
        });
        var at = lines.findIndex(function (line) {
            return line.startsWith(map);
        });
        lines.splice(at + 1, 0, fmtp + given.concat(wished).join(";"),
            "a=ptime:" + PACKET, "a=maxptime:" + PACKET);
        return lines.join("\r\n");
    }

    /*
     * Reads one connection's statistics. Gecko tells our sound's loss only if other end is Gecko
     * too, so picture's stands for it: same queue. Queue that drops old packets hides loss, and
     * camera's stand-in is a packet a second: there round trip tells. Late sound of theirs is
     * lost sound: engine makes up for it (`concealedSamples`).
     */
    function reader() {
        /* Per kind: counts in last report on this size. */
        var marks = { audio: null, video: null };
        var best = TRIP;
        var before = null;
        var packets = 0;

        /* Their new report on ours: `harm` 0, 1 or 2 (half size won't do), `few` packets to say
         * so, which next report counts again, `lost` of `all`, `late`. Null if none, or nothing
         * to count from yet. */
        function reported(one) {
            var kind = one.kind || one.mediaType;
            if (!(kind in marks)) {
                return null;
            }
            var trip = one.roundTripTime;
            if (typeof trip === "number") {
                best = Math.min(trip, best + FORGET);
            }
            var mark = marks[kind];
            var now = { lost: one.packetsLost || 0, came: one.packetsReceived || 0 };
            now.all = now.lost + now.came;
            now.told = now.all;
            if (!mark || now.all < mark.told) {
                /* First, or counting began anew. */
                marks[kind] = now;
                return null;
            }
            if (now.all === mark.told) {
                /* Report known already, or nothing of ours got there: trip told is old. */
                return null;
            }
            mark.told = now.all;
            var lost = now.lost - mark.lost;
            var all = now.all - mark.all;
            /* More than chance makes of LOST: small picture is few packets. */
            var harm = 0;
            if (lost > 2 && lost > LOST * all + 2 * Math.sqrt(LOST * all)) {
                harm = lost >= HEAVY * all ? 2 : 1;
            }
            var few = harm === 0 && all < ENOUGH;
            if (!few) {
                marks[kind] = now;
            }
            return {
                harm: harm, few: few, lost: lost, all: all, late: trip >= best + LATE
            };
        }

        /* Share of their sound made up here since any last came; silence made up is not heard.
         * Null while none comes. */
        function madeUp(one) {
            var now = {
                all: one.totalSamplesReceived || 0,
                made: (one.concealedSamples || 0) - (one.silentConcealedSamples || 0),
                packets: one.packetsReceived || 0
            };
            var last = before;
            if (last && (now.all <= last.all || now.packets <= last.packets)) {
                return null;
            }
            before = now;
            if (!last) {
                return null;
            }
            return Math.max(0, now.made - last.made) / (now.all - last.all);
        }

        return {
            read: function (stats) {
                var seen = { sound: null, picture: null, got: null, came: false };
                stats.forEach(function (one) {
                    var sound = (one.kind || one.mediaType) === "audio";
                    if (one.type === "remote-inbound-rtp") {
                        seen[sound ? "sound" : "picture"] = reported(one);
                    } else if (one.type === "inbound-rtp" && sound) {
                        seen.got = madeUp(one);
                        seen.came = one.packetsReceived > packets;
                        packets = one.packetsReceived;
                    }
                });
                return seen;
            },
            /* Size changed, or link was down: count anew, `trip` as call's best if given. */
            forget: function (trip) {
                marks = { audio: null, video: null };
                best = trip || best;
            }
        };
    }

    /*
     * Sounds, made here: no file to load over the link in trouble. Notes: start s, Hz, loudness,
     * ring (1 = short knock). Warning: two knocks, then lower one that rings on. Good again: two
     * rising, quieter. Call ended: two falling, quieter. Lost: two low, slow, both ring on.
     * Someone else calls: three high, quick.
     */
    var RATE = 24000;
    var KNOCKS = {
        weak: [[0, 392, 1, 1], [0.2, 392, 1, 1], [0.44, 294, 1.35, 2.4]],
        good: [[0, 392, 0.9, 1], [0.16, 587, 1, 1]],
        ended: [[0, 392, 1, 1], [0.34, 294, 1, 1.8]],
        lost: [[0, 294, 1, 2.6], [0.6, 220, 1.1, 2.6]],
        second: [[0, 784, 1, 1], [0.11, 784, 1, 1], [0.22, 784, 1, 1]]
    };
    var PEAK = { weak: 0.48, good: 0.39, ended: 0.39, lost: 0.48, second: 0.39 };
    /* Overdrive: evens out strike and ring, so small speaker carries it. */
    var DRIVE = { weak: 16, good: 5, ended: 5, lost: 16, second: 5 };
    /* Wooden bar: partials as multiple of Hz, loudness, fade per s. */
    var WOOD = [[1, 1, 16], [2.76, 0.8, 26], [5.4, 0.5, 45]];

    /* Seconds a knock lasts. */
    function length(note) {
        return note[3] > 1 ? 0.85 : 0.32;
    }

    /* One knock added to `into`. */
    function strike(into, note) {
        var from = Math.round(note[0] * RATE);
        var long = length(note);
        var count = Math.min(Math.round(long * RATE), into.length - from);
        var fade = note[3] > 1 ? 0.12 : 0.05;
        for (var i = 0; i < count; i += 1) {
            var t = i / RATE;
            var edge = Math.min(t / 0.001, 1) * Math.min((long - t) / fade, 1);
            /* Stick's click. */
            var value = 0.35 * (2 * Math.random() - 1) * Math.exp(-t * 220);
            for (var part of WOOD) {
                value += part[1] * Math.sin(2 * Math.PI * note[1] * part[0] * t)
                    * Math.exp(-t * part[2] / note[3]);
            }
            into[from + i] += value * edge * note[2];
        }
    }

    /* Samples of sound `which` at RATE, loudest at its PEAK. */
    function samples(which) {
        var notes = KNOCKS[which];
        var last = notes[notes.length - 1];
        var into = new Float32Array(Math.ceil((last[0] + length(last)) * RATE));
        notes.forEach(function (note) {
            strike(into, note);
        });
        var top = 0;
        for (var one of into) {
            top = Math.max(top, Math.abs(one));
        }
        for (var i = 0; i < into.length; i += 1) {
            into[i] = Math.tanh(DRIVE[which] * into[i] / top) * PEAK[which];
        }
        return into;
    }

    return {
        LOOK: LOOK,
        TRIP: TRIP,
        SCALES: SCALES,
        OFF: OFF,
        judge: judge,
        reader: reader,
        speaker: speaker,
        ask: ask,
        THEIRS: THEIRS,
        OURS: OURS,
        RATE: RATE,
        samples: samples
    };
}());

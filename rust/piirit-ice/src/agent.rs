//! ICE with the other end (RFC 8445), done here in place of engine, so that it can go on over
//! another network. Engine does its own small ICE with us, on loopback, which always succeeds;
//! STUN never passes from one side to the other. All else (DTLS, SRTP) goes through unread, over
//! one chosen way. No I/O, no clock: both come from caller.

use std::net::SocketAddr;

use crate::random::Random;
use crate::sdp::{self, Candidate, Kind, Login};
use crate::stun::{self, Builder, Id, Message};
use crate::turn::{Relay, Server};
use crate::Ms;

/// A way carries packets only while an answer to our own check is no older.
const FRESH: Ms = 5_000;
/// Older than this: asked for more often.
const LATE: Ms = 2_000;
/// Queue ahead of a weak link is full: answers take this much longer than they can, several in a
/// row, or none came for so long.
const LONGER: Ms = 300;
const LONG: u32 = 5;
const UNANSWERED: Ms = 4_000;
/// Nothing heard for this long: ways are asked anew.
const QUIET: Ms = 2_500;
/// RFC 7675: no sign of life, no more sending.
const CONSENT: Ms = 30_000;
/// Engine's sound waits so long for a sign that their handshake is done. They can't read it
/// before, and in a full queue it would cost them our last handshake packet, again and again.
const SHAKING: Ms = 5_000;
/// Head start of direct ways.
const HOLD: Ms = 500;
/// Same after a move, when direct ways seldom work.
const HOLD_MOVED: Ms = 200;
/// Ways are asked this often at first, and for how long.
const EAGER: Ms = 200;
const EAGER_FOR: Ms = 5_000;
const PATIENT: Ms = 1_000;
/// While they are heard link is full, not gone: other ways asked seldom, one eager search in so long.
const SELDOM: Ms = 4_000;
const EAGER_AGAIN: Ms = 30_000;
/// On a relay: direct ways are asked on for this long.
const BETTER_FOR: Ms = 10_000;
/// Their relay lets ours in only if it heard of it in the last 5 min.
const RELAYS_MEET: Ms = 15_000;
/// Their sound comes over another way though ours was heard this long ago: theirs it is.
const LEFT: Ms = 300;
/// Checks a tick of 50 ms, answers to their checks apart: under 7 kB/s.
const CHECKS: usize = 2;
const WAYS: usize = 40;
/// Of those, for addresses only their checks show.
const WAYS_KEPT: usize = 8;
const ADDRESSES: usize = 20;
const RELAYS: usize = 4;
/// DTLS from engine before there is a way: one flight.
const HELD: usize = 8;

/// How the call's connection is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// No sound from the other end yet.
    Checking,
    /// Sound can go both ways.
    Connected,
    /// Nothing heard; may come back.
    Disconnected,
    /// Given up.
    Failed,
}

/// Way in use, or none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Health {
    /// Proven lately, and they come by it.
    Well,
    /// They come by it, answers don't: queue ahead is full, or ours is lost.
    Full,
    Gone,
}

/// What caller is to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Out {
    Net(SocketAddr, Vec<u8>),
    Engine(Vec<u8>),
    State(State),
    /// Way in use takes far longer than it can, or not.
    Slow(bool),
    /// For call log; no addresses.
    Note(&'static str),
}

/// How a packet leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Via {
    Direct,
    /// Place in `relays`.
    Relay(usize),
}

/// One address of theirs, one way of ours to it.
#[derive(Debug)]
struct Way {
    id: u32,
    via: Via,
    to: SocketAddr,
    /// Their address is on a relay server.
    relayed: bool,
    /// They signed from there: packets are let in.
    signed: bool,
    proven: Option<Ms>,
    heard: Option<Ms>,
    asked: Option<Ms>,
    trip: Ms,
    /// Shortest `trip`, and how many in a row were far longer.
    best: Ms,
    long: u32,
}

impl Way {
    fn direct(&self) -> bool {
        self.via == Via::Direct && !self.relayed
    }

    fn fresh(&self, now: Ms) -> bool {
        self.proven.is_some_and(|at| now.saturating_sub(at) < FRESH)
    }

    fn alive(&self, now: Ms) -> bool {
        self.heard.is_some_and(|at| now.saturating_sub(at) < QUIET)
    }
}

/// SRTP or SRTCP, not DTLS (RFC 7983).
fn is_sound(packet: &[u8]) -> bool {
    packet
        .first()
        .is_some_and(|first| (128..192).contains(first))
}

#[derive(Debug)]
struct Check {
    id: Id,
    way: u32,
    at: Ms,
}

/// Way to take once proven.
#[derive(Debug, Clone, Copy)]
struct Wish {
    way: u32,
    at: Ms,
}

#[derive(Debug)]
pub(crate) struct Agent {
    random: Random,
    tie: [u8; 8],
    relays: Vec<Relay>,
    /// Our addresses, one a family.
    own: Vec<SocketAddr>,
    /// Phone's addresses beside those: hotspot, USB, VPN.
    others: Vec<SocketAddr>,
    /// No address at last look: IPv4, IPv6.
    missing: [bool; 2],
    /// We placed the call: we choose the way.
    offering: Option<bool>,
    us: Option<Login>,
    them: Option<Login>,
    theirs: Vec<Candidate>,
    engine: Option<SocketAddr>,
    /// Engine sends its own packets: its ICE is through.
    engine_up: bool,
    ways: Vec<Way>,
    next_way: u32,
    checks: Vec<Check>,
    path: Option<u32>,
    path_since: Ms,
    wish: Option<Wish>,
    held: Vec<Vec<u8>>,
    /// Search began.
    since: Option<Ms>,
    hold: Ms,
    health: Health,
    /// Last eager search because of a full queue.
    full_since: Option<Ms>,
    /// Way told of as slow.
    slow: Option<u32>,
    last_proof: Option<Ms>,
    /// Engine's sound goes out from then on; none: it had none yet.
    speaks: Option<Ms>,
    sounded: bool,
    state: State,
    out: Vec<Out>,
}

impl Agent {
    pub(crate) fn new(seed: [u8; 32]) -> Self {
        let mut random = Random::new(seed);
        let mut tie = [0; 8];
        for (to, from) in tie.iter_mut().zip(random.id()) {
            *to = from;
        }
        Self {
            random,
            tie,
            relays: Vec::new(),
            own: Vec::new(),
            others: Vec::new(),
            missing: [false; 2],
            offering: None,
            us: None,
            them: None,
            theirs: Vec::new(),
            engine: None,
            engine_up: false,
            ways: Vec::new(),
            next_way: 0,
            checks: Vec::new(),
            path: None,
            path_since: 0,
            wish: None,
            held: Vec::new(),
            since: None,
            hold: HOLD,
            health: Health::Gone,
            full_since: None,
            slow: None,
            last_proof: None,
            speaks: None,
            sounded: false,
            state: State::Checking,
            out: Vec::new(),
        }
    }

    pub(crate) fn drain(&mut self) -> Vec<Out> {
        std::mem::take(&mut self.out)
    }

    /// Relay servers core knows; known ones get their new login.
    pub(crate) fn servers(&mut self, now: Ms, servers: Vec<Server>) {
        for server in servers {
            let known = self
                .relays
                .iter_mut()
                .find(|relay| relay.server() == server.address);
            if let Some(relay) = known {
                if relay.login(server) && relay.relayed().is_none() {
                    relay.start(now, &mut self.random);
                }
            } else if self.relays.len() < RELAYS {
                self.relays.push(Relay::new(now, server, &mut self.random));
                self.spread(now);
            }
        }
    }

    /// Our address in each family that has one. Another than last: phone is on another network,
    /// all of that family is looked for anew. Way in use stays so till another is proven: a
    /// change that was none costs nothing.
    pub(crate) fn own(&mut self, now: Ms, addresses: &[SocketAddr]) -> bool {
        let mut moved = false;
        for &address in addresses {
            let four = address.is_ipv4();
            match self.own.iter_mut().find(|own| own.is_ipv4() == four) {
                Some(own) if *own == address => continue,
                Some(own) => *own = address,
                None => self.own.push(address),
            }
            moved = true;
            self.look_anew(now, four);
        }
        // Gone: no way leaves by it, until it is back. Same address then: relays know us.
        let missing = [true, false].map(|four| !addresses.iter().any(|own| own.is_ipv4() == four));
        let before = std::mem::replace(&mut self.missing, missing);
        for (place, four) in [true, false].into_iter().enumerate() {
            if missing.get(place) == Some(&true) && before.get(place) == Some(&false) {
                self.forget_ways(four);
            }
        }
        moved
    }

    /// Our address in that family, if phone has one now.
    fn here(&self, four: bool) -> Option<&SocketAddr> {
        let [no_four, no_six] = self.missing;
        let missing = if four { no_four } else { no_six };
        let own = self.own.iter().find(|own| own.is_ipv4() == four);
        own.filter(|_| !missing)
    }

    /// Ways that leave by this family are unproven again.
    fn forget_ways(&mut self, four: bool) {
        for way in &mut self.ways {
            let leaves = match way.via {
                Via::Direct => Some(way.to),
                Via::Relay(place) => self.relays.get(place).map(Relay::server),
            };
            if leaves.is_some_and(|to| to.is_ipv4() == four) {
                way.proven = None;
                way.asked = None;
                way.best = Ms::MAX;
                way.long = 0;
            }
        }
    }

    fn look_anew(&mut self, now: Ms, four: bool) {
        for relay in &mut self.relays {
            if relay.server().is_ipv4() == four {
                relay.moved(now, &mut self.random);
            }
        }
        self.forget_ways(four);
        self.checks.clear();
        self.wish = None;
        if self.since.is_some() {
            self.since = Some(now);
            self.hold = HOLD_MOVED;
            self.out.push(Out::Note("another network"));
        }
    }

    #[cfg(test)]
    pub(crate) fn goes_directly(&self) -> bool {
        let path = self.path.and_then(|path| self.by_id(path));
        path.is_some_and(Way::direct)
    }

    #[cfg(test)]
    pub(crate) fn ways(&self) -> usize {
        self.ways.len()
    }

    pub(crate) fn engine(&self) -> Option<SocketAddr> {
        self.engine
    }

    /// Every relay server has answered, or none will soon.
    pub(crate) fn settled(&self) -> bool {
        self.relays.iter().all(Relay::settled)
    }

    /// Other end can reach us from anywhere.
    pub(crate) fn relayed(&self) -> bool {
        self.relays.iter().any(|relay| relay.relayed().is_some())
    }

    /// Addresses others may reach us at too. Only offered: kernel picks the right one to answer by.
    pub(crate) fn others(&mut self, addresses: Vec<SocketAddr>) {
        self.others = addresses;
    }

    /// Our candidates, for description.
    fn lines(&self) -> Vec<String> {
        let mut known: Vec<SocketAddr> = [true, false]
            .into_iter()
            .filter_map(|four| self.here(four).copied())
            .collect();
        let mut found = Vec::new();
        found.extend(known.iter().map(|own| (*own, Kind::Host)));
        for relay in &self.relays {
            let base = self.here(relay.server().is_ipv4());
            if let (Some(mapped), Some(base)) = (relay.mapped(), base) {
                if !known.contains(&mapped) {
                    known.push(mapped);
                    found.push((mapped, Kind::Mapped(*base)));
                }
            }
        }
        let others = self.others.iter().filter(|one| !known.contains(one));
        found.extend(others.map(|one| (*one, Kind::Host)));
        for relay in &self.relays {
            if let (Some(relayed), Some(mapped)) = (relay.relayed(), relay.mapped()) {
                found.push((relayed, Kind::Relayed(mapped)));
            }
        }
        found
            .into_iter()
            .enumerate()
            .map(|(place, (address, kind))| sdp::line(place, address, kind))
            .collect()
    }

    /// Engine's description, as other end is to get it. `None`: engine is not on loopback, and
    /// will not go from any other address of its own to ours there.
    pub(crate) fn ours(&mut self, now: Ms, sdp: &str) -> Option<String> {
        let engine = sdp::candidates(sdp)
            .into_iter()
            .find(|one| one.address.is_ipv4() && one.address.ip().is_loopback())?;
        self.engine = Some(engine.address);
        self.us = Some(sdp::login(sdp)?);
        self.offering.get_or_insert(true);
        self.begin(now);
        Some(sdp::with_candidates(sdp, &self.lines()))
    }

    /// Their description, as engine is to get it: we are at `inside`.
    pub(crate) fn theirs(&mut self, now: Ms, sdp: &str, inside: SocketAddr) -> Option<String> {
        self.them = Some(sdp::login(sdp)?);
        self.offering.get_or_insert(false);
        // Relay ones first in, if there are too many.
        let (relayed, others): (Vec<_>, Vec<_>) =
            (sdp::candidates(sdp).into_iter()).partition(|one| one.relayed);
        for one in relayed.into_iter().chain(others) {
            self.add_theirs(one);
        }
        self.theirs.sort_by_key(|one| one.relayed);
        self.spread(now);
        self.begin(now);
        let inside = sdp::line(0, inside, Kind::Host);
        Some(sdp::with_candidates(sdp, &[inside]))
    }

    /// Candidate of theirs that came later.
    pub(crate) fn candidate(&mut self, now: Ms, line: &str) {
        if let Some(one) = sdp::candidate(line) {
            self.add_theirs(one);
            self.spread(now);
        }
    }

    fn add_theirs(&mut self, one: Candidate) {
        let new = !self.theirs.iter().any(|known| known.address == one.address);
        if new && self.theirs.len() < ADDRESSES && stun::usable(one.address) {
            self.theirs.push(one);
        }
    }

    /// Ways to every address of theirs: direct first, then relay to relay.
    fn spread(&mut self, now: Ms) {
        let mut wanted: Vec<(Via, Candidate)> =
            self.theirs.iter().map(|one| (Via::Direct, *one)).collect();
        for relayed in [true, false] {
            for place in 0..self.relays.len() {
                let of_kind = self.theirs.iter().filter(|one| one.relayed == relayed);
                wanted.extend(of_kind.map(|one| (Via::Relay(place), *one)));
            }
        }
        for (via, one) in wanted {
            if let Some(way) = self.find(via, one.address) {
                // Their check came before their candidate.
                way.relayed = one.relayed;
            } else if self.ways.len() < WAYS.saturating_sub(WAYS_KEPT) {
                self.add(now, via, one.address, one.relayed);
            }
        }
    }

    fn find(&mut self, via: Via, to: SocketAddr) -> Option<&mut Way> {
        self.ways
            .iter_mut()
            .find(|way| way.via == via && way.to == to)
    }

    fn by_id(&self, id: u32) -> Option<&Way> {
        self.ways.iter().find(|way| way.id == id)
    }

    fn add(&mut self, now: Ms, via: Via, to: SocketAddr, relayed: bool) -> u32 {
        let id = self.next_way;
        self.next_way = self.next_way.wrapping_add(1);
        if let Via::Relay(place) = via {
            if let Some(relay) = self.relays.get_mut(place) {
                relay.permit(now, to.ip(), &mut self.random);
            }
        }
        self.ways.push(Way {
            id,
            via,
            to,
            relayed,
            signed: false,
            proven: None,
            heard: None,
            asked: None,
            trip: 0,
            best: Ms::MAX,
            long: 0,
        });
        id
    }

    /// Way a signed check of theirs came over. Full: one that never worked goes.
    fn reached(&mut self, now: Ms, via: Via, from: SocketAddr) -> Option<u32> {
        if let Some(way) = self.find(via, from) {
            return Some(way.id);
        }
        if self.ways.len() >= WAYS {
            let worst = self
                .ways
                .iter()
                .enumerate()
                .filter(|(_, way)| !way.fresh(now) && Some(way.id) != self.path)
                .min_by_key(|(_, way)| way.heard)
                .map(|(place, _)| place)?;
            self.ways.remove(worst);
        }
        Some(self.add(now, via, from, false))
    }

    fn begin(&mut self, now: Ms) {
        if self.since.is_none() && self.us.is_some() && self.them.is_some() {
            self.since = Some(now);
        }
    }

    fn send(&mut self, via: Via, to: SocketAddr, packet: Vec<u8>) {
        match via {
            Via::Direct => self.out.push(Out::Net(to, packet)),
            Via::Relay(place) => {
                let Some(relay) = self.relays.get(place) else {
                    return;
                };
                let server = relay.server();
                if let Some(wrapped) = relay.wrap(to, &packet, &mut self.random) {
                    self.out.push(Out::Net(server, wrapped));
                }
            }
        }
    }

    fn send_over(&mut self, way: u32, packet: Vec<u8>) {
        if let Some((via, to)) = self.by_id(way).map(|way| (way.via, way.to)) {
            self.send(via, to, packet);
        }
    }

    /// Packet to our inside port; any program on the phone can send there.
    pub(crate) fn engine_sent(&mut self, now: Ms, from: SocketAddr, packet: &[u8]) {
        if self.engine != Some(from) {
            return;
        }
        if stun::is_stun(packet) {
            self.answer_engine(packet);
            return;
        }
        self.engine_up = true;
        if is_sound(packet)
            && now
                < *self
                    .speaks
                    .get_or_insert_with(|| now.saturating_add(SHAKING))
        {
            return;
        }
        let allowed = self
            .last_proof
            .is_some_and(|at| now.saturating_sub(at) < CONSENT);
        match self.path {
            Some(path) => {
                if allowed {
                    self.send_over(path, packet.to_vec());
                }
            }
            // DTLS only: sound that waited is of no use.
            None if packet.first().is_some_and(|first| (20..64).contains(first)) => {
                if self.held.len() >= HELD {
                    self.held.remove(0);
                }
                self.held.push(packet.to_vec());
            }
            None => {}
        }
    }

    /// Engine's ICE: every check is right. Theirs to choose if they placed the call, so we do.
    fn answer_engine(&mut self, packet: &[u8]) {
        let (Some(us), Some(them), Some(engine)) = (&self.us, &self.them, self.engine) else {
            return;
        };
        let Some(asked) = Message::parse(packet).filter(|asked| asked.kind == stun::BINDING) else {
            return;
        };
        let answer = Builder::new(stun::BINDING_OK, asked.id)
            .with_address(stun::MAPPED, engine)
            .signed(them.password.as_bytes())
            .checked();
        self.out.push(Out::Engine(answer));
        if self.offering == Some(false) && !self.engine_up {
            let check = Builder::new(stun::BINDING, self.random.id())
                .with(
                    stun::USERNAME,
                    format!("{}:{}", us.name, them.name).as_bytes(),
                )
                .with(stun::CONTROLLING, &self.tie)
                .with(stun::PRIORITY, &1_862_270_975_u32.to_be_bytes())
                .with(stun::USE_CANDIDATE, &[])
                .signed(us.password.as_bytes())
                .checked();
            self.out.push(Out::Engine(check));
        }
    }

    /// Packet from network.
    pub(crate) fn net_sent(&mut self, now: Ms, from: SocketAddr, packet: &[u8]) {
        let place = self.relays.iter().position(|relay| relay.server() == from);
        let Some(place) = place else {
            self.inbound(now, Via::Direct, from, packet);
            return;
        };
        let Some(relay) = self.relays.get_mut(place) else {
            return;
        };
        if let Some((peer, inner)) = relay.take(now, packet, &mut self.random) {
            self.inbound(now, Via::Relay(place), peer, inner);
        }
    }

    fn inbound(&mut self, now: Ms, via: Via, from: SocketAddr, packet: &[u8]) {
        if !stun::is_stun(packet) {
            self.sound(now, via, from, packet);
        } else if let Some(message) = Message::parse(packet) {
            if message.kind == stun::BINDING {
                self.asked(now, via, from, &message);
            } else if message.is_ok(stun::BINDING) {
                self.answered(now, via, from, &message);
            }
        }
    }

    /// Their DTLS or SRTP: to engine, if they signed from there.
    fn sound(&mut self, now: Ms, via: Via, from: SocketAddr, packet: &[u8]) {
        let Some(way) = self.find(via, from).filter(|way| way.signed) else {
            return;
        };
        way.heard = Some(now);
        let id = way.id;
        // Sign of life too: answers get lost in a full queue ahead of them.
        if self.path == Some(id) && self.last_proof.is_some() {
            self.last_proof = Some(now);
        }
        if is_sound(packet) {
            self.sounded = true;
        }
        // Or DTLS application data: their data channels.
        if self.sounded || packet.first() == Some(&23) {
            self.speaks = Some(0);
        }
        let left = self
            .path
            .and_then(|path| self.by_id(path))
            .map_or(true, |path| {
                !path.heard.is_some_and(|at| now.saturating_sub(at) <= LEFT)
            });
        if self.path != Some(id) && (self.offering == Some(false) || left) {
            self.want(now, id);
        }
        if self.engine.is_some() {
            self.out.push(Out::Engine(packet.to_vec()));
        }
    }

    /// Their check.
    fn asked(&mut self, now: Ms, via: Via, from: SocketAddr, message: &Message<'_>) {
        let Some(us) = &self.us else { return };
        let for_us = message
            .text(stun::USERNAME)
            .and_then(|user| user.strip_prefix(us.name.as_str()))
            .is_some_and(|rest| rest.starts_with(':'));
        if !for_us || !message.proves(us.password.as_bytes()) {
            return;
        }
        let answer = Builder::new(stun::BINDING_OK, message.id)
            .with_address(stun::MAPPED, from)
            .signed(us.password.as_bytes())
            .checked();
        let Some(id) = self.reached(now, via, from) else {
            return;
        };
        let unproven = self.find(via, from).is_some_and(|way| {
            way.signed = true;
            way.heard = Some(now);
            way.proven.is_none()
        });
        // Answered now, they would begin DTLS with an engine that can't yet: each try of theirs
        // waits twice as long. Engines, too, wait for the description.
        if self.them.is_none() {
            return;
        }
        self.send(via, from, answer);
        if self.offering == Some(false) && message.get(stun::USE_CANDIDATE).is_some() {
            self.want(now, id);
        } else if unproven {
            self.check_soon(now, id);
        }
    }

    /// Answer to a check of ours: that way works, both directions.
    fn answered(&mut self, now: Ms, via: Via, from: SocketAddr, message: &Message<'_>) {
        let Some(them) = &self.them else { return };
        let Some(place) = self.checks.iter().position(|check| check.id == message.id) else {
            return;
        };
        let Some(check) = self.checks.get(place) else {
            return;
        };
        let (id, at) = (check.way, check.at);
        // From address asked, and theirs.
        if self.by_id(id).map(|way| (way.via, way.to)) != Some((via, from))
            || !message.proves(them.password.as_bytes())
        {
            return;
        }
        self.checks.remove(place);
        self.last_proof = Some(now);
        if let Some(way) = self.find(via, from) {
            way.signed = true;
            way.heard = Some(now);
            way.proven = Some(now);
            way.trip = now.saturating_sub(at);
            // Forgets, 1 ms an answer: longer route is no trouble for ever.
            way.best = way.best.saturating_add(1).min(way.trip);
            way.long = if way.trip >= way.best.saturating_add(LONGER) {
                way.long.saturating_add(1)
            } else {
                0
            };
        }
        if let Some(wish) = self.wish.filter(|wish| wish.way == id) {
            self.wish = None;
            if now.saturating_sub(wish.at) < 3_000 && self.path != Some(id) {
                self.choose(now, id, "their way");
                return;
            }
        }
        self.pick(now);
    }

    /// They go by this way: so do we, once it is proven.
    fn want(&mut self, now: Ms, id: u32) {
        if self.path == Some(id) {
            return;
        }
        if self.by_id(id).is_some_and(|way| way.fresh(now)) {
            self.choose(now, id, "their way");
        } else {
            self.wish = Some(Wish { way: id, at: now });
            self.check_soon(now, id);
        }
    }

    /// Check now, unless one just went.
    fn check_soon(&mut self, now: Ms, id: u32) {
        let just = self
            .by_id(id)
            .and_then(|way| way.asked)
            .is_some_and(|at| now.saturating_sub(at) <= 50);
        if !just {
            self.check(now, id);
        }
    }

    fn check(&mut self, now: Ms, id: u32) {
        let (Some(us), Some(them), Some(offering)) = (&self.us, &self.them, self.offering) else {
            return;
        };
        let transaction = self.random.id();
        let Some(way) = self.ways.iter_mut().find(|way| way.id == id) else {
            return;
        };
        way.asked = Some(now);
        let (via, to) = (way.via, way.to);
        let priority: u32 = if via == Via::Direct {
            1_862_270_975
        } else {
            16_777_215
        };
        let role = if offering {
            stun::CONTROLLING
        } else {
            stun::CONTROLLED
        };
        let mut check = Builder::new(stun::BINDING, transaction)
            .with(
                stun::USERNAME,
                format!("{}:{}", them.name, us.name).as_bytes(),
            )
            .with(role, &self.tie)
            .with(stun::PRIORITY, &priority.to_be_bytes());
        if offering && self.path == Some(id) {
            check = check.with(stun::USE_CANDIDATE, &[]);
        }
        let check = check.signed(them.password.as_bytes()).checked();
        self.checks.push(Check {
            id: transaction,
            way: id,
            at: now,
        });
        self.send(via, to, check);
    }

    /// Way in use works both ways.
    fn health(&self, now: Ms) -> Health {
        let path = self.path.and_then(|path| self.by_id(path));
        match path.filter(|way| way.alive(now)) {
            Some(way) if way.fresh(now) => Health::Well,
            // None: proof is from before our last move.
            Some(way) if way.proven.is_some() => Health::Full,
            _ => Health::Gone,
        }
    }

    /// Take a way if there is none, or a direct one in place of a relay.
    fn pick(&mut self, now: Ms) {
        let Some(since) = self.since else { return };
        if self.health(now) == Health::Well {
            let relayed = self
                .path
                .and_then(|path| self.by_id(path))
                .is_some_and(|way| !way.direct());
            if relayed && self.offering == Some(true) {
                // Proof from before last switch would flip to and fro.
                let better = self
                    .ways
                    .iter()
                    .find(|way| {
                        way.direct()
                            && way.fresh(now)
                            && way.proven.is_some_and(|at| at > self.path_since)
                    })
                    .map(|way| way.id);
                if let Some(better) = better {
                    self.choose(now, better, "direct way after all");
                }
            }
            return;
        }
        // Theirs to choose, and they stay.
        if self.offering == Some(false) && self.health(now) == Health::Full {
            return;
        }
        let open = || {
            self.ways
                .iter()
                .filter(|way| Some(way.id) != self.path && way.fresh(now) && way.alive(now))
        };
        let direct = open().find(|way| way.direct()).map(|way| way.id);
        let quickest = open().min_by_key(|way| way.trip).map(|way| way.id);
        let held_back = now.saturating_sub(since) < self.hold;
        if let Some(direct) = direct {
            self.choose(now, direct, "direct way");
        } else if let Some(quickest) = quickest.filter(|_| !held_back) {
            self.choose(now, quickest, "way over a relay");
        }
    }

    fn choose(&mut self, now: Ms, id: u32, note: &'static str) {
        self.path = Some(id);
        self.path_since = now;
        self.out.push(Out::Note(note));
        if self.offering == Some(true) {
            self.check(now, id);
        }
        for packet in std::mem::take(&mut self.held) {
            self.send_over(id, packet);
        }
    }

    /// Every 50 ms.
    pub(crate) fn tick(&mut self, now: Ms) {
        for relay in &mut self.relays {
            let server = relay.server();
            for packet in relay.tick(now, &mut self.random) {
                self.out.push(Out::Net(server, packet));
            }
        }
        if self.since.is_none() || self.state == State::Failed {
            return;
        }
        let health = self.health(now);
        let lately = |since| now.saturating_sub(since) < EAGER_AGAIN;
        let worse = match health {
            Health::Well => false,
            Health::Full => self.health == Health::Well && !self.full_since.is_some_and(lately),
            Health::Gone => self.health != Health::Gone,
        };
        if worse {
            self.since = Some(now);
            self.full_since = (health == Health::Full).then_some(now);
        }
        self.health = health;
        if health != Health::Well {
            for relay in &mut self.relays {
                relay.probe(now, &mut self.random);
            }
        }
        self.pick(now);
        self.ask_ways(now);
        self.tell(now);
    }

    fn ask_ways(&mut self, now: Ms) {
        self.checks
            .retain(|check| now.saturating_sub(check.at) < FRESH);
        let searched = now.saturating_sub(self.since.unwrap_or(now));
        let relayed = self
            .path
            .and_then(|path| self.by_id(path))
            .is_some_and(|way| !way.direct());
        let mut due: Vec<(bool, Option<Ms>, u32)> = self
            .ways
            .iter()
            .filter(|way| {
                let pause = if self.health != Health::Well {
                    Some(if searched < EAGER_FOR {
                        EAGER
                    } else if self.health == Health::Full && Some(way.id) != self.path {
                        SELDOM
                    } else {
                        PATIENT
                    })
                } else if Some(way.id) == self.path {
                    // Lossy: proof is to be had before it is too old.
                    let late = way.proven.is_some_and(|at| now.saturating_sub(at) >= LATE);
                    Some(if late { EAGER } else { PATIENT })
                } else if way.direct() && relayed && searched < BETTER_FOR {
                    Some(HOLD)
                } else if way.relayed && way.via != Via::Direct {
                    Some(RELAYS_MEET)
                } else {
                    None
                };
                let sendable = match way.via {
                    Via::Direct => self.here(way.to.is_ipv4()).is_some(),
                    Via::Relay(place) => self
                        .relays
                        .get(place)
                        .and_then(Relay::relayed)
                        .is_some_and(|own| own.is_ipv4() == way.to.is_ipv4()),
                };
                let waited = |pause| way.asked.map_or(true, |at| now.saturating_sub(at) >= pause);
                sendable && pause.is_some_and(waited)
            })
            .map(|way| (Some(way.id) != self.path, way.asked, way.id))
            .collect();
        due.sort_unstable();
        for (_, _, id) in due.into_iter().take(CHECKS) {
            self.check(now, id);
        }
    }

    fn tell(&mut self, now: Ms) {
        let alive = self
            .path
            .and_then(|path| self.by_id(path))
            .is_some_and(|way| way.alive(now));
        let state = match self.last_proof {
            Some(at) if now.saturating_sub(at) >= CONSENT => State::Failed,
            _ if alive && self.sounded => State::Connected,
            _ if self.state == State::Checking => State::Checking,
            _ => State::Disconnected,
        };
        if state != self.state {
            self.state = state;
            self.out.push(Out::State(state));
        }
        let path = self.path.and_then(|path| self.by_id(path));
        let slow = path.filter(|way| {
            let old = way.proven.map_or(0, |at| now.saturating_sub(at));
            way.long >= LONG || (old >= UNANSWERED && way.alive(now))
        });
        let slow = slow.map(|way| way.id);
        if slow.is_some() != self.slow.is_some() {
            self.slow = slow;
            self.out.push(Out::Slow(slow.is_some()));
        }
    }

    /// Call over.
    pub(crate) fn close(&mut self, now: Ms) {
        for relay in &mut self.relays {
            let server = relay.server();
            if let Some(packet) = relay.close(now, &mut self.random) {
                self.out.push(Out::Net(server, packet));
            }
        }
    }
}

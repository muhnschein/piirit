//! Whole calls in a made-up network: two ends with an engine each, home routers, a relay server,
//! and a clock that only tests move.

#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::net::{IpAddr, SocketAddr};

use crate::agent::{Agent, Out, State};
use crate::sdp;
use crate::stun::{self, Builder, Message};
use crate::turn::Server;
use crate::Ms;

const RELAY: &str = "203.0.113.1:3478";
const RELAY_SIX: &str = "[2001:db8:f::1]:3478";

fn at(text: &str) -> SocketAddr {
    text.parse().unwrap()
}

/// Router: one outside address, lets in only who was sent to. `strict`: new port a target.
#[derive(Default)]
struct Router {
    strict: bool,
    ports: HashMap<(SocketAddr, Option<SocketAddr>), SocketAddr>,
    sent_to: BTreeSet<(SocketAddr, SocketAddr)>,
}

/// An end's network: its address there, router's outside address (`None`: no router).
#[derive(Clone)]
struct Network {
    own: SocketAddr,
    outside: Option<IpAddr>,
}

struct Allocation {
    at: SocketAddr,
    permits: HashMap<IpAddr, Ms>,
    /// Given back: gone a second later, as in coturn.
    ends: Ms,
}

struct End {
    agent: Agent,
    offers: bool,
    networks: Vec<Network>,
    /// Old network still up, packets to it arrive.
    lingering: Vec<Network>,
    login: (String, String),
    engine: SocketAddr,
    /// Engine's ICE answered, and chosen for it if it did not place the call.
    up: bool,
    talked: Ms,
    /// When sound came in.
    heard: Vec<Ms>,
    states: Vec<(Ms, State)>,
    notes: Vec<(Ms, &'static str)>,
    slows: Vec<(Ms, bool)>,
    /// DTLS that came.
    flights: usize,
    sent: u64,
    checks: u64,
    checks_to_relays: u64,
}

#[allow(clippy::struct_excessive_bools)]
struct World {
    now: Ms,
    ends: [End; 2],
    routers: HashMap<IpAddr, Router>,
    allocations: BTreeMap<SocketAddr, Allocation>,
    next_port: u16,
    wire: Vec<(Ms, SocketAddr, SocketAddr, Vec<u8>)>,
    trip: Ms,
    /// Of 100.
    loss: u64,
    dice: u64,
    /// Nothing gets through.
    cut: bool,
    strict: bool,
    relay_up: bool,
    /// From one address to another: longer on the way, `Ms::MAX` never there.
    slow: HashMap<(IpAddr, IpAddr), Ms>,
    /// Engines have nothing to say.
    mute: bool,
    /// This end gets no answers, sound it does.
    unanswered: Option<usize>,
}

fn network(own: &str, outside: &str) -> Network {
    Network {
        own: at(own),
        outside: outside.parse().ok(),
    }
}

impl World {
    fn new(seed: u64) -> Self {
        let end = |offers: bool, own: Network| {
            let mut bytes = [u8::from(offers); 32];
            bytes[..8].copy_from_slice(&seed.to_be_bytes());
            let name = if offers { "offerer" } else { "answerer" };
            End {
                agent: Agent::new(bytes),
                offers,
                networks: vec![own],
                lingering: Vec::new(),
                login: (name.to_owned(), format!("password-of-{name}")),
                engine: at(if offers {
                    "127.0.0.1:7001"
                } else {
                    "127.0.0.1:7002"
                }),
                up: false,
                talked: 0,
                heard: Vec::new(),
                states: Vec::new(),
                notes: Vec::new(),
                slows: Vec::new(),
                flights: 0,
                sent: 0,
                checks: 0,
                checks_to_relays: 0,
            }
        };
        let mut world = Self {
            now: 0,
            ends: [
                end(true, network("192.168.1.2:4001", "198.51.100.1")),
                end(false, network("192.168.2.2:4002", "198.51.100.2")),
            ],
            routers: HashMap::new(),
            allocations: BTreeMap::new(),
            next_port: 20_000,
            wire: Vec::new(),
            trip: 20,
            loss: 0,
            dice: seed.wrapping_mul(2).wrapping_add(1),
            cut: false,
            strict: false,
            relay_up: true,
            slow: HashMap::new(),
            mute: false,
            unanswered: None,
        };
        world.look();
        world
    }

    fn with_servers(mut self, addresses: &[&str]) -> Self {
        for end in &mut self.ends {
            let servers = addresses
                .iter()
                .map(|address| Server {
                    address: at(address),
                    user: "u".to_owned(),
                    password: "p".to_owned(),
                })
                .collect();
            end.agent.servers(self.now, servers);
        }
        self
    }

    fn look(&mut self) {
        for end in &mut self.ends {
            let own: Vec<SocketAddr> = end.networks.iter().map(|one| one.own).collect();
            end.agent.own(self.now, &own);
        }
    }

    fn roll(&mut self) -> u64 {
        // xorshift64
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 7;
        self.dice ^= self.dice << 17;
        self.dice % 100
    }

    fn describe(&self, end: usize) -> String {
        let end = &self.ends[end];
        format!(
            "v=0\r\na=ice-ufrag:{}\r\na=ice-pwd:{}\r\nm=audio 9 X 1\r\na=candidate:0 1 UDP 1 {} {} typ host\r\n",
            end.login.0,
            end.login.1,
            end.engine.ip(),
            end.engine.port()
        )
    }

    /// Offer out once addresses are there; answer comes `later`.
    fn connect(&mut self, later: Ms) {
        self.run(400);
        while !self
            .ends
            .iter()
            .all(|end| end.agent.relayed() || end.agent.settled())
        {
            self.run(100);
        }
        let inside = at("127.0.0.1:9000");
        let offer = self.describe(0);
        let offer = self.ends[0].agent.ours(self.now, &offer).unwrap();
        self.ends[1].agent.theirs(self.now, &offer, inside).unwrap();
        let answer = self.describe(1);
        let answer = self.ends[1].agent.ours(self.now, &answer).unwrap();
        self.run(later);
        self.ends[0]
            .agent
            .theirs(self.now, &answer, inside)
            .unwrap();
    }

    fn called() -> Self {
        let mut world = Self::new(7).with_servers(&[RELAY]);
        world.connect(100);
        world.run(3_000);
        world
    }

    fn run(&mut self, time: Ms) {
        let until = self.now + time;
        while self.now < until {
            self.now += 10;
            self.deliver();
            for place in 0..2 {
                if self.now % 50 == 0 {
                    self.ends[place].agent.tick(self.now);
                }
                if self.now % 20 == 0 {
                    self.engine(place);
                }
                self.carry(place);
            }
        }
    }

    /// Engine's side: its checks till answered, then sound 50 times a second.
    fn engine(&mut self, place: usize) {
        let now = self.now;
        let other = self.ends[1 - place].login.clone();
        let end = &mut self.ends[place];
        if end.up && self.mute {
            return;
        }
        let packet = if end.up {
            end.talked += 1;
            // Data channel now and then.
            vec![if end.talked % 10 == 1 { 23 } else { 128 }, 111, 1, 2, 3]
        } else {
            Builder::new(stun::BINDING, [9; 12])
                .with(
                    stun::USERNAME,
                    format!("{}:{}", other.0, end.login.0).as_bytes(),
                )
                .signed(other.1.as_bytes())
                .checked()
        };
        end.agent.engine_sent(now, end.engine, &packet);
    }

    fn carry(&mut self, place: usize) {
        let now = self.now;
        for out in self.ends[place].agent.drain() {
            match out {
                Out::Net(to, packet) => {
                    let passed = Message::parse(&packet).is_some_and(|one| one.id == [9; 12]);
                    assert!(!passed, "engine's own check went out");
                    self.ends[place].sent += 1;
                    let inner = |packet: &[u8]| {
                        let one = Message::parse(packet)?;
                        match one.get(stun::PAYLOAD) {
                            Some(inner) => Message::parse(inner).map(|one| one.kind),
                            None => Some(one.kind),
                        }
                    };
                    let kind = inner(&packet);
                    if kind == Some(stun::BINDING_OK) && self.unanswered == Some(1 - place) {
                        continue;
                    }
                    let end = &mut self.ends[place];
                    end.checks += u64::from(kind == Some(stun::BINDING));
                    if let Some(own) = end
                        .networks
                        .iter()
                        .find(|one| one.own.is_ipv4() == to.is_ipv4())
                    {
                        let own = own.clone();
                        self.leave(&own, to, packet);
                    }
                }
                Out::Engine(packet) => self.engine_gets(place, &packet),
                Out::State(state) => self.ends[place].states.push((now, state)),
                Out::Slow(slow) => self.ends[place].slows.push((now, slow)),
                Out::Note(note) => self.ends[place].notes.push((now, note)),
            }
        }
    }

    fn engine_gets(&mut self, place: usize, packet: &[u8]) {
        let theirs = self.ends[1 - place].login.1.clone();
        let now = self.now;
        let end = &mut self.ends[place];
        match Message::parse(packet) {
            None if packet[0] == 22 => end.flights += 1,
            None => end.heard.push(now),
            Some(message) if message.is_ok(stun::BINDING) => {
                assert!(message.proves(theirs.as_bytes()));
                end.up |= end.offers;
            }
            Some(message) => {
                assert!(!end.offers && message.proves(end.login.1.as_bytes()));
                end.up |= message.get(stun::USE_CANDIDATE).is_some();
            }
        }
    }

    /// Out through the router.
    fn leave(&mut self, network: &Network, to: SocketAddr, packet: Vec<u8>) {
        let mut from = network.own;
        if let Some(outside) = network.outside {
            let router = self.routers.entry(outside).or_default();
            router.strict = self.strict;
            let key = (network.own, router.strict.then_some(to));
            let port = &mut self.next_port;
            from = *router.ports.entry(key).or_insert_with(|| {
                *port += 1;
                SocketAddr::new(outside, *port)
            });
            router.sent_to.insert((from, to));
        }
        self.post(from, to, packet);
    }

    fn post(&mut self, from: SocketAddr, to: SocketAddr, packet: Vec<u8>) {
        let lost = self.roll() < self.loss;
        let extra = self.slow.get(&(from.ip(), to.ip())).copied().unwrap_or(0);
        if !self.cut && !lost && extra < Ms::MAX {
            let there = self.now + self.trip + extra;
            self.wire.push((there, from, to, packet));
        }
    }

    fn deliver(&mut self) {
        let now = self.now;
        let (come, later) = std::mem::take(&mut self.wire)
            .into_iter()
            .partition(|(at, ..)| *at <= now);
        self.wire = later;
        for (_, from, to, packet) in come {
            self.arrive(from, to, &packet);
        }
    }

    fn arrive(&mut self, from: SocketAddr, to: SocketAddr, packet: &[u8]) {
        if to == at(RELAY) || to == at(RELAY_SIX) {
            if self.relay_up {
                self.serve(from, to, packet);
            }
            return;
        }
        let allocation = self.allocations.iter().find(|(_, one)| one.at == to);
        if let Some((client, one)) = allocation {
            let let_in = one
                .permits
                .get(&from.ip())
                .is_some_and(|until| *until > self.now);
            if let_in {
                let client = *client;
                let data = Builder::new(stun::DATA, [0; 12])
                    .with_address(stun::PEER, from)
                    .with(stun::PAYLOAD, packet)
                    .done();
                let server = at(if client.is_ipv4() { RELAY } else { RELAY_SIX });
                self.post(server, client, data);
            }
            return;
        }
        // Inside the router.
        let mut inner = to;
        if let Some(router) = self.routers.get(&to.ip()) {
            let known = router.ports.iter().find(|(_, outside)| **outside == to);
            match known {
                Some(((own, _), _)) if router.sent_to.contains(&(to, from)) => inner = *own,
                _ => return,
            }
        }
        for place in 0..2 {
            let end = &mut self.ends[place];
            let here = end
                .networks
                .iter()
                .chain(&end.lingering)
                // Address behind a router is no address outside, nor is router's former one.
                .any(|one| one.own == inner && one.outside == (inner != to).then(|| to.ip()));
            if here {
                end.agent.net_sent(self.now, from, packet);
                self.carry(place);
            }
        }
    }

    /// Relay server, as coturn.
    fn serve(&mut self, from: SocketAddr, server: SocketAddr, packet: &[u8]) {
        let message = Message::parse(packet).unwrap();
        if message.kind == stun::SEND {
            let (peer, data) = (
                message.address(stun::PEER).unwrap(),
                message.get(stun::PAYLOAD).unwrap(),
            );
            if let Some(one) = self.allocations.get(&from) {
                if one
                    .permits
                    .get(&peer.ip())
                    .is_some_and(|until| *until > self.now)
                {
                    let (out, data) = (one.at, data.to_vec());
                    if Message::parse(&data).is_some()
                        && self.allocations.values().any(|one| one.at == peer)
                    {
                        let place = self.ends.iter().position(|end| {
                            end.networks
                                .iter()
                                .any(|one| one.outside == Some(from.ip()) || one.own == from)
                        });
                        if let Some(place) = place {
                            self.ends[place].checks_to_relays += 1;
                        }
                    }
                    self.post(out, peer, data);
                }
            }
            return;
        }
        let now = self.now;
        self.allocations.retain(|_, one| one.ends > now);
        let ok = Builder::new(message.kind | 0x100, message.id).with_address(stun::MAPPED, from);
        if message.kind == stun::BINDING {
            self.post(server, from, ok.done());
            return;
        }
        let key = {
            use md5::{Digest, Md5};
            Md5::digest(b"u:r:p")
        };
        let refuse = |class: u8, number: u8| {
            Builder::new(message.kind | 0x110, message.id)
                .with(stun::ERROR, &[0, 0, class, number])
                .with(stun::REALM, b"r")
                .with(stun::NONCE, b"n")
                .done()
        };
        let answer = if !message.proves(&key) {
            refuse(4, 1)
        } else if message.kind == stun::ALLOCATE {
            if self.allocations.contains_key(&from) {
                refuse(4, 37)
            } else if server.is_ipv6() && message.get(stun::FAMILY) != Some(&[2, 0, 0, 0]) {
                // IPv4 is meant then, and there is none.
                refuse(5, 8)
            } else {
                self.next_port += 1;
                let own = SocketAddr::new(server.ip(), self.next_port);
                let one = Allocation {
                    at: own,
                    permits: HashMap::new(),
                    ends: Ms::MAX,
                };
                self.allocations.insert(from, one);
                ok.with_address(stun::RELAYED, own).signed(&key).done()
            }
        } else if let Some(one) = self.allocations.get_mut(&from) {
            if message.kind == stun::PERMIT {
                let ip = message.address(stun::PEER).unwrap().ip();
                one.permits.insert(ip, self.now + 300_000);
            } else if message.number(stun::LIFETIME) == Some(0) {
                one.ends = self.now + 1_000;
            }
            ok.signed(&key).done()
        } else {
            refuse(4, 37)
        };
        self.post(server, from, answer);
    }

    /// An end comes to another network.
    fn moves(&mut self, end: usize, to: Network) {
        self.ends[end].networks = vec![to];
        self.look();
    }

    /// Longest silence at an end since `from`.
    fn silence(&self, end: usize, from: Ms) -> Ms {
        let mut last = from;
        let mut longest = 0;
        for &heard in self.ends[end].heard.iter().filter(|at| **at >= from) {
            longest = longest.max(heard - last);
            last = heard;
        }
        longest.max(self.now - last)
    }

    fn state(&self, end: usize) -> Option<State> {
        self.ends[end].states.last().map(|(_, state)| *state)
    }

    fn direct(&self, end: usize) -> bool {
        self.ends[end].agent.goes_directly()
    }

    #[track_caller]
    fn both_talk(&mut self) {
        let from = self.now;
        self.run(1_000);
        for end in 0..2 {
            assert_eq!(self.state(end), Some(State::Connected), "{end}");
            assert!(self.silence(end, from) < 200, "{end}");
        }
    }
}

fn elsewhere() -> Network {
    network("10.64.0.2:4001", "198.51.100.3")
}

#[test]
fn call_connects_directly_though_a_relay_is_there() {
    let mut world = World::called();
    world.both_talk();
    for end in 0..2 {
        assert_eq!(
            world.ends[end].notes.len(),
            1,
            "{:?}",
            world.ends[end].notes
        );
        assert!(world.direct(end));
        assert!(world.ends[end].states[0].0 < 1_000);
    }
}

#[test]
fn call_without_any_server_connects_where_no_router_is() {
    let mut world = World::new(1);
    world.ends[0].networks = vec![network("192.168.7.1:1", "")];
    world.ends[1].networks = vec![network("192.168.7.2:2", "")];
    world.look();
    world.connect(0);
    world.run(1_000);
    world.both_talk();
}

#[test]
fn strict_routers_leave_the_relay() {
    let mut world = World::new(2).with_servers(&[RELAY]);
    world.strict = true;
    world.connect(100);
    world.run(3_000);
    world.both_talk();
    assert!(!world.direct(0));
}

#[test]
fn another_network_is_a_short_pause() {
    for end in 0..2 {
        for strict in [false, true] {
            let mut world = World::new(3).with_servers(&[RELAY]);
            world.strict = strict;
            world.connect(100);
            world.run(5_000);
            let from = world.now;
            world.moves(end, elsewhere());
            world.run(5_000);
            for hears in 0..2 {
                assert!(world.silence(hears, from) < 1_500, "{end} {strict} {hears}");
            }
            world.both_talk();
        }
    }
}

#[test]
fn both_moving_at_once_end_the_call() {
    // Known limit: neither learns other's new addresses. No harm but the end.
    let mut world = World::called();
    world.ends[1].networks = vec![network("10.65.0.2:4002", "198.51.100.4")];
    world.moves(0, elsewhere());
    world.run(40_000);
    for end in 0..2 {
        assert_eq!(world.state(end), Some(State::Failed));
        let sent = world.ends[end].sent;
        world.run(10_000);
        // Relay server's port alone is kept open.
        assert!(world.ends[end].sent - sent < 4);
    }
}

#[test]
fn network_changed_and_back() {
    let mut world = World::called();
    let home = world.ends[0].networks[0].clone();
    for to in [elsewhere(), home] {
        let from = world.now;
        world.moves(0, to);
        world.run(6_000);
        assert!(world.silence(0, from) < 1_500 && world.silence(1, from) < 1_500);
        world.both_talk();
    }
}

/// Ends' outside addresses.
const HOME: [&str; 2] = ["198.51.100.1", "198.51.100.2"];

impl World {
    /// Other end has no router: answers at once to a new address of ours. Behind a router it is
    /// out of reach for that, till we are back.
    fn with_open_peer(seed: u64) -> Self {
        let mut world = Self::new(seed).with_servers(&[RELAY]);
        world.ends[1].networks = vec![network("198.51.100.2:4002", "")];
        world.look();
        world
    }

    fn slow(&mut self, from: &str, to: &str, extra: Ms) {
        self.slow
            .insert((from.parse().unwrap(), to.parse().unwrap()), extra);
    }

    fn ways_since(&self, end: usize, from: Ms) -> Vec<&'static str> {
        let notes = self.ends[end].notes.iter();
        notes
            .filter(|(at, _)| *at >= from)
            .map(|(_, note)| *note)
            .collect()
    }
}

#[test]
fn direct_way_gets_a_head_start() {
    let mut world = World::with_open_peer(12);
    world.slow(HOME[0], HOME[1], 150);
    world.slow("198.51.100.3", HOME[1], 50);
    world.connect(100);
    world.run(3_000);
    let relayed = |world: &World, from| {
        (0..2).any(|end| world.ways_since(end, from).contains(&"way over a relay"))
    };
    assert!(!relayed(&world, 0) && world.direct(0));
    // Same after a long gap, on another network.
    world.cut = true;
    world.run(12_000);
    world.cut = false;
    let from = world.now;
    world.slow("198.51.100.3", HOME[1], 100);
    world.moves(0, elsewhere());
    world.run(3_000);
    assert!(!relayed(&world, from) && world.direct(0));
}

#[test]
fn ways_are_asked_eagerly_again_on_another_network() {
    let mut world = World::with_open_peer(12);
    world.connect(100);
    world.run(3_000);
    world.cut = true;
    world.run(12_000);
    world.moves(0, elsewhere());
    // Up a moment later: first questions are lost.
    world.run(300);
    world.cut = false;
    let from = world.now;
    world.run(3_000);
    for end in 0..2 {
        let silence = world.silence(end, from);
        assert!(silence < 500, "{end} {silence}");
    }
}

#[test]
fn direct_way_that_opens_late_is_taken() {
    let mut world = World::new(13).with_servers(&[RELAY]);
    world.slow(HOME[0], HOME[1], Ms::MAX);
    world.connect(100);
    world.run(3_000);
    world.both_talk();
    assert!(!world.direct(0));
    world.slow.clear();
    world.run(2_000);
    assert!(world.direct(0) && world.direct(1));
}

#[test]
fn direct_way_is_looked_for_after_a_gap_and_a_move() {
    let mut world = World::with_open_peer(18);
    world.connect(100);
    world.run(2_000);
    world.cut = true;
    world.run(20_000);
    world.cut = false;
    // Relay is quicker.
    world.slow("198.51.100.3", HOME[1], 300);
    world.moves(0, elsewhere());
    world.run(5_000);
    assert!(world.direct(0) && world.direct(1));
}

#[test]
fn relay_is_taken_sooner_after_a_move_than_at_first() {
    let mut world = World::new(3).with_servers(&[RELAY]);
    world.strict = true;
    world.connect(100);
    // Relay was asked a moment ago (`AWAKE`): is asked at once all the same.
    world.run(15_100);
    let from = world.now;
    world.moves(0, elsewhere());
    world.run(3_000);
    let silence = world.silence(0, from);
    assert!(silence < 500, "{silence}");
}

#[test]
fn way_open_in_one_direction_is_not_used() {
    for end in 0..2 {
        // From the start.
        let mut world = World::new(14).with_servers(&[RELAY]);
        world.slow(HOME[end], HOME[1 - end], Ms::MAX);
        world.connect(100);
        world.run(3_000);
        world.both_talk();
        assert!(!world.direct(0) && !world.direct(1));
        for end in 0..2 {
            assert!(!world.ways_since(end, 0).contains(&"direct way"));
        }
        // Later.
        let mut world = World::called();
        let from = world.now;
        world.slow(HOME[end], HOME[1 - end], Ms::MAX);
        world.run(10_000);
        assert!(world.silence(1 - end, from) < 7_000);
        world.both_talk();
        assert!(!world.direct(0) && !world.direct(1));
    }
}

#[test]
fn sound_alone_does_not_keep_a_way() {
    // They hear nothing of us and go on all the same.
    let mut world = World::called();
    let end = &mut world.ends[0];
    end.agent.drain();
    let from = at("198.51.100.2:20002");
    let mut wrapped = 0;
    for step in 0..120 {
        let now = world.now + step * 50;
        end.agent.net_sent(now, from, &[128, 111, 1]);
        end.agent.tick(now);
        let relayed = end.agent.drain().into_iter().filter(|out| match out {
            Out::Engine(_) | Out::State(_) | Out::Slow(_) | Out::Note(_) => false,
            Out::Net(_, packet) => Message::parse(packet).is_some_and(|one| one.kind == stun::SEND),
        });
        let asked = relayed.count();
        if step == 0 {
            assert_eq!(asked, 0);
        }
        wrapped += asked;
    }
    assert!(wrapped > 4, "no other way was looked for: {wrapped}");
}

#[test]
fn way_lost_is_left_once() {
    let mut world = World::called();
    let from = world.now;
    world.slow(HOME[0], HOME[1], Ms::MAX);
    world.slow(HOME[1], HOME[0], Ms::MAX);
    world.run(15_000);
    world.both_talk();
    assert_eq!(world.ways_since(0, from), ["way over a relay"]);
}

#[test]
fn checks_alone_are_no_call() {
    let mut world = World::new(15).with_servers(&[RELAY]);
    world.mute = true;
    world.connect(100);
    world.run(5_000);
    assert!(world.ends[0].agent.goes_directly());
    assert_eq!((world.state(0), world.state(1)), (None, None));
    world.mute = false;
    world.run(200);
    world.both_talk();
}

#[test]
fn engine_need_not_say_hello_twice() {
    let mut world = World::new(16).with_servers(&[RELAY]);
    world.run(400);
    let offer = world.describe(0);
    world.ends[0].agent.ours(world.now, &offer).unwrap();
    let (now, engine) = (world.now, world.ends[0].engine);
    for flight in 0..3 {
        world.ends[0]
            .agent
            .engine_sent(now, engine, &[22, 254, 253, flight]);
    }
    world.connect(100);
    world.run(1_000);
    assert_eq!(world.ends[1].flights, 3);
}

#[test]
fn engine_checks_go_no_further() {
    let mut world = World::called();
    let (now, engine) = (world.now, world.ends[0].engine);
    let check = Builder::new(stun::BINDING, [8; 12]).checked();
    let agent = &mut world.ends[0].agent;
    agent.drain();
    agent.engine_sent(now, engine, &check);
    let out = agent.drain();
    assert!(matches!(out[..], [Out::Engine(_)]), "{out:?}");
}

#[test]
fn relay_way_known_by_their_check_first_is_no_direct_one() {
    let mut world = World::new(17).with_servers(&[RELAY]);
    world.strict = true;
    // No relay server here, and none needed.
    world.ends[0].agent = Agent::new([17; 32]);
    world.ends[0].networks = vec![network("198.51.100.1:4001", "")];
    // Their own address is out of reach.
    world.slow(HOME[1], HOME[0], Ms::MAX);
    world.slow(HOME[0], HOME[1], Ms::MAX);
    world.look();
    world.connect(2_000);
    world.run(3_000);
    world.both_talk();
    assert!(!world.direct(0) && !world.direct(1));
}

#[test]
fn flood_of_checks_leaves_call_alone() {
    let mut world = World::called();
    let check = Builder::new(stun::BINDING, [5; 12])
        .with(stun::USERNAME, b"offerer:answerer")
        .signed(b"password-of-offerer")
        .checked();
    let now = world.now;
    for port in 1..=1_000 {
        let from = SocketAddr::new("198.51.100.66".parse().unwrap(), port);
        world.ends[0].agent.net_sent(now, from, &check);
    }
    world.ends[0].agent.drain();
    assert!(world.ends[0].agent.ways() < 50);
    assert!(world.direct(0));
    world.both_talk();
}

#[test]
fn addresses_of_no_use_are_not_asked() {
    let mut world = World::called();
    let known = world.ends[0].agent.ways();
    for odd in ["127.0.0.1 80", "0.0.0.0 80", "224.0.0.1 80", "192.0.2.9 0"] {
        let line = format!("candidate:0 1 UDP 1 {odd} typ host");
        world.ends[0].agent.candidate(world.now, &line);
    }
    assert_eq!(world.ends[0].agent.ways(), known);
    for host in 0..250 {
        let line = format!("candidate:0 1 UDP 1 192.0.2.{host} 80 typ host");
        world.ends[0].agent.candidate(world.now, &line);
    }
    assert!((known + 1..50).contains(&world.ends[0].agent.ways()));
}

#[test]
fn same_address_is_no_move_and_new_login_is_tried() {
    let mut agent = Agent::new([1; 32]);
    let own = [at("192.168.1.2:4001")];
    assert!(agent.own(0, &own) && !agent.own(1, &own));
    let login = |password: &str| {
        vec![Server {
            address: at(RELAY),
            user: "u".to_owned(),
            password: password.to_owned(),
        }]
    };
    let asked = |agent: &mut Agent, now| {
        agent.tick(now);
        agent.drain().len()
    };
    agent.servers(0, login("old"));
    assert_eq!((asked(&mut agent, 0), asked(&mut agent, 1)), (2, 0));
    agent.servers(1, login("old"));
    assert_eq!(asked(&mut agent, 1), 0);
    agent.servers(2, login("new"));
    assert_eq!(asked(&mut agent, 2), 2);
}

#[test]
fn engine_is_met_on_loopback_or_not_at_all() {
    let mut agent = Agent::new([1; 32]);
    let sdp = |own: &str| format!("v=0\r\na=ice-ufrag:a\r\na=ice-pwd:b\r\nm=audio 9 X 1\r\n{own}");
    let lan = "a=candidate:0 1 UDP 1 192.168.1.2 7000 typ host\r\n";
    let six = "a=candidate:1 1 UDP 1 ::1 7001 typ host\r\n";
    let inside = "a=candidate:2 1 UDP 1 127.0.0.1 7002 typ host\r\n";
    assert_eq!(agent.ours(0, &sdp(&format!("{lan}{six}"))), None);
    agent.ours(0, &sdp(&format!("{lan}{six}{inside}"))).unwrap();
    assert_eq!(agent.engine(), Some(at("127.0.0.1:7002")));
}

#[test]
fn address_gone_is_offered_to_nobody() {
    let mut agent = Agent::new([1; 32]);
    let sdp = "v=0\r\na=ice-ufrag:a\r\na=ice-pwd:b\r\nm=audio 9 X 1\r\n\
               a=candidate:2 1 UDP 1 127.0.0.1 7002 typ host\r\n";
    let own = [at("192.168.1.2:4001"), at("[2001:db8:a::2]:4001")];
    let mut offers = |now, own: &[SocketAddr]| {
        agent.own(now, own);
        let offer = agent.ours(now, sdp).unwrap();
        ["192.168.1.2", "2001:db8:a::2"].map(|one| offer.contains(one))
    };
    assert_eq!(offers(0, &own), [true, true]);
    assert_eq!(offers(500, &own[..1]), [true, false]);
    assert_eq!(offers(1_000, &own[1..]), [false, true]);
    assert_eq!(offers(1_500, &own), [true, true]);

    // Hotspot beside main network; main one is named once.
    agent.others(vec![at("192.168.1.2:4001"), at("192.168.43.1:4001")]);
    let offer = agent.ours(2_000, sdp).unwrap();
    assert_eq!(offer.matches(" 192.168.1.2 4001 typ host").count(), 1);
    assert!(offer.contains(" 192.168.43.1 4001 typ host"));
}

#[test]
fn router_with_a_new_address_is_noticed() {
    for (end, strict, lets_in) in [
        (0, false, false),
        (1, false, false),
        (0, true, false),
        (1, true, false),
        // Former address still lets packets in: sound from there hides that none gets out.
        (0, true, true),
        (1, false, true),
    ] {
        let mut world = World::new(21).with_servers(&[RELAY]);
        world.strict = strict;
        world.connect(100);
        world.run(7_000);
        let from = world.now;
        // Same address inside: as on many another router, too.
        let own = world.ends[end].networks[0].own;
        let former = std::mem::replace(
            &mut world.ends[end].networks,
            vec![Network {
                own,
                outside: "198.51.100.77".parse().ok(),
            }],
        );
        if lets_in {
            world.ends[end].lingering = former;
        }
        world.look();
        world.run(10_000);
        for hears in 0..2 {
            let silence = world.silence(hears, from);
            let most = if lets_in { 5_500 } else { 3_200 };
            assert!(silence < most, "{end} {strict} {hears} {silence}");
        }
        world.both_talk();
    }
}

#[test]
fn nobody_is_answered_before_their_description_is_here() {
    let mut world = World::new(22).with_servers(&[RELAY]);
    world.ends[0].networks = vec![network("198.51.100.1:4001", "")];
    world.look();
    world.connect(10_000);
    let answered = world.now;
    assert_eq!(world.ends[1].notes, []);
    world.run(1_000);
    assert!(world.ends[1].notes[0].0 < answered + 500);
    world.both_talk();
}

#[test]
fn peer_may_move_all_day() {
    let mut world = World::called();
    for step in 0_u8..50 {
        world.moves(
            1,
            network(
                &format!("10.0.{step}.2:4002"),
                &format!("198.51.101.{step}"),
            ),
        );
        world.run(12_000);
        assert_eq!(world.state(0), Some(State::Connected), "{step}");
    }
    world.both_talk();
}

#[test]
fn full_queue_is_told_and_nothing_else_is() {
    // No relay: there is no other way to take.
    let mut world = World::new(29);
    world.ends[1].networks = vec![network("198.51.100.2:4002", "")];
    world.look();
    world.connect(100);
    world.run(10_000);
    world.loss = 10;
    world.run(60_000);
    world.loss = 0;
    assert_eq!(world.ends[0].slows, []);
    // Answers late, or none.
    for extra in [400, Ms::MAX] {
        let from = world.now;
        world.slow(HOME[0], HOME[1], extra);
        world.run(8_000);
        world.slow.clear();
        world.run(4_000);
        let (when, what): (Vec<Ms>, Vec<bool>) = world.ends[0].slows.drain(..).unzip();
        assert_eq!(what, [true, false]);
        assert!(when[0] < from + 7_000, "{extra}");
    }
    // Late for a moment.
    world.slow(HOME[0], HOME[1], 400);
    world.run(3_500);
    world.slow.clear();
    world.run(4_000);
    assert_eq!(world.ends[0].slows, []);
}

#[test]
fn outage_and_longer_route_are_no_weak_link() {
    let mut world = World::new(30).with_servers(&[RELAY]);
    world.ends[1].networks = vec![network("198.51.100.2:4002", "")];
    world.look();
    world.connect(100);
    world.run(10_000);
    world.cut = true;
    world.run(10_000);
    let back = world.now;
    world.cut = false;
    world.run(5_000);
    for end in &world.ends {
        let slow = end.slows.iter().filter(|(at, slow)| *slow && *at < back);
        assert_eq!(slow.count(), 0);
    }
    for end in &mut world.ends {
        end.slows.clear();
    }
    world.trip = 200;
    world.moves(0, elsewhere());
    world.run(20_000);
    assert_eq!(world.ends[0].slows, []);
}

#[test]
fn route_grown_longer_is_forgotten() {
    let mut world = World::new(31);
    world.ends[1].networks = vec![network("198.51.100.2:4002", "")];
    world.look();
    world.connect(100);
    world.run(10_000);
    world.slow(HOME[0], HOME[1], 320);
    world.run(60_000);
    let told = |world: &World| {
        world.ends[0]
            .slows
            .iter()
            .map(|one| one.1)
            .collect::<Vec<_>>()
    };
    assert_eq!(told(&world), [true, false]);
}

#[test]
fn lossy_way_is_kept() {
    for seed in 0..4 {
        let mut world = World::new(seed).with_servers(&[RELAY]);
        world.connect(100);
        world.run(3_000);
        world.loss = 30;
        let from = world.now;
        world.run(200_000);
        let left = world.ways_since(0, from).len() + world.ways_since(1, from).len();
        assert!(left <= 2, "{seed} {left}");
    }
}

#[test]
fn family_that_goes_away_is_left() {
    let mut world = World::new(23).with_servers(&[RELAY, RELAY_SIX]);
    for (end, own) in ["[2001:db8:a::2]:4001", "[2001:db8:b::2]:4002"]
        .into_iter()
        .enumerate()
    {
        world.ends[end].networks.insert(0, network(own, ""));
    }
    world.look();
    world.connect(100);
    world.run(3_000);
    let from = world.now;
    world.ends[0].networks.remove(0);
    world.look();
    world.run(4_000);
    let silence = world.silence(0, from).max(world.silence(1, from));
    assert!(silence < 1_500, "{silence}");
    world.both_talk();
}

#[test]
fn server_that_met_us_on_the_new_network_first_is_kept() {
    for late in [50, 300, 700, 1_500] {
        for end in 0..2 {
            let mut world = World::new(27).with_servers(&[RELAY]);
            world.strict = true;
            world.connect(100);
            world.run(3_000);
            world.ends[end].networks.clear();
            world.look();
            world.run(700);
            world.ends[end].networks = vec![elsewhere()];
            let back = world.now;
            world.run(late);
            world.look();
            world.run(4_000);
            for hears in 0..2 {
                let silence = world.silence(hears, back);
                assert!(silence < late + 1_200, "{late} {end} {hears} {silence}");
            }
        }
    }
}

#[test]
fn earlier_network_is_taken_again() {
    let mut world = World::new(28).with_servers(&[RELAY]);
    world.strict = true;
    world.connect(100);
    for _ in 0..3 {
        for network in [elsewhere(), network("192.168.1.2:4001", "198.51.100.1")] {
            world.run(4_000);
            let from = world.now;
            world.moves(0, network);
            world.run(6_000);
            for hears in 0..2 {
                let silence = world.silence(hears, from);
                assert!(silence < 2_000, "{hears} {silence}");
            }
        }
    }
}

#[test]
fn network_that_returns_is_no_move() {
    for looks in [1, 2, 8] {
        // Both at once: each relay must still know the other's.
        let mut world = World::new(25).with_servers(&[RELAY]);
        world.strict = true;
        world.connect(100);
        world.run(3_000);
        let relays: Vec<SocketAddr> = world.allocations.values().map(|one| one.at).collect();
        let networks = [0, 1].map(|end| std::mem::take(&mut world.ends[end].networks));
        for _ in 0..looks {
            world.look();
            world.run(500);
        }
        for (end, networks) in world.ends.iter_mut().zip(networks) {
            end.networks = networks;
        }
        let back = world.now;
        world.look();
        world.run(3_000);
        for end in 0..2 {
            assert!(!world.ways_since(end, 0).contains(&"another network"));
            let silence = world.silence(end, back);
            assert!(silence < 400, "{looks} {end} {silence}");
        }
        let after: Vec<SocketAddr> = world.allocations.values().map(|one| one.at).collect();
        assert_eq!(relays, after);
    }
}

#[test]
fn router_back_after_a_while_with_a_new_address_is_noticed() {
    for outage in 3..25 {
        let mut world = World::new(26).with_servers(&[RELAY]);
        world.strict = true;
        world.connect(100);
        world.run(3_000);
        world.cut = true;
        world.run(outage * 1_000);
        world.cut = false;
        world.ends[0].networks[0].outside = "198.51.100.77".parse().ok();
        let back = world.now;
        world.run(4_000);
        for end in 0..2 {
            let silence = world.silence(end, back);
            assert!(silence < 3_000, "{outage} {end} {silence}");
        }
    }
}

#[test]
fn network_with_six_only_from_the_start_works() {
    let mut world = World::new(24).with_servers(&[RELAY_SIX]);
    world.ends[0].networks = vec![network("[2001:db8:a::2]:4001", "")];
    world.ends[1].networks = vec![network("[2001:db8:b::2]:4002", "")];
    for (from, to) in [("a", "b"), ("b", "a")] {
        world.slow(
            &format!("2001:db8:{from}::2"),
            &format!("2001:db8:{to}::2"),
            Ms::MAX,
        );
    }
    for end in &mut world.ends {
        end.agent = Agent::new([u8::from(end.offers) + 1; 32]);
    }
    world = world.with_servers(&[RELAY_SIX]);
    world.look();
    world.connect(100);
    world.run(3_000);
    world.both_talk();
    assert!(!world.direct(0));
}

#[test]
fn false_alarm_costs_nothing() {
    for strict in [false, true] {
        let mut world = World::new(4).with_servers(&[RELAY]);
        world.strict = strict;
        world.connect(100);
        world.run(5_000);
        let from = world.now;
        // Same router, another address: old one still works.
        let old = world.ends[0].networks.clone();
        world.ends[0].lingering = old;
        world.moves(0, network("192.168.1.77:4001", "198.51.100.1"));
        world.run(5_000);
        assert!(
            world.silence(0, from) < 500,
            "{strict} {}",
            world.silence(0, from)
        );
        world.both_talk();
    }
}

#[test]
fn network_change_while_it_rings() {
    for strict in [false, true] {
        let mut world = World::new(5).with_servers(&[RELAY]);
        world.strict = strict;
        world.run(400);
        let inside = at("127.0.0.1:9000");
        let offer = world.describe(0);
        let offer = world.ends[0].agent.ours(world.now, &offer).unwrap();
        world.run(5_000);
        world.moves(0, elsewhere());
        world.run(1_000);
        world.ends[1]
            .agent
            .theirs(world.now, &offer, inside)
            .unwrap();
        let answer = world.describe(1);
        let answer = world.ends[1].agent.ours(world.now, &answer).unwrap();
        world.run(2_000);
        world.ends[0]
            .agent
            .theirs(world.now, &answer, inside)
            .unwrap();
        world.run(3_000);
        world.both_talk();
    }
}

#[test]
fn answer_may_take_a_minute() {
    let mut world = World::new(6).with_servers(&[RELAY]);
    world.connect(60_000);
    let from = world.now;
    world.run(2_000);
    world.both_talk();
    assert!(world.ends[0].states[0].0 - from < 1_000);
}

#[test]
fn hole_is_survived_and_told() {
    let mut world = World::called();
    world.cut = true;
    world.run(20_000);
    assert_eq!(world.state(0), Some(State::Disconnected));
    world.cut = false;
    world.run(1_500);
    world.both_talk();
}

#[test]
fn silence_for_good_ends_the_call_and_the_sending() {
    let mut world = World::called();
    world.cut = true;
    let from = world.now;
    world.run(40_000);
    let (at, state) = *world.ends[0].states.last().unwrap();
    assert_eq!(state, State::Failed);
    assert!((29_000..=32_000).contains(&(at - from)));
}

#[test]
fn full_way_in_is_kept_and_not_filled_with_checks() {
    for end in 0..2 {
        let mut world = World::called();
        world.run(10_000);
        world.unanswered = Some(end);
        world.run(8_000);
        let (checks, notes) = (world.ends[end].checks, world.ends[end].notes.len());
        // One answer slips through now and then.
        for _ in 0..8 {
            world.unanswered = None;
            world.run(300);
            world.unanswered = Some(end);
            world.run(9_700);
        }
        world.both_talk();
        let states = world.ends[end].states.last().unwrap().1;
        assert_eq!(states, State::Connected);
        // Way in use asked on every second, others seldom; one eager search.
        let end = &world.ends[end];
        let asked = end.checks - checks;
        assert!((400..640).contains(&asked), "{asked}");
        assert!(end.offers || end.notes.len() == notes, "{:?}", end.notes);
    }
}

#[test]
fn sound_by_another_way_is_no_leave_to_send_on() {
    let mut world = World::new(34);
    world.ends[0].networks = vec![network("198.51.100.1:4001", "")];
    world.ends[1].networks = vec![network("198.51.100.2:4002", "")];
    world.look();
    world.connect(100);
    world.run(3_000);
    world.unanswered = Some(0);
    world.moves(1, network("198.51.100.7:4002", ""));
    world.run(25_000);
    assert!(world.silence(0, world.now - 1_000) < 200);
    world.run(10_000);
    assert_eq!(world.state(0), Some(State::Failed));
}

#[test]
fn sound_alone_keeps_the_call() {
    let mut world = World::new(32);
    world.ends[1].networks = vec![network("198.51.100.2:4002", "")];
    world.look();
    world.connect(100);
    world.run(3_000);
    world.unanswered = Some(0);
    world.run(90_000);
    world.both_talk();
    assert_eq!(world.ends[0].states.last().unwrap().1, State::Connected);
    world.cut = true;
    world.run(40_000);
    assert_eq!(world.state(0), Some(State::Failed));
}

#[test]
fn loss_moves_nothing() {
    for seed in 0..6 {
        let mut world = World::new(seed).with_servers(&[RELAY]);
        world.loss = 20;
        world.connect(100);
        world.run(60_000);
        for end in 0..2 {
            let states = &world.ends[end].states;
            assert_eq!(states.len(), 1, "{seed} {end} {states:?}");
            assert!(world.direct(end), "{seed} {end}");
        }
    }
}

#[test]
fn their_relay_hears_of_ours_all_along() {
    let mut world = World::called();
    let before = world.ends[0].checks_to_relays;
    world.run(600_000);
    let sent = world.ends[0].checks_to_relays - before;
    // Their server drops ours after 5 min unheard.
    assert!((30..=90).contains(&sent), "{sent}");
}

#[test]
fn a_direct_call_is_quiet() {
    let mut world = World::called();
    world.run(15_000);
    let (sent, talked) = (world.ends[0].sent, world.ends[0].talked);
    world.run(60_000);
    let extra = world.ends[0].sent - sent - (world.ends[0].talked - talked);
    // Checks each way and their answers, one a second each; few to servers.
    assert!(extra < 150, "{extra}");
}

#[test]
fn six_only_network_works() {
    let mut world = World::new(8).with_servers(&[RELAY, RELAY_SIX]);
    for (end, own) in ["[2001:db8:a::2]:4001", "[2001:db8:b::2]:4002"]
        .into_iter()
        .enumerate()
    {
        world.ends[end].networks.push(network(own, ""));
    }
    world.look();
    world.connect(100);
    world.run(3_000);
    world.both_talk();
    let from = world.now;
    world.moves(0, network("[2001:db8:c::2]:4001", ""));
    world.run(5_000);
    assert!(world.silence(0, from) < 1_500 && world.silence(1, from) < 1_500);
    world.both_talk();
}

#[test]
fn strangers_reach_neither_engine_nor_call() {
    let mut world = World::called();
    let heard = world.ends[0].heard.len();
    let stranger = at("198.51.100.66:6666");
    let now = world.now;
    let forged = Builder::new(stun::BINDING, [5; 12])
        .with(stun::USERNAME, b"offerer:answerer")
        .signed(b"guess")
        .checked();
    let misled = Builder::new(stun::BINDING, [5; 12])
        .with(stun::USERNAME, b"offerers:answerer")
        .signed(b"password-of-offerer")
        .checked();
    let agent = &mut world.ends[0].agent;
    agent.drain();
    agent.net_sent(now, stranger, &[128, 1, 2]);
    agent.net_sent(now, stranger, &[22, 1, 2]);
    agent.net_sent(now, stranger, &forged);
    agent.net_sent(now, stranger, &misled);
    agent.net_sent(now, stranger, &[128, 1, 2]);
    agent.engine_sent(now, at("127.0.0.1:1"), &[128, 1, 2]);
    // Listed is not enough, they have to sign.
    agent.candidate(now, "candidate:0 1 UDP 1 198.51.100.66 6666 typ host");
    agent.net_sent(now, stranger, &[128, 1, 2]);
    assert_eq!(agent.drain(), []);
    assert_eq!(world.ends[0].heard.len(), heard);
}

#[test]
fn answer_from_elsewhere_proves_nothing() {
    let mut world = World::new(9).with_servers(&[RELAY]);
    world.connect(0);
    let now = world.now + 50;
    let agent = &mut world.ends[0].agent;
    agent.tick(now);
    let asked = agent.drain().into_iter().find_map(|out| match out {
        Out::Net(to, packet) if to != at(RELAY) => Some((to, packet)),
        _ => None,
    });
    let (to, asked) = asked.unwrap();
    let asked = Message::parse(&asked).unwrap();
    let answer = |password: &[u8]| {
        Builder::new(stun::BINDING_OK, asked.id)
            .signed(password)
            .checked()
    };
    let chosen = |agent: &mut Agent| agent.drain().iter().any(|out| matches!(out, Out::Note(_)));
    agent.net_sent(
        now + 10,
        at("198.51.100.66:6666"),
        &answer(b"password-of-answerer"),
    );
    agent.net_sent(now + 10, to, &answer(b"guess"));
    assert!(!chosen(agent));
    agent.net_sent(now + 10, to, &answer(b"password-of-answerer"));
    assert!(chosen(agent));
}

#[test]
fn many_addresses_do_not_crowd_out_the_right_one() {
    let mut world = World::new(10).with_servers(&[RELAY]);
    world.run(400);
    let mut offer = world.describe(0);
    offer = world.ends[0].agent.ours(world.now, &offer).unwrap();
    // Direct is out of reach: their relay's address, last of all, is the one.
    world.slow(HOME[0], HOME[1], Ms::MAX);
    world.slow(HOME[1], HOME[0], Ms::MAX);
    let first = offer.find("a=candidate").unwrap();
    let own = offer.split_off(first);
    for host in 1..200 {
        write!(offer, "a=candidate:0 1 UDP 1 192.0.2.{host} 9 typ host\r\n").unwrap();
    }
    offer.push_str(&own);
    let inside = at("127.0.0.1:9000");
    world.ends[1]
        .agent
        .theirs(world.now, &offer, inside)
        .unwrap();
    let answer = world.describe(1);
    let answer = world.ends[1].agent.ours(world.now, &answer).unwrap();
    world.ends[0]
        .agent
        .theirs(world.now, &answer, inside)
        .unwrap();
    let before = world.ends[1].sent;
    world.run(1_000);
    assert!(world.ends[1].sent - before < 250);
    world.run(3_000);
    world.both_talk();
}

#[test]
fn description_carries_our_addresses_not_the_engines() {
    let mut world = World::new(11).with_servers(&[RELAY]);
    world.run(400);
    let offer = world.describe(0);
    let out = world.ends[0].agent.ours(world.now, &offer).unwrap();
    assert!(!out.contains("127.0.0.1"));
    let found = sdp::candidates(&out);
    assert_eq!(found.len(), 3, "{out}");
    assert_eq!(found[0].address, at("192.168.1.2:4001"));
    assert!(found[2].relayed);
}

proptest::proptest! {
    #![proptest_config(proptest::test_runner::Config { cases: 60, ..Default::default() })]
    /// Whatever one end goes through, call is back once it has a network for a while.
    #[test]
    fn any_journey_ends_well(
        seed in 1_u64..1_000_000,
        who in 0_usize..2,
        strict in proptest::bool::ANY,
        steps in proptest::collection::vec((0_u8..5, 100_u64..9_000), 1..8),
    ) {
        let mut world = World::new(seed).with_servers(&[RELAY]);
        world.strict = strict;
        world.connect(seed % 3_000);
        world.run(2_000);
        let mut trouble = 0;
        for (number, (kind, time)) in steps.into_iter().enumerate() {
            match kind {
                0 => world.cut = true,
                1 => world.loss = 30,
                2 => {
                    world.loss = 0;
                    world.cut = false;
                }
                3 => world.trip = 10 * (1 + time / 500),
                _ => world.moves(who, network(
                    &format!("10.0.{number}.2:400{}", 1 + who),
                    &format!("198.51.100.{}", 10 + number),
                )),
            }
            world.run(time);
            // Calm long enough for a new proof, or consent (30 s) runs out by right.
            trouble = if world.cut || time < 3_000 { trouble + time } else { 0 };
            if trouble > 15_000 {
                break;
            }
        }
        world.cut = false;
        world.loss = 0;
        world.trip = 20;
        world.run(12_000);
        world.both_talk();
    }
}

#[test]
fn sound_waits_till_they_can_read_it() {
    let arrives = |world: &mut World, from: usize, first: u8| {
        let (now, engine) = (world.now, world.ends[from].engine);
        let before = world.ends[1 - from].heard.len();
        let agent = &mut world.ends[from].agent;
        agent.engine_sent(now, engine, &[first, 111, 1]);
        world.run(200);
        world.ends[1 - from].heard.len() > before
    };
    for sign in [23, 128] {
        let mut world = World::new(33);
        world.ends[1].networks = vec![network("198.51.100.2:4002", "")];
        world.look();
        world.mute = true;
        world.connect(100);
        world.run(2_000);
        assert!(!arrives(&mut world, 0, 128));
        // No hello of theirs is a sign.
        let (now, engine) = (world.now, world.ends[1].engine);
        world.ends[1].agent.engine_sent(now, engine, &[22, 1, 1]);
        world.run(1_000);
        assert!(!arrives(&mut world, 0, 128));
        if sign == 23 {
            assert!(arrives(&mut world, 1, sign));
            assert!(arrives(&mut world, 0, 128));
        } else {
            world.run(5_000);
            assert!(arrives(&mut world, 0, 128));
            // Heard, so understood.
            assert!(arrives(&mut world, 1, sign));
        }
    }
}

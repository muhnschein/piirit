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
    sent: u64,
    checks_to_relays: u64,
}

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
                sent: 0,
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
        let packet = if end.up {
            end.talked += 1;
            vec![128, 111, 1, 2, 3]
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
                    self.ends[place].sent += 1;
                    let end = &mut self.ends[place];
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
                Out::Note(note) => self.ends[place].notes.push((now, note)),
            }
        }
    }

    fn engine_gets(&mut self, place: usize, packet: &[u8]) {
        let theirs = self.ends[1 - place].login.1.clone();
        let now = self.now;
        let end = &mut self.ends[place];
        match Message::parse(packet) {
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
        if !self.cut && !lost {
            self.wire.push((self.now + self.trip, from, to, packet));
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
                .any(|one| one.own == inner);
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
            } else {
                self.next_port += 1;
                let own = SocketAddr::new(server.ip(), self.next_port);
                let one = Allocation {
                    at: own,
                    permits: HashMap::new(),
                };
                self.allocations.insert(from, one);
                ok.with_address(stun::RELAYED, own).signed(&key).done()
            }
        } else if let Some(one) = self.allocations.get_mut(&from) {
            if message.kind == stun::PERMIT {
                let ip = message.address(stun::PEER).unwrap().ip();
                one.permits.insert(ip, self.now + 300_000);
            } else if message.number(stun::LIFETIME) == Some(0) {
                self.allocations.remove(&from);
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
        world.run(1_000);
        assert!(world.ends[end].sent - sent < 10);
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
    let agent = &mut world.ends[0].agent;
    agent.drain();
    agent.net_sent(now, stranger, &[128, 1, 2]);
    agent.net_sent(now, stranger, &[22, 1, 2]);
    agent.net_sent(now, stranger, &forged);
    agent.net_sent(now, stranger, &[128, 1, 2]);
    agent.engine_sent(now, at("127.0.0.1:1"), &[128, 1, 2]);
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
        Out::Net(to, packet) if to != at(RELAY) => Some(packet),
        _ => None,
    });
    let asked = asked.unwrap();
    let asked = Message::parse(&asked).unwrap();
    let answer = Builder::new(stun::BINDING_OK, asked.id)
        .signed(b"password-of-answerer")
        .checked();
    agent.net_sent(now + 10, at("198.51.100.66:6666"), &answer);
    assert!(!agent.drain().iter().any(|out| matches!(out, Out::Note(_))));
}

#[test]
fn many_addresses_do_not_crowd_out_the_right_one() {
    let mut world = World::new(10).with_servers(&[RELAY]);
    world.run(400);
    let mut offer = world.describe(0);
    offer = world.ends[0].agent.ours(world.now, &offer).unwrap();
    for host in 1..200 {
        write!(offer, "a=candidate:0 1 UDP 1 192.0.2.{host} 9 typ host\r\n").unwrap();
    }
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
        let mut cut_for = 0;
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
            cut_for = if world.cut { cut_for + time } else { 0 };
            if cut_for > 15_000 {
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

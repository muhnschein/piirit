//! One relay server (TURN, RFC 8656) seen from one socket: our address as it sees it, and an
//! address there that passes packets on. No I/O, no clock: both come from caller.

use std::net::{IpAddr, SocketAddr};

use md5::{Digest, Md5};

use crate::random::Random;
use crate::stun::{self, Builder, Id, Message};
use crate::Ms;

/// Unanswered request is sent again after this, then longer.
const AGAIN: Ms = 200;
const AGAIN_MAX: Ms = 1_000;
const TRIES: u32 = 12;
/// Gave up: whole thing anew.
const ANEW: Ms = 5_000;
/// Router forgets a silent port after about 30 s.
const AWAKE: Ms = 15_000;
/// Same question while no way works.
const PROBE: Ms = 1_000;
const GIVEN_BACK: Ms = 1_200;
/// Server drops a permission after 5 min.
const PERMIT_AGAIN: Ms = 120_000;
/// Peers let in at once.
const PERMITS: usize = 24;

/// Login for a relay server, as core names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Server {
    pub(crate) address: SocketAddr,
    pub(crate) user: String,
    pub(crate) password: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    Bind,
    Allocate,
    Refresh,
    /// Give allocation back.
    Free,
    Permit(IpAddr),
}

impl Ask {
    fn kind(self) -> u16 {
        match self {
            Self::Bind => stun::BINDING,
            Self::Allocate => stun::ALLOCATE,
            Self::Refresh | Self::Free => stun::REFRESH,
            Self::Permit(_) => stun::PERMIT,
        }
    }
}

#[derive(Debug)]
struct Pending {
    ask: Ask,
    id: Id,
    bytes: Vec<u8>,
    sent: Ms,
    tries: u32,
    /// Answered with a fresh nonce already.
    renewed: bool,
}

#[derive(Debug)]
struct Permit {
    ip: IpAddr,
    asked: Ms,
}

#[derive(Debug)]
pub(crate) struct Relay {
    server: Server,
    /// Login to take with next allocation: one at hand stays with its own.
    next: Option<Server>,
    /// Server has no address of its own family to give, maybe one of the other.
    any_family: bool,
    realm: Vec<u8>,
    nonce: Vec<u8>,
    pending: Vec<Pending>,
    permits: Vec<Permit>,
    /// Our address as server sees it.
    mapped: Option<SocketAddr>,
    relayed: Option<SocketAddr>,
    refresh_at: Ms,
    /// Given up or refused: tried anew then.
    anew_at: Option<Ms>,
    bound_at: Ms,
    /// Allocation in our way was given back.
    freed: bool,
}

impl Relay {
    pub(crate) fn new(now: Ms, server: Server, random: &mut Random) -> Self {
        let mut relay = Self {
            server,
            next: None,
            any_family: false,
            realm: Vec::new(),
            nonce: Vec::new(),
            pending: Vec::new(),
            permits: Vec::new(),
            mapped: None,
            relayed: None,
            refresh_at: 0,
            anew_at: None,
            bound_at: now,
            freed: false,
        };
        relay.start(now, random);
        relay
    }

    /// Everything asked for anew: start, or own address changed. Server knows us by address.
    pub(crate) fn start(&mut self, now: Ms, random: &mut Random) {
        if let Some(next) = self.next.take() {
            self.server = next;
        }
        self.pending.clear();
        self.relayed = None;
        self.mapped = None;
        self.anew_at = None;
        self.ask(now, Ask::Bind, random);
        self.ask(now, Ask::Allocate, random);
    }

    /// Phone is on another network. Server may have met us there already: what it gave stays, and
    /// it says itself whether it knows us.
    pub(crate) fn moved(&mut self, now: Ms, random: &mut Random) {
        if self.relayed.is_some() {
            self.pending.retain(|waiting| waiting.ask != Ask::Bind);
            self.bound_at = now;
            self.ask(now, Ask::Bind, random);
        } else if self.pending.iter().any(|one| one.ask == Ask::Allocate) {
            for waiting in &mut self.pending {
                waiting.sent = 0;
                waiting.tries = 1;
                // Another address: nonce may be refused once more.
                waiting.renewed = false;
            }
        } else {
            self.start(now, random);
        }
    }

    pub(crate) fn server(&self) -> SocketAddr {
        self.server.address
    }

    pub(crate) fn mapped(&self) -> Option<SocketAddr> {
        self.mapped
    }

    pub(crate) fn relayed(&self) -> Option<SocketAddr> {
        self.relayed
    }

    /// Nothing more to come for now.
    pub(crate) fn settled(&self) -> bool {
        self.anew_at.is_some() || (self.relayed.is_some() && self.mapped.is_some())
    }

    /// New login for same server. True: it differs.
    pub(crate) fn login(&mut self, server: Server) -> bool {
        let new = self.next.as_ref().unwrap_or(&self.server) != &server;
        self.next = Some(server);
        new
    }

    fn key(&self) -> [u8; 16] {
        let mut hash = Md5::new();
        hash.update(self.server.user.as_bytes());
        hash.update(b":");
        hash.update(&self.realm);
        hash.update(b":");
        hash.update(self.server.password.as_bytes());
        hash.finalize().into()
    }

    fn ask(&mut self, now: Ms, ask: Ask, random: &mut Random) {
        if !self.pending.iter().any(|waiting| waiting.ask == ask) {
            self.put(now, ask, false, random);
        }
    }

    /// Due at once.
    fn put(&mut self, now: Ms, ask: Ask, renewed: bool, random: &mut Random) {
        let id = random.id();
        let mut message = Builder::new(ask.kind(), id);
        message = match ask {
            Ask::Bind => message,
            Ask::Allocate => {
                // 17: UDP.
                let message = message.with(stun::TRANSPORT, &[17, 0, 0, 0]);
                // Server takes IPv4 to be meant unless told IPv6 (2).
                if self.server.address.is_ipv6() && !self.any_family {
                    message.with(stun::FAMILY, &[2, 0, 0, 0])
                } else {
                    message
                }
            }
            Ask::Refresh => message.with(stun::LIFETIME, &600_u32.to_be_bytes()),
            Ask::Free => message.with(stun::LIFETIME, &0_u32.to_be_bytes()),
            Ask::Permit(ip) => message.with_address(stun::PEER, SocketAddr::new(ip, 0)),
        };
        if ask != Ask::Bind && !self.nonce.is_empty() {
            message = message
                .with(stun::USERNAME, self.server.user.as_bytes())
                .with(stun::REALM, &self.realm)
                .with(stun::NONCE, &self.nonce)
                .signed(&self.key());
        }
        self.pending.push(Pending {
            ask,
            id,
            bytes: message.done(),
            sent: now,
            tries: 0,
            renewed,
        });
    }

    /// Let packets from `ip` through. Asked once; kept up by [`Self::tick`].
    pub(crate) fn permit(&mut self, now: Ms, ip: IpAddr, random: &mut Random) {
        if self.permits.iter().any(|permit| permit.ip == ip) {
            return;
        }
        if self.permits.len() >= PERMITS {
            self.permits.remove(0);
        }
        self.permits.push(Permit { ip, asked: now });
        if self
            .relayed
            .is_some_and(|own| own.is_ipv4() == ip.is_ipv4())
        {
            self.ask(now, Ask::Permit(ip), random);
        }
    }

    /// No way works: does server still know us? Asked again and again, as router may be away
    /// for a while before it is back with another address.
    pub(crate) fn probe(&mut self, now: Ms, random: &mut Random) {
        if now.saturating_sub(self.bound_at) >= PROBE {
            self.bound_at = now;
            self.ask(now, Ask::Bind, random);
        }
    }

    /// Packet on its way to `to` through server.
    pub(crate) fn wrap(&self, to: SocketAddr, data: &[u8], random: &mut Random) -> Option<Vec<u8>> {
        if self.relayed?.is_ipv4() != to.is_ipv4() {
            return None;
        }
        let message = Builder::new(stun::SEND, random.id())
            .with_address(stun::PEER, to)
            .with(stun::PAYLOAD, data);
        Some(message.done())
    }

    /// Requests due, to `server`.
    pub(crate) fn tick(&mut self, now: Ms, random: &mut Random) -> Vec<Vec<u8>> {
        if self.anew_at.is_some_and(|at| now >= at) {
            self.start(now, random);
        }
        if now.saturating_sub(self.bound_at) >= AWAKE {
            self.bound_at = now;
            self.ask(now, Ask::Bind, random);
        }
        if let Some(own) = self.relayed {
            if now >= self.refresh_at {
                self.refresh_at = now.saturating_add(PERMIT_AGAIN);
                self.ask(now, Ask::Refresh, random);
            }
            let due: Vec<IpAddr> = self
                .permits
                .iter_mut()
                .filter(|permit| {
                    permit.ip.is_ipv4() == own.is_ipv4()
                        && now.saturating_sub(permit.asked) >= PERMIT_AGAIN
                })
                .map(|permit| {
                    permit.asked = now;
                    permit.ip
                })
                .collect();
            for ip in due {
                self.ask(now, Ask::Permit(ip), random);
            }
        }
        let mut out = Vec::new();
        let mut lost = Vec::new();
        self.pending.retain_mut(|waiting| {
            let pause = AGAIN.saturating_mul(Ms::from(waiting.tries)).min(AGAIN_MAX);
            if now.saturating_sub(waiting.sent) < pause {
                return true;
            }
            // Permission: nobody else asks for it, and without it call may end.
            if waiting.tries >= TRIES && !matches!(waiting.ask, Ask::Permit(_)) {
                lost.push(waiting.ask);
                return false;
            }
            waiting.tries = waiting.tries.saturating_add(1);
            waiting.sent = now;
            out.push(waiting.bytes.clone());
            true
        });
        for ask in lost {
            self.fail(now, ask);
        }
        out
    }

    /// Permission that fails costs one way only; anything else, all of it.
    fn fail(&mut self, now: Ms, ask: Ask) {
        if matches!(ask, Ask::Allocate | Ask::Refresh | Ask::Free) {
            self.relayed = None;
            self.anew_at = Some(now.saturating_add(ANEW));
        }
    }

    /// Packet from server. Gives peer's packet inside, if that is what it was.
    pub(crate) fn take<'a>(
        &mut self,
        now: Ms,
        packet: &'a [u8],
        random: &mut Random,
    ) -> Option<(SocketAddr, &'a [u8])> {
        let message = Message::parse(packet)?;
        if message.kind == stun::DATA {
            return Some((message.address(stun::PEER)?, message.get(stun::PAYLOAD)?));
        }
        let place = self
            .pending
            .iter()
            .position(|waiting| waiting.id == message.id)?;
        let ask = self.pending.get(place)?.ask;
        if message.is_ok(ask.kind()) {
            // Binding answers go unsigned.
            if ask == Ask::Bind || message.proves(&self.key()) {
                self.pending.remove(place);
                self.granted(now, ask, &message, random);
            }
        } else if message.is_error(ask.kind()) {
            let waiting = self.pending.remove(place);
            self.refused(now, &waiting, &message, random);
        }
        None
    }

    fn granted(&mut self, now: Ms, ask: Ask, message: &Message<'_>, random: &mut Random) {
        match ask {
            Ask::Bind => {
                let mapped = message.address(stun::MAPPED);
                let known = self.mapped;
                // Router has a new address, or phone another router: server knows us by old one.
                if known.is_some() && mapped.is_some() && known != mapped {
                    self.start(now, random);
                } else {
                    self.mapped = mapped.or(self.mapped);
                }
            }
            Ask::Allocate | Ask::Refresh => {
                let life = Ms::from(message.number(stun::LIFETIME).unwrap_or(600));
                self.refresh_at = now.saturating_add((life.saturating_mul(1_000) / 2).max(30_000));
                if ask == Ask::Refresh {
                    return;
                }
                self.freed = false;
                self.relayed = message.address(stun::RELAYED);
                self.mapped = message.address(stun::MAPPED).or(self.mapped);
                let Some(own) = self.relayed else { return };
                let mut ips: Vec<IpAddr> = Vec::with_capacity(self.permits.len());
                ips.extend(self.permits.iter().map(|permit| permit.ip));
                ips.retain(|ip| ip.is_ipv4() == own.is_ipv4());
                for ip in ips {
                    self.ask(now, Ask::Permit(ip), random);
                }
            }
            Ask::Free => self.ask(now, Ask::Allocate, random),
            Ask::Permit(_) => {}
        }
    }

    fn refused(&mut self, now: Ms, waiting: &Pending, message: &Message<'_>, random: &mut Random) {
        let ask = waiting.ask;
        match (message.error(), message.get(stun::NONCE)) {
            // Nonce missing or stale.
            (401 | 438, Some(nonce)) if !waiting.renewed => {
                nonce.clone_into(&mut self.nonce);
                if let Some(realm) = message.get(stun::REALM) {
                    realm.clone_into(&mut self.realm);
                }
                self.put(now, ask, true, random);
            }
            // Port still has an allocation from before: back on an earlier network. coturn drops
            // it a second after it was last given back.
            (437, _) if ask == Ask::Allocate => {
                self.freed = !self.freed;
                if self.freed {
                    self.ask(now, Ask::Free, random);
                } else {
                    self.anew_at = Some(now.saturating_add(GIVEN_BACK));
                }
            }
            (437, _) if ask == Ask::Free => self.ask(now, Ask::Allocate, random),
            (437, _) if ask == Ask::Refresh => self.start(now, random),
            (440, _) if ask == Ask::Allocate && !self.any_family => {
                self.any_family = true;
                self.ask(now, Ask::Allocate, random);
            }
            _ => self.fail(now, ask),
        }
    }

    /// Call over: allocation given back, unanswered.
    pub(crate) fn close(&mut self, now: Ms, random: &mut Random) -> Option<Vec<u8>> {
        self.relayed.take()?;
        self.pending.clear();
        self.put(now, Ask::Free, false, random);
        self.pending.pop().map(|waiting| waiting.bytes)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

    use super::*;
    use crate::stun::{BINDING_OK, DATA, ERROR, LIFETIME, MAPPED, PEER, RELAYED};

    const REALM: &[u8] = b"here";

    fn relay() -> (Relay, Random) {
        let mut random = Random::new([1; 32]);
        let server = Server {
            address: "203.0.113.1:3478".parse().unwrap(),
            user: "me".to_owned(),
            password: "word".to_owned(),
        };
        (Relay::new(0, server, &mut random), random)
    }

    fn key() -> Vec<u8> {
        Md5::digest(b"me:here:word").to_vec()
    }

    fn refuse(request: &Message<'_>, code: [u8; 2], word: &[u8]) -> Vec<u8> {
        Builder::new(request.kind | ERROR_KIND, request.id)
            .with(ERROR, &[0, 0, code[0], code[1]])
            .with(stun::REALM, REALM)
            .with(stun::NONCE, word)
            .done()
    }
    const ERROR_KIND: u16 = 0x0110;

    fn grant(request: &Message<'_>, own: &str) -> Vec<u8> {
        Builder::new(request.kind | 0x0100, request.id)
            .with_address(RELAYED, own.parse().unwrap())
            .with_address(MAPPED, "198.51.100.7:4000".parse().unwrap())
            .with(LIFETIME, &600_u32.to_be_bytes())
            .signed(&key())
            .done()
    }

    /// Requests of `kind` among those due.
    fn due(relay: &mut Relay, now: Ms, random: &mut Random, kind: u16) -> Vec<Vec<u8>> {
        let mut out = relay.tick(now, random);
        out.retain(|bytes| Message::parse(bytes).unwrap().kind == kind);
        out
    }

    /// Allocates at `own`, from start of `now`.
    fn allocate(relay: &mut Relay, random: &mut Random, now: Ms, own: &str) {
        let first = due(relay, now, random, stun::ALLOCATE).remove(0);
        let mut first = Message::parse(&first).unwrap();
        // Server on IPv4 has no address in any other family to give.
        assert!(first.get(stun::FAMILY).is_none());
        let second;
        if first.get(stun::NONCE).is_none() {
            relay.take(now, &refuse(&first, [4, 1], b"n1"), random);
            second = due(relay, now, random, stun::ALLOCATE).remove(0);
            first = Message::parse(&second).unwrap();
        }
        assert!(first.proves(&key()));
        relay.take(now, &grant(&first, own), random);
        assert_eq!(relay.relayed(), Some(own.parse().unwrap()));
    }

    #[test]
    fn allocates_with_the_nonce_it_is_given() {
        let (mut relay, mut random) = relay();
        assert!(!relay.settled());
        allocate(&mut relay, &mut random, 0, "203.0.113.1:50000");
        assert_eq!(relay.mapped(), Some("198.51.100.7:4000".parse().unwrap()));
        assert!(relay.settled());
    }

    #[test]
    fn an_answer_without_the_right_signature_counts_for_nothing() {
        let (mut relay, mut random) = relay();
        let asked = due(&mut relay, 0, &mut random, stun::ALLOCATE).remove(0);
        let asked = Message::parse(&asked).unwrap();
        let forged = Builder::new(stun::ALLOCATE | 0x100, asked.id)
            .with_address(RELAYED, "203.0.113.66:1".parse().unwrap())
            .signed(b"guess")
            .done();
        relay.take(0, &forged, &mut random);
        assert_eq!(relay.relayed(), None);
    }

    #[test]
    fn wrong_login_is_not_asked_for_ever() {
        let (mut relay, mut random) = relay();
        for turn in 0..2 {
            let asked = due(&mut relay, 0, &mut random, stun::ALLOCATE).remove(0);
            let asked = Message::parse(&asked).unwrap();
            assert_eq!(asked.get(stun::NONCE).is_some(), turn == 1);
            relay.take(0, &refuse(&asked, [4, 1], b"n"), &mut random);
        }
        assert!(relay.settled());
        assert_eq!(
            due(&mut relay, ANEW - 1, &mut random, stun::ALLOCATE),
            Vec::<Vec<u8>>::new()
        );
        assert_eq!(due(&mut relay, ANEW, &mut random, stun::ALLOCATE).len(), 1);
    }

    #[test]
    fn port_with_an_old_allocation_is_freed_first() {
        let (mut relay, mut random) = relay();
        allocate(&mut relay, &mut random, 0, "203.0.113.1:50000");
        relay.start(1_000, &mut random);
        assert_eq!(relay.relayed(), None);
        let asked = due(&mut relay, 1_000, &mut random, stun::ALLOCATE).remove(0);
        let asked = Message::parse(&asked).unwrap();
        relay.take(1_000, &refuse(&asked, [4, 37], b"n1"), &mut random);
        let freed = due(&mut relay, 1_000, &mut random, stun::REFRESH).remove(0);
        let freed = Message::parse(&freed).unwrap();
        assert_eq!(freed.number(LIFETIME), Some(0));
        let ok = Builder::new(stun::REFRESH | 0x100, freed.id)
            .signed(&key())
            .done();
        relay.take(1_000, &ok, &mut random);
        allocate(&mut relay, &mut random, 1_000, "203.0.113.1:50001");
    }

    /// Requests due at `now`, each refused with `code`.
    fn refuse_due(relay: &mut Relay, now: Ms, random: &mut Random, kind: u16, code: [u8; 2]) {
        let all = due(relay, now, random, kind);
        assert!(!all.is_empty(), "{kind:x}");
        for asked in all {
            let asked = Message::parse(&asked).unwrap();
            relay.take(now, &refuse(&asked, code, b"n2"), random);
        }
    }

    #[test]
    fn server_is_asked_once_a_second_while_no_way_works() {
        let (mut relay, mut random) = relay();
        allocate(&mut relay, &mut random, 0, "203.0.113.1:50000");
        let mut asked = 0;
        for now in (20_000..25_000).step_by(50) {
            relay.probe(now, &mut random);
            for packet in due(&mut relay, now, &mut random, stun::BINDING) {
                asked += 1;
                let packet = Message::parse(&packet).unwrap();
                let answer = Builder::new(BINDING_OK, packet.id)
                    .with_address(MAPPED, "198.51.100.7:4000".parse().unwrap());
                relay.take(now, &answer.done(), &mut random);
            }
        }
        assert_eq!(asked, 5);
    }

    #[test]
    fn allocation_keeps_the_login_it_was_made_with() {
        let (mut relay, mut random) = relay();
        allocate(&mut relay, &mut random, 0, "203.0.113.1:50000");
        let new = Server {
            password: "other".to_owned(),
            ..relay.server.clone()
        };
        assert!(relay.login(new.clone()) && !relay.login(new));
        let refresh = due(&mut relay, 400_000, &mut random, stun::REFRESH).remove(0);
        assert!(Message::parse(&refresh).unwrap().proves(&key()));
        relay.start(400_000, &mut random);
        let asked = due(&mut relay, 400_000, &mut random, stun::ALLOCATE).remove(0);
        assert!(!Message::parse(&asked).unwrap().proves(&key()));
    }

    #[test]
    fn server_without_our_family_may_give_the_other() {
        let mut random = Random::new([1; 32]);
        let server = Server {
            address: "[2001:db8::1]:3478".parse().unwrap(),
            user: "me".to_owned(),
            password: "word".to_owned(),
        };
        let mut relay = Relay::new(0, server, &mut random);
        let wants = |relay: &mut Relay, random: &mut Random| {
            let asked = due(relay, 0, random, stun::ALLOCATE).remove(0);
            let asked = Message::parse(&asked).unwrap();
            relay.take(0, &refuse(&asked, [4, 40], b"n"), random);
            asked.get(stun::FAMILY).is_some()
        };
        assert!(wants(&mut relay, &mut random));
        assert!(!wants(&mut relay, &mut random));
        assert!(relay.settled());
    }

    #[test]
    fn stale_nonce_is_replaced() {
        let (mut relay, mut random) = relay();
        allocate(&mut relay, &mut random, 0, "203.0.113.1:50000");
        relay.permit(1_000, "198.51.100.9".parse().unwrap(), &mut random);
        refuse_due(&mut relay, 1_000, &mut random, stun::PERMIT, [4, 38]);
        let again = due(&mut relay, 1_000, &mut random, stun::PERMIT).remove(0);
        let again = Message::parse(&again).unwrap();
        assert_eq!(again.get(stun::NONCE), Some(&b"n2"[..]));
    }

    #[test]
    fn allocation_gone_from_the_server_is_asked_anew() {
        // Gone by itself while we ask to free it; gone when it is to live on.
        let (mut freed, mut random) = relay();
        allocate(&mut freed, &mut random, 0, "203.0.113.1:50000");
        freed.start(1_000, &mut random);
        refuse_due(&mut freed, 1_000, &mut random, stun::ALLOCATE, [4, 37]);
        refuse_due(&mut freed, 1_000, &mut random, stun::REFRESH, [4, 37]);
        allocate(&mut freed, &mut random, 1_000, "203.0.113.1:50001");

        let (mut kept, mut random) = relay();
        allocate(&mut kept, &mut random, 0, "203.0.113.1:50000");
        refuse_due(&mut kept, 400_000, &mut random, stun::REFRESH, [4, 37]);
        assert_eq!(kept.relayed(), None);
        allocate(&mut kept, &mut random, 400_000, "203.0.113.1:50001");
    }

    #[test]
    fn allocation_in_the_way_is_given_back_once_each_time() {
        let (mut relay, mut random) = relay();
        allocate(&mut relay, &mut random, 0, "203.0.113.1:50000");
        for (now, lingers) in [(1_000, false), (100_000, true), (200_000, true)] {
            relay.start(now, &mut random);
            refuse_due(&mut relay, now, &mut random, stun::ALLOCATE, [4, 37]);
            refuse_due(&mut relay, now, &mut random, stun::REFRESH, [4, 37]);
            if !lingers {
                allocate(&mut relay, &mut random, now, "203.0.113.1:50001");
                continue;
            }
            // coturn: still there for a second, longer if asked to drop it again.
            refuse_due(&mut relay, now, &mut random, stun::ALLOCATE, [4, 37]);
            for step in 0..24 {
                let mut asked = relay.tick(now + step * 50, &mut random);
                asked.retain(|one| Message::parse(one).unwrap().kind != stun::BINDING);
                assert_eq!(asked.len(), 0, "{step}");
            }
            allocate(&mut relay, &mut random, now + 1_200, "203.0.113.1:50001");
        }
    }

    #[test]
    fn another_network_cuts_every_wait_short() {
        // No answer yet, next try a second away.
        let (mut relay, mut random) = relay();
        for step in 0..100 {
            relay.tick(step * 50, &mut random);
        }
        // Same question: server may have given us something for it already.
        let mut last = Vec::new();
        let mut asked = |relay: &mut Relay, random: &mut Random, now| {
            let all = due(relay, now, random, stun::ALLOCATE);
            let same = all == last;
            last.clone_from(&all);
            (all.len(), same)
        };
        let quiet = (5_000..6_000)
            .step_by(50)
            .find(|now| asked(&mut relay, &mut random, *now).0 == 1)
            .unwrap()
            + 50;
        relay.moved(quiet, &mut random);
        assert_eq!(asked(&mut relay, &mut random, quiet), (1, true));
        assert_eq!(asked(&mut relay, &mut random, quiet).0, 0);

        // Given up for now.
        for step in 0..240 {
            relay.tick(quiet + step * 50, &mut random);
        }
        let quiet = quiet + 12_000;
        assert!(relay.anew_at.is_some());
        relay.moved(quiet, &mut random);
        assert_eq!(asked(&mut relay, &mut random, quiet), (1, false));

        // Nonce taken on one network, refused on the next.
        refuse_due(&mut relay, quiet + 200, &mut random, stun::ALLOCATE, [4, 1]);
        assert_eq!(asked(&mut relay, &mut random, quiet + 250).0, 1);
        relay.moved(quiet + 300, &mut random);
        refuse_due(
            &mut relay,
            quiet + 300,
            &mut random,
            stun::ALLOCATE,
            [4, 38],
        );
        allocate(&mut relay, &mut random, quiet + 350, "203.0.113.1:50001");
    }

    #[test]
    fn permission_is_asked_for_till_it_is_given() {
        let (mut relay, mut random) = relay();
        allocate(&mut relay, &mut random, 0, "203.0.113.1:50000");
        relay.permit(1_000, "198.51.100.9".parse().unwrap(), &mut random);
        for step in 20..600 {
            relay.tick(step * 50, &mut random);
        }
        let asked = (600..640)
            .map(|step| due(&mut relay, step * 50, &mut random, stun::PERMIT).len())
            .sum::<usize>();
        assert!(asked > 0);
    }

    #[test]
    fn lost_requests_go_again_then_all_starts_anew() {
        let (mut relay, mut random) = relay();
        let sent: usize = (0..202)
            .map(|step| due(&mut relay, step * 50, &mut random, stun::ALLOCATE).len())
            .sum();
        assert_eq!(sent, usize::try_from(TRIES).unwrap());
        assert!(relay.settled());
        let later = (202..320)
            .map(|step| due(&mut relay, step * 50, &mut random, stun::ALLOCATE).len())
            .sum::<usize>();
        assert!(later > 0);
    }

    #[test]
    fn allocation_and_permissions_are_kept_up() {
        let (mut relay, mut random) = relay();
        relay.permit(0, "198.51.100.9".parse().unwrap(), &mut random);
        relay.permit(0, "2001:db8::9".parse().unwrap(), &mut random);
        allocate(&mut relay, &mut random, 0, "203.0.113.1:50000");
        let mut permits = 0;
        let mut refreshes = 0;
        for second in 0..600 {
            let now = second * 1_000;
            for bytes in relay.tick(now, &mut random) {
                let asked = Message::parse(&bytes).unwrap();
                match asked.kind {
                    stun::PERMIT => {
                        assert!(asked.address(PEER).unwrap().is_ipv4());
                        permits += 1;
                    }
                    stun::REFRESH => refreshes += 1,
                    _ => {}
                }
                let ok = Builder::new(asked.kind | 0x100, asked.id)
                    .with(LIFETIME, &600_u32.to_be_bytes())
                    .signed(&key())
                    .done();
                relay.take(now, &ok, &mut random);
            }
        }
        // Server forgets after 300 and 600 s.
        assert_eq!((permits, refreshes), (5, 1));
        assert!(relay.relayed().is_some());
    }

    #[test]
    fn silent_port_is_kept_open() {
        let (mut relay, mut random) = relay();
        allocate(&mut relay, &mut random, 0, "203.0.113.1:50000");
        let mut asked = Vec::new();
        for second in 0..60 {
            for bytes in relay.tick(second * 1_000, &mut random) {
                let message = Message::parse(&bytes).unwrap();
                if message.kind == stun::BINDING {
                    asked.push(second);
                    let ok = Builder::new(BINDING_OK, message.id)
                        .with_address(MAPPED, "198.51.100.7:4000".parse().unwrap())
                        .done();
                    relay.take(second * 1_000, &ok, &mut random);
                }
            }
        }
        assert_eq!(asked, [1, 15, 30, 45]);
    }

    #[test]
    fn packets_are_wrapped_and_unwrapped() {
        let (mut relay, mut random) = relay();
        let peer: SocketAddr = "198.51.100.9:7000".parse().unwrap();
        assert!(relay.wrap(peer, b"x", &mut random).is_none());
        allocate(&mut relay, &mut random, 0, "203.0.113.1:50000");
        let sent = relay.wrap(peer, b"sound", &mut random).unwrap();
        let sent = Message::parse(&sent).unwrap();
        assert_eq!(
            (sent.address(PEER), sent.get(stun::PAYLOAD)),
            (Some(peer), Some(&b"sound"[..]))
        );
        assert!(relay
            .wrap("[2001:db8::9]:7".parse().unwrap(), b"x", &mut random)
            .is_none());
        let came = Builder::new(DATA, [3; 12])
            .with_address(PEER, peer)
            .with(stun::PAYLOAD, b"back")
            .done();
        assert_eq!(
            relay.take(0, &came, &mut random),
            Some((peer, &b"back"[..]))
        );
    }

    #[test]
    fn allocation_is_given_back() {
        let (mut relay, mut random) = relay();
        assert!(relay.close(0, &mut random).is_none());
        allocate(&mut relay, &mut random, 0, "203.0.113.1:50000");
        let last = relay.close(0, &mut random).unwrap();
        assert_eq!(Message::parse(&last).unwrap().number(LIFETIME), Some(0));
    }
}

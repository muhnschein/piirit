//! Sockets, clock and commands around [`Agent`].

use std::future::poll_fn;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use tokio::io::ReadBuf;
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{interval, Interval, MissedTickBehavior};

use crate::agent::{Agent, Out, State};
use crate::turn::Server;
use crate::Ms;

const TICK: Duration = Duration::from_millis(50);
/// Own address looked at this often: a route lookup, nothing sent.
const LOOK: Ms = 500;
/// Description waits this long for a relay address, and then for a second one.
const GATHER: Ms = 10_000;
const GATHER_MORE: Ms = 300;
/// Addresses offered beside that of phone's main network.
const OTHERS: usize = 4;
/// Over any packet of a call.
const PACKET: usize = 4_096;

/// What link tells app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Connection's state changed.
    State(State),
    /// Link is too weak for what goes over it, or no longer: own queue is full.
    Slow(bool),
    /// Phone is on another network: servers' logins may have run out ([`Link::servers`]).
    Moved,
    /// For call log; no addresses.
    Note(&'static str),
}

enum Command {
    Ours(String, oneshot::Sender<Option<String>>),
    Theirs(String, oneshot::Sender<Option<String>>),
    Candidate(String),
    Servers(String),
}

/// Connection of one call. Drop ends it and gives relay addresses back.
#[derive(Debug)]
pub struct Link {
    commands: mpsc::UnboundedSender<Command>,
}

impl Link {
    /// Open sockets, ask relay `servers` (core's JSON for `RTCPeerConnection`) for addresses.
    ///
    /// # Errors
    ///
    /// No socket, or no random bytes to sign with.
    pub async fn open(
        servers: &str,
        report: impl Fn(Event) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let seed = crate::random::seed()?;
        let four = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
        // Phone without IPv6: fine.
        let six = UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0)).await.ok();
        let inside = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        for socket in [Some(&four), six.as_ref(), Some(&inside)]
            .into_iter()
            .flatten()
        {
            socket.writable().await?;
        }
        let (commands, waiting) = mpsc::unbounded_channel();
        let mut runner = Runner {
            inside_at: inside.local_addr()?,
            four,
            six,
            inside,
            agent: Agent::new(seed),
            servers: Vec::new(),
            started: Instant::now(),
            looked: 0,
            relayed_at: None,
            had_network: false,
            ours: None,
            report,
        };
        runner.take_servers(servers);
        runner.look();
        tokio::spawn(runner.run(waiting));
        Ok(Self { commands })
    }

    async fn ask(
        &self,
        command: impl FnOnce(oneshot::Sender<Option<String>>) -> Command,
    ) -> Option<String> {
        let (reply, answer) = oneshot::channel();
        self.commands.send(command(reply)).ok()?;
        answer.await.ok().flatten()
    }

    /// Engine's description as other end is to get it, with our addresses, once we know them.
    /// `None`: engine gives no address to reach it at.
    pub async fn ours(&self, sdp: String) -> Option<String> {
        self.ask(|reply| Command::Ours(sdp, reply)).await
    }

    /// Their description as engine is to get it. `None`: not one.
    pub async fn theirs(&self, sdp: String) -> Option<String> {
        self.ask(|reply| Command::Theirs(sdp, reply)).await
    }

    fn tell(&self, command: Command) {
        // Link over: nothing to tell.
        drop(self.commands.send(command));
    }

    /// Address of theirs that came after their description (`candidate:...`).
    pub fn candidate(&self, line: String) {
        self.tell(Command::Candidate(line));
    }

    /// Relay servers anew, as in [`Self::open`].
    pub fn servers(&self, servers: String) {
        self.tell(Command::Servers(servers));
    }
}

enum Woken {
    Tick,
    Command(Option<Command>),
    Inside(usize, SocketAddr),
    Net(usize, SocketAddr),
}

struct Runner<F> {
    four: UdpSocket,
    six: Option<UdpSocket>,
    inside: UdpSocket,
    inside_at: SocketAddr,
    agent: Agent,
    servers: Vec<SocketAddr>,
    started: Instant,
    looked: Ms,
    relayed_at: Option<Ms>,
    had_network: bool,
    /// Engine's description, waiting for our addresses.
    ours: Option<(String, oneshot::Sender<Option<String>>)>,
    report: F,
}

/// Packet or nothing; an error is one lost packet.
fn poll_packet(
    socket: &UdpSocket,
    context: &mut Context<'_>,
    buffer: &mut [u8],
) -> Poll<(usize, SocketAddr)> {
    let mut read = ReadBuf::new(buffer);
    loop {
        match socket.poll_recv_from(context, &mut read) {
            Poll::Ready(Ok(from)) => return Poll::Ready((read.filled().len(), from)),
            Poll::Ready(Err(_)) => read.clear(),
            Poll::Pending => return Poll::Pending,
        }
    }
}

impl<F: Fn(Event)> Runner<F> {
    fn now(&self) -> Ms {
        Ms::try_from(self.started.elapsed().as_millis()).unwrap_or(Ms::MAX)
    }

    async fn run(mut self, mut commands: mpsc::UnboundedReceiver<Command>) {
        let mut ticks = interval(TICK);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut buffer = vec![0; PACKET];
        loop {
            let woken = self.woken(&mut ticks, &mut commands, &mut buffer).await;
            let now = self.now();
            match woken {
                Woken::Tick => {
                    if now.saturating_sub(self.looked) >= LOOK {
                        self.look();
                    }
                    self.agent.tick(now);
                    self.give_ours(now);
                }
                Woken::Inside(size, from) => {
                    if let Some(packet) = buffer.get(..size) {
                        self.agent.engine_sent(now, from, packet);
                    }
                }
                Woken::Net(size, from) => {
                    if let Some(packet) = buffer.get(..size) {
                        self.agent.net_sent(now, from, packet);
                    }
                }
                Woken::Command(Some(command)) => self.obey(now, command),
                Woken::Command(None) => break,
            }
            self.carry_out();
        }
        self.agent.close(self.now());
        self.carry_out();
    }

    async fn woken(
        &self,
        ticks: &mut Interval,
        commands: &mut mpsc::UnboundedReceiver<Command>,
        buffer: &mut [u8],
    ) -> Woken {
        poll_fn(|context| {
            if ticks.poll_tick(context).is_ready() {
                return Poll::Ready(Woken::Tick);
            }
            if let Poll::Ready(command) = commands.poll_recv(context) {
                return Poll::Ready(Woken::Command(command));
            }
            if let Poll::Ready((size, from)) = poll_packet(&self.inside, context, buffer) {
                return Poll::Ready(Woken::Inside(size, from));
            }
            for socket in std::iter::once(&self.four).chain(&self.six) {
                if let Poll::Ready((size, from)) = poll_packet(socket, context, buffer) {
                    return Poll::Ready(Woken::Net(size, from));
                }
            }
            Poll::Pending
        })
        .await
    }

    fn obey(&mut self, now: Ms, command: Command) {
        match command {
            Command::Ours(sdp, reply) => {
                self.ours = Some((sdp, reply));
                self.give_ours(now);
            }
            Command::Theirs(sdp, reply) => {
                let told = self.agent.theirs(now, &sdp, self.inside_at);
                // Asker gone: call over.
                drop(reply.send(told));
            }
            Command::Candidate(line) => self.agent.candidate(now, &line),
            Command::Servers(servers) => self.take_servers(&servers),
        }
    }

    fn take_servers(&mut self, json: &str) {
        let servers = servers(json);
        for server in &servers {
            if !self.servers.contains(&server.address) {
                self.servers.push(server.address);
            }
        }
        self.agent.servers(self.now(), servers);
    }

    fn look(&mut self) {
        let now = self.now();
        self.looked = now;
        let own: Vec<SocketAddr> = [Some(&self.four), self.six.as_ref()]
            .into_iter()
            .flatten()
            .filter_map(|socket| socket.local_addr().ok())
            .filter_map(|bound| {
                let ip = own_address(&self.servers, bound.is_ipv4())?;
                Some(SocketAddr::new(ip, bound.port()))
            })
            .collect();
        if self.agent.own(now, &own) {
            if self.had_network {
                (self.report)(Event::Moved);
            }
            self.had_network = true;
        }
    }

    /// IPv4 alone: phone has several IPv6 addresses a network, some of them meant to last.
    fn others(&self) -> Vec<SocketAddr> {
        let port = self.four.local_addr().map_or(0, |bound| bound.port());
        let table = std::fs::read_to_string("/proc/net/fib_trie").unwrap_or_default();
        let found = phone_addresses(&table).into_iter().take(OTHERS);
        found.map(|ip| SocketAddr::new(ip.into(), port)).collect()
    }

    fn give_ours(&mut self, now: Ms) {
        if self.agent.relayed() {
            self.relayed_at.get_or_insert(now);
        }
        let enough = self.agent.settled()
            || now >= GATHER
            || (self.relayed_at).is_some_and(|at| now.saturating_sub(at) >= GATHER_MORE);
        if !enough {
            return;
        }
        if let Some((sdp, reply)) = self.ours.take() {
            self.agent.others(self.others());
            drop(reply.send(self.agent.ours(now, &sdp)));
        }
    }

    fn carry_out(&mut self) {
        for out in self.agent.drain() {
            match out {
                Out::Net(to, packet) => {
                    let socket = if to.is_ipv4() {
                        Some(&self.four)
                    } else {
                        self.six.as_ref()
                    };
                    // No network, or no room: lost, as on the way.
                    socket.and_then(|socket| socket.try_send_to(&packet, to).ok());
                }
                Out::Engine(packet) => {
                    if let Some(engine) = self.agent.engine() {
                        self.inside.try_send_to(&packet, engine).ok();
                    }
                }
                Out::State(state) => (self.report)(Event::State(state)),
                Out::Slow(slow) => (self.report)(Event::Slow(slow)),
                Out::Note(note) => (self.report)(Event::Note(note)),
            }
        }
    }
}

/// Address phone sends from: kernel's own choice, asked without sending. Towards a relay server,
/// else towards anywhere (documentation addresses, RFC 5737, 3849).
fn own_address(servers: &[SocketAddr], four: bool) -> Option<IpAddr> {
    let (any, far): (IpAddr, IpAddr) = if four {
        (
            Ipv4Addr::UNSPECIFIED.into(),
            Ipv4Addr::new(192, 0, 2, 1).into(),
        )
    } else {
        (
            Ipv6Addr::UNSPECIFIED.into(),
            Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1).into(),
        )
    };
    let far = SocketAddr::new(far, 9);
    let mut targets: Vec<SocketAddr> = servers.to_vec();
    targets.retain(|to| to.is_ipv4() == four);
    targets.push(far);
    targets.into_iter().find_map(|to| {
        let socket = std::net::UdpSocket::bind((any, 0)).ok()?;
        socket.connect(to).ok()?;
        let ip = socket.local_addr().ok()?.ip();
        (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
    })
}

/// Phone's own private IPv4 addresses in kernel's routing table (`/proc/net/fib_trie`). No public
/// one: beside a VPN nobody wants it told. `getifaddrs` would be `unsafe`, or a crate more.
fn phone_addresses(table: &str) -> Vec<Ipv4Addr> {
    let mut found = Vec::new();
    let mut last = None;
    for line in table.lines().map(str::trim) {
        if let Some(address) = line.strip_prefix("|-- ") {
            last = address.parse::<Ipv4Addr>().ok();
        } else if line == "/32 host LOCAL" {
            let usable = last.filter(Ipv4Addr::is_private);
            found.extend(usable.filter(|ip| !found.contains(ip)));
        }
    }
    found
}

/// Relay servers over UDP in core's JSON: `[{"urls": ["turn:IP:PORT"], "username", "credential"}]`.
fn servers(json: &str) -> Vec<Server> {
    let parsed: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let text = |entry: &serde_json::Value, name: &str| {
        entry
            .get(name)
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_owned()
    };
    let mut found = Vec::new();
    for entry in parsed.as_array().into_iter().flatten() {
        let urls = entry.get("urls");
        let many = urls.and_then(|urls| urls.as_array()).into_iter().flatten();
        for url in many.chain(urls).filter_map(|url| url.as_str()) {
            let Some(rest) = url.strip_prefix("turn:") else {
                continue;
            };
            let (address, options) = rest.split_once('?').unwrap_or((rest, ""));
            if let (Ok(address), false) = (address.parse(), options.contains("transport=tcp")) {
                found.push(Server {
                    address,
                    user: text(entry, "username"),
                    password: text(entry, "credential"),
                });
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

    use md5::Digest as _;

    use super::*;
    use crate::stun::{self, Builder, Message};

    #[test]
    fn every_address_of_the_phone_is_found() {
        let table = "\
Main:
  +-- 0.0.0.0/0 3 0 5
     |-- 0.0.0.0
        /0 universe UNICAST
     +-- 192.168.1.0/24 2 0 2
        |-- 192.168.1.0
           /24 link UNICAST
        |-- 192.168.1.7
           /32 host LOCAL
        |-- 192.168.1.255
           /32 link BROADCAST
     |-- 10.8.0.3
        /32 host LOCAL
     |-- 169.254.3.3
        /32 host LOCAL
     |-- 203.0.113.9
        /32 host LOCAL
     |-- 127.0.0.1
        /32 host LOCAL
Local:
     |-- 192.168.1.7
        /32 host LOCAL
";
        let found = phone_addresses(table);
        assert_eq!(found, [[192, 168, 1, 7], [10, 8, 0, 3]].map(Ipv4Addr::from));
        // Kernel's own words are as above.
        let here = phone_addresses(&std::fs::read_to_string("/proc/net/fib_trie").unwrap());
        if let Some(IpAddr::V4(own)) = own_address(&[], true) {
            assert!(here.contains(&own) || !own.is_private());
        }
    }

    #[test]
    fn core_servers_are_read() {
        let json = r#"[{"urls":["turn:203.0.113.1:3478","turn:[2001:db8::1]:3478","turn:name:1"],
            "username":"u","credential":"c"},
            {"urls":"turn:203.0.113.2:3478?transport=udp"},
            {"urls":["turn:203.0.113.3:3478?transport=tcp","stun:203.0.113.4:3478"]}]"#;
        let found = servers(json);
        let addresses: Vec<String> = found.iter().map(|one| one.address.to_string()).collect();
        assert_eq!(
            addresses,
            ["203.0.113.1:3478", "[2001:db8::1]:3478", "203.0.113.2:3478"]
        );
        assert_eq!(
            (found[1].user.as_str(), found[1].password.as_str()),
            ("u", "c")
        );
        assert!(servers("no").is_empty() && servers("{}").is_empty());
    }

    /// Engine's socket, and its checks over it.
    struct Engine {
        socket: UdpSocket,
        login: (&'static str, &'static str),
    }

    impl Engine {
        async fn new(login: (&'static str, &'static str)) -> Self {
            let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            Self { socket, login }
        }

        fn describe(&self) -> String {
            format!(
                "v=0\r\na=ice-ufrag:{}\r\na=ice-pwd:{}\r\nm=audio 9 X 1\r\n\
                 a=candidate:0 1 UDP 1 127.0.0.1 {} typ host\r\n",
                self.login.0,
                self.login.1,
                self.socket.local_addr().unwrap().port()
            )
        }

        /// Checks, then says `word` till it hears `other`.
        async fn talk(&self, theirs: &str, them: (&str, &str), word: &[u8], other: &[u8]) {
            let app = theirs
                .lines()
                .find_map(|line| line.split_once(" 127.0.0.1 "))
                .and_then(|(_, rest)| rest.split(' ').next()?.parse::<u16>().ok())
                .unwrap();
            self.socket
                .connect((Ipv4Addr::LOCALHOST, app))
                .await
                .unwrap();
            let check = Builder::new(stun::BINDING, [7; 12])
                .with(
                    stun::USERNAME,
                    format!("{}:{}", them.0, self.login.0).as_bytes(),
                )
                .with(stun::USE_CANDIDATE, &[])
                .signed(them.1.as_bytes())
                .checked();
            let mut buffer = [0; PACKET];
            let mut ticks = interval(Duration::from_millis(20));
            loop {
                tokio::select! {
                    _ = ticks.tick() => {
                        self.socket.send(&check).await.unwrap();
                        self.socket.send(word).await.unwrap();
                    }
                    size = self.socket.recv(&mut buffer) => {
                        if buffer[..size.unwrap()] == *other {
                            self.socket.send(word).await.unwrap();
                            return;
                        }
                    }
                }
            }
        }
    }

    type Heard = mpsc::UnboundedReceiver<Event>;

    async fn open(servers: &str) -> (Link, Heard) {
        let (tell, heard) = mpsc::unbounded_channel();
        let link = Link::open(servers, move |event| drop(tell.send(event)))
            .await
            .unwrap();
        (link, heard)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn two_engines_talk_through_real_sockets() {
        let (ours, theirs) = (("aaaa", "password-of-ours"), ("bbbb", "password-of-theirs"));
        let (here, there) = (Engine::new(ours).await, Engine::new(theirs).await);
        let ((near, mut states), (far, _)) = (open("[]").await, open("[]").await);

        let offer = near.ours(here.describe()).await.unwrap();
        let engine_at = here.socket.local_addr().unwrap().port().to_string();
        assert!(
            !offer.contains(&engine_at) && offer.contains(" typ host"),
            "{offer}"
        );
        let outbound = far.theirs(offer).await.unwrap();
        let answer = far.ours(there.describe()).await.unwrap();
        let inbound = near.theirs(answer).await.unwrap();

        let talk = async {
            tokio::join!(
                here.talk(&inbound, theirs, b"\x80 from here", b"\x80 from there"),
                there.talk(&outbound, ours, b"\x80 from there", b"\x80 from here"),
            )
        };
        tokio::time::timeout(Duration::from_secs(20), talk)
            .await
            .expect("no way found");
        loop {
            let event = states.recv().await.unwrap();
            assert_ne!(event, Event::Moved, "first network is no other network");
            if event == Event::State(State::Connected) {
                break;
            }
        }
        // Ended: nothing more to tell, nobody left to ask.
        drop(near);
        while states.recv().await.is_some() {}
    }

    #[tokio::test]
    async fn description_waits_for_the_relay_and_no_longer_than_it_takes() {
        let relay = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = relay.local_addr().unwrap().port();
        let silent = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let other = silent.local_addr().unwrap().port();
        let servers = format!(
            r#"[{{"urls":["turn:127.0.0.1:{port}","turn:127.0.0.1:{other}"],"username":"u","credential":"c"}}]"#
        );
        let engine = Engine::new(("aaaa", "password-of-ours")).await;
        let (link, _heard) = open(&servers).await;
        let asked = link.ours(engine.describe());
        tokio::pin!(asked);
        let mut buffer = [0; PACKET];
        let ask = loop {
            let (size, from) = relay.recv_from(&mut buffer).await.unwrap();
            let message = Message::parse(&buffer[..size]).unwrap();
            if message.kind == stun::ALLOCATE {
                break (message.id, from);
            }
        };
        assert!(
            tokio::time::timeout(Duration::from_millis(150), &mut asked)
                .await
                .is_err(),
            "description left without the relay's address"
        );
        let (id, from) = ask;
        let grant = Builder::new(stun::ALLOCATE | 0x100, id)
            .with_address(stun::RELAYED, "203.0.113.9:5000".parse().unwrap())
            .with_address(stun::MAPPED, from)
            .signed(&md5::Md5::digest("u::c"))
            .done();
        relay.send_to(&grant, from).await.unwrap();
        let told = tokio::time::timeout(Duration::from_secs(5), asked).await;
        assert!(told
            .unwrap()
            .unwrap()
            .contains("203.0.113.9 5000 typ relay"));
    }

    #[tokio::test]
    async fn nothing_but_an_engine_within_reach_will_do() {
        let (link, _heard) = open("[]").await;
        let sdp = "v=0\r\na=ice-ufrag:a\r\na=ice-pwd:b\r\nm=audio 9 X 1\r\n";
        assert_eq!(link.ours(sdp.to_owned()).await, None);
        assert_eq!(link.theirs("no".to_owned()).await, None);
    }
}

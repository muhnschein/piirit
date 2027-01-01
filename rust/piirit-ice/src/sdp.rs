//! Lines of a session description ICE lives by. Rest is passed on as it is.

use std::net::{IpAddr, SocketAddr};

/// Name and password one end signs its checks with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Login {
    pub(crate) name: String,
    pub(crate) password: String,
}

/// Address an end may be reached at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub(crate) address: SocketAddr,
    /// On a relay server.
    pub(crate) relayed: bool,
}

/// Login of description, if it has one.
pub(crate) fn login(sdp: &str) -> Option<Login> {
    let value = |name: &str| {
        sdp.lines()
            .find_map(|line| line.trim_end().strip_prefix(name))
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    Some(Login {
        name: value("a=ice-ufrag:")?,
        password: value("a=ice-pwd:")?,
    })
}

/// One candidate line, `a=` or not. UDP, first component, plain address; else none (`.local`
/// name: that end's own check shows its address).
pub(crate) fn candidate(line: &str) -> Option<Candidate> {
    let line = line.trim();
    let line = line.strip_prefix("a=").unwrap_or(line);
    let mut words = line.strip_prefix("candidate:")?.split_ascii_whitespace();
    let (component, transport) = (words.nth(1)?, words.next()?);
    if component != "1" || !transport.eq_ignore_ascii_case("udp") {
        return None;
    }
    let ip: IpAddr = words.nth(1)?.parse().ok()?;
    let port: u16 = words.next()?.parse().ok()?;
    let relayed = words.nth(1)? == "relay";
    Some(Candidate {
        address: SocketAddr::new(ip, port),
        relayed,
    })
}

/// Candidates of description.
pub(crate) fn candidates(sdp: &str) -> Vec<Candidate> {
    let mut found: Vec<Candidate> = Vec::new();
    for one in sdp.lines().filter_map(candidate) {
        if !found.contains(&one) {
            found.push(one);
        }
    }
    found
}

/// Description without engine's addresses inside the phone, which are for app alone.
#[must_use]
pub fn without_loopback(sdp: &str) -> String {
    sdp.split_inclusive('\n')
        .filter(|line| !candidate(line).is_some_and(|one| one.address.ip().is_loopback()))
        .collect()
}

/// Description with `lines` as its only candidates, in first media section: all share one
/// transport (BUNDLE).
pub(crate) fn with_candidates(sdp: &str, lines: &[String]) -> String {
    let mut out = String::with_capacity(sdp.len().saturating_add(512));
    let mut media = 0_u32;
    let mut put = false;
    let add = |out: &mut String| {
        for line in lines {
            out.push_str("a=candidate:");
            out.push_str(line);
            out.push_str("\r\n");
        }
    };
    for line in sdp
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
    {
        if line.starts_with("a=candidate:") || line == "a=end-of-candidates" {
            continue;
        }
        if line.starts_with("m=") {
            media = media.saturating_add(1);
            if media == 2 {
                add(&mut out);
                put = true;
            }
        }
        out.push_str(line);
        out.push_str("\r\n");
    }
    if media > 0 && !put {
        add(&mut out);
    }
    out
}

/// Candidate line without its `candidate:`.
pub(crate) fn line(place: usize, address: SocketAddr, kind: Kind) -> String {
    // RFC 8445 5.1.2.1: type, then order, then component.
    let weight: u32 = match kind {
        Kind::Host => 126,
        Kind::Mapped(_) => 100,
        Kind::Relayed(_) => 2,
    };
    let order = 65_535_u32.saturating_sub(u32::try_from(place).unwrap_or(65_535));
    let priority = (weight << 24) | (order << 8) | 255;
    let (ip, port) = (address.ip(), address.port());
    let head = format!(
        "{} 1 UDP {priority} {ip} {port} typ",
        place.saturating_add(1)
    );
    let base = |base: SocketAddr| format!("raddr {} rport {}", base.ip(), base.port());
    match kind {
        Kind::Host => format!("{head} host"),
        Kind::Mapped(from) => format!("{head} srflx {}", base(from)),
        Kind::Relayed(from) => format!("{head} relay {}", base(from)),
    }
}

/// Where a candidate of ours comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Host,
    /// Our router's outside, of this address.
    Mapped(SocketAddr),
    /// On a relay server, which sees us at this address.
    Relayed(SocketAddr),
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

    use super::*;

    const SDP: &str = "v=0\r\no=- 1 1 IN IP4 0.0.0.0\r\ns=-\r\na=group:BUNDLE 0 1\r\n\
m=audio 9 UDP/TLS/RTP/SAVPF 109\r\nc=IN IP4 0.0.0.0\r\n\
a=candidate:0 1 UDP 2122252543 192.168.1.5 4000 typ host\r\n\
a=candidate:0 2 UDP 2122252542 192.168.1.5 4001 typ host\r\n\
a=candidate:1 1 TCP 2105524479 192.168.1.5 9 typ host tcptype active\r\n\
a=candidate:2 1 udp 92216831 2001:db8::4 5000 typ relay raddr 0.0.0.0 rport 0\r\n\
a=candidate:3 1 UDP 2122252543 abc.local 4002 typ host\r\n\
a=end-of-candidates\r\na=ice-pwd:secret\r\na=ice-ufrag:name\r\na=mid:0\r\n\
m=video 9 UDP/TLS/RTP/SAVPF 120\r\n\
a=candidate:0 1 UDP 2122252543 192.168.1.5 4000 typ host\r\na=ice-pwd:secret\r\na=ice-ufrag:name\r\na=mid:1\r\n";

    #[test]
    fn login_and_candidates_are_read() {
        let found = login(SDP).unwrap();
        assert_eq!(
            (found.name.as_str(), found.password.as_str()),
            ("name", "secret")
        );
        let found = candidates(SDP);
        let plain: Vec<(String, bool)> = found
            .iter()
            .map(|one| (one.address.to_string(), one.relayed))
            .collect();
        assert_eq!(
            plain,
            [
                ("192.168.1.5:4000".to_owned(), false),
                ("[2001:db8::4]:5000".to_owned(), true)
            ]
        );
        assert_eq!(login("v=0\r\n"), None);
    }

    #[test]
    fn candidates_are_replaced_and_nothing_else() {
        let ours = ["A".to_owned(), "B".to_owned()];
        let out = with_candidates(SDP, &ours);
        let want: String = SDP
            .split_inclusive("\r\n")
            .filter(|line| !line.contains("candidate"))
            .flat_map(|line| {
                let first = line
                    .starts_with("m=video")
                    .then_some("a=candidate:A\r\na=candidate:B\r\n");
                first.into_iter().chain([line])
            })
            .collect();
        assert_eq!(out, want);
        let one = with_candidates("v=0\nm=audio 9 X 1\na=mid:0\n", &ours);
        assert_eq!(
            one,
            "v=0\r\nm=audio 9 X 1\r\na=mid:0\r\na=candidate:A\r\na=candidate:B\r\n"
        );
    }

    #[test]
    fn lines_written_are_read_back() {
        let at: SocketAddr = "198.51.100.4:77".parse().unwrap();
        let six: SocketAddr = "[2001:db8::4]:78".parse().unwrap();
        let written = [
            (at, Kind::Host),
            (six, Kind::Mapped(at)),
            (at, Kind::Relayed(six)),
        ];
        for (place, (address, kind)) in written.into_iter().enumerate() {
            let read = candidate(&format!("a=candidate:{}", line(place, address, kind))).unwrap();
            assert_eq!(read.address, address);
            assert_eq!(read.relayed, matches!(kind, Kind::Relayed(_)));
        }
        assert!(line(0, at, Kind::Host).starts_with("1 1 UDP 2130706431 "));
    }

    proptest::proptest! {
        #[test]
        fn any_text_is_survived(text in "\\PC*", words in "candidate:[ 0-9a-z.:]{0,60}") {
            let _ = (login(&text), candidates(&text), candidate(&words));
            let _ = with_candidates(&text, &[]);
        }
    }
}

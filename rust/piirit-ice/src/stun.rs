//! STUN messages (RFC 8489), and attributes ICE and TURN add.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use hmac::{Hmac, Mac};
use sha1::Sha1;

const MAGIC: [u8; 4] = [0x21, 0x12, 0xa4, 0x42];
const HEAD: usize = 20;
/// Integrity attribute with its head.
const SIGNATURE: usize = 24;

pub(crate) const BINDING: u16 = 0x0001;
pub(crate) const BINDING_OK: u16 = 0x0101;
pub(crate) const ALLOCATE: u16 = 0x0003;
pub(crate) const REFRESH: u16 = 0x0004;
pub(crate) const PERMIT: u16 = 0x0008;
pub(crate) const SEND: u16 = 0x0016;
pub(crate) const DATA: u16 = 0x0017;
const OK_BITS: u16 = 0x0100;
const ERROR_BITS: u16 = 0x0110;

pub(crate) const USERNAME: u16 = 0x0006;
const INTEGRITY: u16 = 0x0008;
pub(crate) const ERROR: u16 = 0x0009;
/// Of relay address wanted (RFC 8656).
pub(crate) const FAMILY: u16 = 0x0017;
pub(crate) const LIFETIME: u16 = 0x000d;
pub(crate) const PEER: u16 = 0x0012;
pub(crate) const PAYLOAD: u16 = 0x0013;
pub(crate) const REALM: u16 = 0x0014;
pub(crate) const NONCE: u16 = 0x0015;
pub(crate) const RELAYED: u16 = 0x0016;
pub(crate) const TRANSPORT: u16 = 0x0019;
pub(crate) const MAPPED: u16 = 0x0020;
pub(crate) const PRIORITY: u16 = 0x0024;
pub(crate) const USE_CANDIDATE: u16 = 0x0025;
const FINGERPRINT: u16 = 0x8028;
pub(crate) const CONTROLLED: u16 = 0x8029;
pub(crate) const CONTROLLING: u16 = 0x802a;

/// Transaction id.
pub(crate) type Id = [u8; 12];

/// STUN, not DTLS or SRTP (RFC 7983).
pub(crate) fn is_stun(packet: &[u8]) -> bool {
    packet.len() >= HEAD
        && packet.first().is_some_and(|&b| b < 4)
        && packet.get(4..8) == Some(&MAGIC)
}

/// Parsed message; attributes before signature only, as nothing after it counts.
#[derive(Debug)]
pub(crate) struct Message<'a> {
    pub(crate) kind: u16,
    pub(crate) id: Id,
    attributes: Vec<(u16, &'a [u8])>,
    /// Bytes signed, and signature.
    signed: Option<(&'a [u8], &'a [u8])>,
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let two = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes(two.try_into().ok()?))
}

impl<'a> Message<'a> {
    pub(crate) fn parse(packet: &'a [u8]) -> Option<Self> {
        if !is_stun(packet) {
            return None;
        }
        let length = usize::from(u16_at(packet, 2)?);
        if packet.len() != HEAD.checked_add(length)? || length % 4 != 0 {
            return None;
        }
        let mut message = Self {
            kind: u16_at(packet, 0)?,
            id: packet.get(8..HEAD)?.try_into().ok()?,
            attributes: Vec::new(),
            signed: None,
        };
        let mut at = HEAD;
        while at < packet.len() {
            let name = u16_at(packet, at)?;
            let size = usize::from(u16_at(packet, at.checked_add(2)?)?);
            let start = at.checked_add(4)?;
            let end = start.checked_add(size)?;
            let value = packet.get(start..end)?;
            if name == INTEGRITY {
                if size != 20 {
                    return None;
                }
                message.signed = Some((packet.get(..at)?, value));
                break;
            }
            message.attributes.push((name, value));
            at = end.checked_next_multiple_of(4)?;
        }
        Some(message)
    }

    pub(crate) fn get(&self, name: u16) -> Option<&'a [u8]> {
        self.attributes
            .iter()
            .find_map(|(found, value)| (*found == name).then_some(*value))
    }

    pub(crate) fn text(&self, name: u16) -> Option<&'a str> {
        self.get(name)
            .and_then(|value| std::str::from_utf8(value).ok())
    }

    pub(crate) fn number(&self, name: u16) -> Option<u32> {
        Some(u32::from_be_bytes(self.get(name)?.try_into().ok()?))
    }

    pub(crate) fn address(&self, name: u16) -> Option<SocketAddr> {
        unmask(self.get(name)?, &self.id)
    }

    /// Error code, 0 without one.
    pub(crate) fn error(&self) -> u16 {
        match self.get(ERROR) {
            Some([_, _, class, number, ..]) => u16::from(*class)
                .saturating_mul(100)
                .saturating_add(u16::from(*number)),
            _ => 0,
        }
    }

    pub(crate) fn is_ok(&self, request: u16) -> bool {
        self.kind == request | OK_BITS
    }

    pub(crate) fn is_error(&self, request: u16) -> bool {
        self.kind == request | ERROR_BITS
    }

    /// Signed with `key`.
    pub(crate) fn proves(&self, key: &[u8]) -> bool {
        let Some((bytes, signature)) = self.signed else {
            return false;
        };
        hash(key, bytes).is_some_and(|mac| mac.verify_slice(signature).is_ok())
    }
}

/// HMAC over `bytes` as if signature were message's last attribute.
fn hash(key: &[u8], bytes: &[u8]) -> Option<Hmac<Sha1>> {
    let length = bytes.len().checked_sub(HEAD)?.checked_add(SIGNATURE)?;
    let mut mac = <Hmac<Sha1> as Mac>::new_from_slice(key).ok()?;
    mac.update(bytes.get(..2)?);
    mac.update(&u16::try_from(length).ok()?.to_be_bytes());
    mac.update(bytes.get(4..)?);
    Some(mac)
}

fn mask(id: &Id) -> impl Iterator<Item = u8> + '_ {
    MAGIC.iter().chain(id).copied()
}

fn unmask(value: &[u8], id: &Id) -> Option<SocketAddr> {
    let family = *value.get(1)?;
    let port = u16_at(value, 2)? ^ u16::from_be_bytes([0x21, 0x12]);
    let plain: Vec<u8> = value
        .get(4..)?
        .iter()
        .zip(mask(id))
        .map(|(a, b)| a ^ b)
        .collect();
    let ip = match family {
        1 => IpAddr::from(<[u8; 4]>::try_from(plain).ok()?),
        2 => IpAddr::from(<[u8; 16]>::try_from(plain).ok()?),
        _ => return None,
    };
    Some(SocketAddr::new(ip, port))
}

/// Message under construction.
#[derive(Debug)]
pub(crate) struct Builder {
    id: Id,
    bytes: Vec<u8>,
}

impl Builder {
    pub(crate) fn new(kind: u16, id: Id) -> Self {
        let mut bytes = Vec::with_capacity(128);
        bytes.extend_from_slice(&kind.to_be_bytes());
        bytes.extend_from_slice(&[0, 0]);
        bytes.extend_from_slice(&MAGIC);
        bytes.extend_from_slice(&id);
        Self { id, bytes }
    }

    /// Attribute. Over 64 kB: left out.
    pub(crate) fn with(mut self, name: u16, value: &[u8]) -> Self {
        let Ok(size) = u16::try_from(value.len()) else {
            return self;
        };
        self.bytes.extend_from_slice(&name.to_be_bytes());
        self.bytes.extend_from_slice(&size.to_be_bytes());
        self.bytes.extend_from_slice(value);
        let padded = self.bytes.len().next_multiple_of(4);
        self.bytes.resize(padded, 0);
        self
    }

    pub(crate) fn with_address(self, name: u16, address: SocketAddr) -> Self {
        let port = address.port() ^ u16::from_be_bytes([0x21, 0x12]);
        let (family, ip) = match address.ip() {
            IpAddr::V4(ip) => (1, ip.octets().to_vec()),
            IpAddr::V6(ip) => (2, ip.octets().to_vec()),
        };
        let mut value = vec![0, family];
        value.extend_from_slice(&port.to_be_bytes());
        value.extend(ip.iter().zip(mask(&self.id)).map(|(a, b)| a ^ b));
        self.with(name, &value)
    }

    pub(crate) fn signed(self, key: &[u8]) -> Self {
        match hash(key, &self.bytes) {
            Some(mac) => self.with(INTEGRITY, &mac.finalize().into_bytes()),
            None => self,
        }
    }

    /// With checksum libwebrtc asks for in ICE checks.
    pub(crate) fn checked(mut self) -> Vec<u8> {
        self.measure(8);
        let sum = crc32(&self.bytes) ^ 0x5354_554e;
        self.with(FINGERPRINT, &sum.to_be_bytes()).done()
    }

    pub(crate) fn done(mut self) -> Vec<u8> {
        self.measure(0);
        self.bytes
    }

    fn measure(&mut self, more: usize) {
        let length = self.bytes.len().saturating_sub(HEAD).saturating_add(more);
        let length = u16::try_from(length).unwrap_or(u16::MAX).to_be_bytes();
        for (to, from) in self.bytes.iter_mut().skip(2).zip(length) {
            *to = from;
        }
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0, |sum, &byte| {
        (0..8).fold(sum ^ u32::from(byte), |sum, _| {
            (sum >> 1) ^ (0xedb8_8320 & (sum & 1).wrapping_neg())
        })
    })
}

/// Address another end may be reached at.
pub(crate) fn usable(address: SocketAddr) -> bool {
    let ip = address.ip();
    let odd = match ip {
        IpAddr::V4(ip) => ip == Ipv4Addr::BROADCAST || ip.is_link_local(),
        // fe80::/10: no use without its interface.
        IpAddr::V6(ip) => ip.segments().first().is_some_and(|s| s & 0xffc0 == 0xfe80) || mapped(ip),
    };
    !(address.port() == 0 || ip.is_loopback() || ip.is_multicast() || ip.is_unspecified() || odd)
}

/// IPv4 inside IPv6: would slip past IPv4's rules.
fn mapped(ip: Ipv6Addr) -> bool {
    ip.to_ipv4_mapped().is_some()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

    use super::*;

    /// RFC 5769, 2.1: request with long and short attributes, password below.
    const SAMPLE: &[u8] = b"\x00\x01\x00\x58\x21\x12\xa4\x42\xb7\xe7\xa7\x01\xbc\x34\xd6\x86\xfa\x87\xdf\xae\
\x80\x22\x00\x10STUN test client\x00\x24\x00\x04\x6e\x00\x01\xff\x80\x29\x00\x08\x93\x2f\xf9\xb1\x51\x26\x3b\x36\
\x00\x06\x00\x09\x65\x76\x74\x6a\x3a\x68\x36\x76\x59\x20\x20\x20\x00\x08\x00\x14\x9a\xea\xa7\x0c\xbf\xd8\xcb\x56\
\x78\x1e\xf2\xb5\xb2\xd3\xf2\x49\xc1\xb5\x71\xa2\x80\x28\x00\x04\xe5\x7a\x3b\xcf";
    const PASSWORD: &[u8] = b"VOkJxbRl1RmTxUk/WvJxBt";

    #[test]
    fn rfc_sample_request_is_read_and_proven() {
        let message = Message::parse(SAMPLE).unwrap();
        assert_eq!(message.kind, BINDING);
        assert_eq!(message.text(USERNAME), Some("evtj:h6vY"));
        assert_eq!(message.number(PRIORITY), Some(0x6e00_01ff));
        assert!(message.proves(PASSWORD));
        assert!(!message.proves(b"other"));
        let mut bent = SAMPLE.to_vec();
        bent[45] ^= 1;
        assert!(!Message::parse(&bent).unwrap().proves(PASSWORD));
    }

    #[test]
    fn checksum_matches_rfc_sample() {
        let head = &SAMPLE[..SAMPLE.len() - 8];
        assert_eq!(crc32(head) ^ 0x5354_554e, 0xe57a_3bcf);
    }

    /// RFC 5769, 2.2 and 2.3.
    #[test]
    fn rfc_sample_addresses_are_read() {
        let id: Id = SAMPLE[8..20].try_into().unwrap();
        let four = b"\x00\x01\xa1\x47\xe1\x12\xa6\x43";
        assert_eq!(unmask(four, &id), Some("192.0.2.1:32853".parse().unwrap()));
        let six =
            b"\x00\x02\xa1\x47\x01\x13\xa9\xfa\xa5\xd3\xf1\x79\xbc\x25\xf4\xb5\xbe\xd2\xb9\xd9";
        let address = "[2001:db8:1234:5678:11:2233:4455:6677]:32853"
            .parse()
            .unwrap();
        assert_eq!(unmask(six, &id), Some(address));
    }

    #[test]
    fn what_is_built_reads_back() {
        for address in ["192.0.2.1:9", "[2001:db8::7]:65535"] {
            let address: SocketAddr = address.parse().unwrap();
            let bytes = Builder::new(BINDING_OK, [7; 12])
                .with(USERNAME, b"abcde")
                .with_address(MAPPED, address)
                .signed(b"key")
                .checked();
            let message = Message::parse(&bytes).unwrap();
            assert!(message.proves(b"key") && message.is_ok(BINDING));
            assert_eq!(message.text(USERNAME), Some("abcde"));
            assert_eq!(message.address(MAPPED), Some(address));
            let (rest, sum) = bytes.split_at(bytes.len() - 4);
            let counted = crc32(&rest[..rest.len() - 4]) ^ 0x5354_554e;
            assert_eq!(counted.to_be_bytes(), sum);
        }
    }

    #[test]
    fn nothing_after_the_signature_counts() {
        let bytes = Builder::new(BINDING, [1; 12])
            .signed(b"key")
            .with(USE_CANDIDATE, &[])
            .done();
        let message = Message::parse(&bytes).unwrap();
        assert!(message.proves(b"key"));
        assert_eq!(message.get(USE_CANDIDATE), None);
    }

    #[test]
    fn addresses_of_no_other_end_are_refused() {
        for bad in [
            "127.0.0.1:5",
            "0.0.0.0:5",
            "255.255.255.255:5",
            "224.0.0.1:5",
            "169.254.1.1:5",
            "10.0.0.1:0",
            "[::1]:5",
            "[::]:5",
            "[ff02::1]:5",
            "[fe80::1]:5",
            "[::ffff:127.0.0.1]:5",
        ] {
            assert!(!usable(bad.parse().unwrap()), "{bad}");
        }
        for good in ["192.168.1.2:5", "203.0.113.9:1", "[2001:db8::1]:5"] {
            assert!(usable(good.parse().unwrap()), "{good}");
        }
    }

    proptest::proptest! {
        #[test]
        fn any_bytes_are_survived(mut bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..200)) {
            let _ = Message::parse(&bytes);
            if bytes.len() >= HEAD {
                bytes.truncate(bytes.len() / 4 * 4);
                let length = u16::try_from(bytes.len() - HEAD).unwrap().to_be_bytes();
                bytes[0] &= 3;
                bytes[2..4].copy_from_slice(&length);
                bytes[4..8].copy_from_slice(&MAGIC);
                if let Some(message) = Message::parse(&bytes) {
                    let _ = (message.address(MAPPED), message.error(), message.proves(b"k"), message.number(LIFETIME));
                }
            }
        }
    }
}

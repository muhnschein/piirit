//! Loopback host as a page talks: tests play page's side over a socket.

#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]

use std::io::{Read, Write};
use std::time::Duration;

/// Connect as engine does: `*.localhost` is loopback (test box's resolver may not know it).
pub fn dial(authority: &str) -> std::io::Result<std::net::TcpStream> {
    match authority.rsplit_once(':') {
        Some((host, port)) if host.ends_with(".localhost") => {
            std::net::TcpStream::connect(format!("127.0.0.1:{port}"))
        }
        _ => std::net::TcpStream::connect(authority),
    }
}

/// One request, whole answer. `Err`: nothing listening.
pub fn ask(authority: &str, head: &str, body: &[u8]) -> Result<String, String> {
    let mut stream = dial(authority).map_err(|err| format!("connect: {err}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .map_err(|err| err.to_string())?;
    stream
        .write_all(head.as_bytes())
        .map_err(|err| format!("write: {err}"))?;
    stream
        .write_all(body)
        .map_err(|err| format!("write-body: {err}"))?;
    let mut answer = Vec::new();
    stream
        .read_to_end(&mut answer)
        .map_err(|err| format!("read: {err}"))?;
    Ok(String::from_utf8_lossy(&answer).into_owned())
}

pub fn get_as(authority: &str, host: &str, path: &str) -> String {
    ask(
        authority,
        &format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"),
        &[],
    )
    .unwrap_or_else(|err| err)
}

pub fn get(authority: &str, path: &str) -> String {
    get_as(authority, authority, path)
}

/// POST as bridge sends: text as-is.
pub fn post(authority: &str, path: &str, body: &str) -> String {
    ask(
        authority,
        &format!(
            "POST {path} HTTP/1.1\r\nHost: {authority}\r\n\
             Content-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n",
            body.len()
        ),
        body.as_bytes(),
    )
    .unwrap_or_else(|err| err)
}

pub fn status_of(answer: &str) -> &str {
    answer.lines().next().unwrap_or_default()
}

pub fn body_of(answer: &str) -> &str {
    answer.split_once("\r\n\r\n").map_or("", |(_, body)| body)
}

pub fn authority_of(url: &str) -> String {
    let rest = url.strip_prefix("http://").unwrap_or(url);
    rest.split('/').next().unwrap_or_default().to_string()
}

/// API path from page URL: key lives only in its address.
pub fn api_of(url: &str) -> String {
    let key = url
        .split(['?', '&', '#'])
        .find_map(|part| part.strip_prefix("key="))
        .unwrap_or_default();
    format!("/call-api/{key}")
}

/// Hash command's SDP, decoded as page does: `decodeURIComponent`, then `atob`.
pub fn payload_of(command: &str, name: &str) -> String {
    let Some(encoded) = command.strip_prefix(&format!("{name}=")) else {
        return format!("not a {name}: {command}");
    };
    let mut bytes = Vec::new();
    let raw = encoded.as_bytes();
    let mut at = 0;
    while at < raw.len() {
        if raw[at] == b'%' && at + 2 < raw.len() {
            let hex = std::str::from_utf8(&raw[at + 1..at + 3]).unwrap_or("00");
            bytes.push(u8::from_str_radix(hex, 16).unwrap_or(0));
            at += 3;
        } else {
            bytes.push(raw[at]);
            at += 1;
        }
    }
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let (mut buffer, mut bits) = (0_u32, 0_u32);
    for c in text.chars() {
        if c == '=' {
            break;
        }
        let Some(value) = alphabet.find(c) else {
            return format!("not base64: {text}");
        };
        buffer = (buffer << 6) | u32::try_from(value).unwrap_or(0);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((buffer >> bits) & 0xff).unwrap_or(0));
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

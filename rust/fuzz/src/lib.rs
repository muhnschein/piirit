//! piirit-shim's message parsers and their checks, compiled from its sources by path: no Qt,
//! no `FFmpeg`, built in seconds. Works while those six files use nothing else of the shim,
//! no crate but `std`; `make fuzz-check` (PR gate) builds this.

// Shim calls what targets don't.
#![allow(dead_code)]

#[path = "../../piirit-shim/src/connectivity.rs"]
mod connectivity;
#[path = "../../piirit-shim/src/entities.rs"]
mod entities;
#[path = "../../piirit-shim/src/html.rs"]
mod html;
#[path = "../../piirit-shim/src/links.rs"]
mod links;
#[path = "../../piirit-shim/src/markdown.rs"]
mod markdown;
#[path = "../../piirit-shim/src/parser_checks.rs"]
mod parser_checks;

/// Messages are text: bytes that are not UTF-8 never reach a parser.
fn text(data: &[u8]) -> Option<&str> {
    std::str::from_utf8(data).ok()
}

/// `markdown::render` on `data`.
pub fn markdown(data: &[u8]) {
    if let Some(text) = text(data) {
        parser_checks::markdown(text);
    }
}

/// `links` on `data`.
pub fn links(data: &[u8]) {
    if let Some(text) = text(data) {
        parser_checks::links(text);
    }
}

/// `html::to_text` on `data`.
pub fn html(data: &[u8]) {
    if let Some(text) = text(data) {
        parser_checks::html(text);
    }
}

/// `connectivity` on `data`: first line the profile's address, rest the report.
pub fn connectivity(data: &[u8]) {
    if let Some(text) = text(data) {
        let (address, report) = text.split_once('\n').unwrap_or(("", text));
        parser_checks::connectivity(report, address);
    }
}

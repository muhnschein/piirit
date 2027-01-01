//! Webxdc app's page over a socket: what its bridge does in engine.

use std::sync::mpsc;

use super::http;

/// App as its page sees it.
#[derive(Clone, Default)]
pub struct App {
    authority: String,
    cookie: String,
    pub api: String,
    /// `webxdc.js` as served.
    pub bridge: String,
}

impl App {
    /// Start address, then bridge, as view does.
    pub fn open(url: &str) -> Self {
        let authority = http::authority_of(url);
        let path = url.split_once(&authority).map_or("/", |(_, path)| path);
        let cookie = http::get(&authority, path)
            .lines()
            .find_map(|line| line.strip_prefix("Set-Cookie: "))
            .and_then(|value| value.split(';').next())
            .unwrap_or_default()
            .to_owned();
        let mut app = Self {
            authority,
            cookie,
            ..Self::default()
        };
        app.bridge = app.ask("GET", "/webxdc.js", &[]);
        app.api = app
            .bridge
            .split("var API = \"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .unwrap_or_default()
            .to_owned();
        app
    }

    fn ask(&self, method: &str, target: &str, body: &[u8]) -> String {
        let head = format!(
            "{method} {target} HTTP/1.1\r\nHost: {}\r\nCookie: {}\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n",
            self.authority,
            self.cookie,
            body.len()
        );
        http::ask(&self.authority, &head, body).unwrap_or_else(|err| err)
    }

    /// Status of a file of the app.
    pub fn file(&self, path: &str) -> String {
        http::status_of(&self.ask("GET", path, &[])).replace("HTTP/1.1 ", "")
    }

    /// Status of an update sent to the chat.
    pub fn update(&self, update: &str) -> String {
        let answer = self.ask("POST", &format!("{}/send", self.api), update.as_bytes());
        http::status_of(&answer).replace("HTTP/1.1 ", "")
    }

    /// Status of a realtime request.
    pub fn post(&self, call: &str, body: &[u8]) -> String {
        let answer = self.ask("POST", &format!("{}/realtime/{call}", self.api), body);
        http::status_of(&answer).replace("HTTP/1.1 ", "")
    }

    /// Long poll on its own thread; what it answered.
    pub fn receive(&self) -> mpsc::Receiver<String> {
        let (tx, rx) = mpsc::channel();
        let app = self.clone();
        std::thread::spawn(move || {
            let answer = app.ask("GET", &format!("{}/realtime/receive", app.api), &[]);
            tx.send(format!(
                "{} {}",
                http::status_of(&answer).replace("HTTP/1.1 ", ""),
                http::body_of(&answer)
            ))
            .ok();
        });
        rx
    }
}

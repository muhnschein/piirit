//! Call's connection in app's hands (`piirit-ice`), engine talking to it on loopback: engine
//! itself never follows phone to another network. Closed: engine connects by itself.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use piirit_ice::{Event, Link, State};

/// Engine on this device showed no loopback address: no more links till app starts again.
static OUT_OF_REACH: AtomicBool = AtomicBool::new(false);

/// Link of one call, open or closed.
#[derive(Default)]
pub(crate) struct CallLink(Mutex<Option<Arc<Link>>>);

impl CallLink {
    fn held(&self) -> std::sync::MutexGuard<'_, Option<Arc<Link>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn link(&self) -> Option<Arc<Link>> {
        self.held().clone()
    }

    /// Ask relay `servers` (core's JSON) for addresses. No socket, or engine known to be out of
    /// reach: stays closed.
    pub(crate) async fn open(
        &self,
        servers: &str,
        report: impl Fn(Event) + Send + Sync + 'static,
    ) -> std::io::Result<()> {
        if OUT_OF_REACH.load(Ordering::SeqCst) {
            return Err(std::io::Error::other("engine cannot be reached"));
        }
        let link = Link::open(servers, report).await?;
        *self.held() = Some(Arc::new(link));
        Ok(())
    }

    pub(crate) fn is_open(&self) -> bool {
        self.held().is_some()
    }

    /// Gives relay addresses back.
    pub(crate) fn close(&self) {
        *self.held() = None;
    }

    /// Page's offer or answer as it goes out. `Err`: as page made it; engine can't be reached,
    /// link is closed.
    pub(crate) async fn ours(&self, sdp: String) -> Result<String, String> {
        let Some(link) = self.link() else {
            return Ok(piirit_ice::without_loopback(&sdp));
        };
        if let Some(ours) = link.ours(sdp.clone()).await {
            return Ok(ours);
        }
        // Closed meanwhile: hung up.
        if self.is_open() {
            OUT_OF_REACH.store(true, Ordering::SeqCst);
            self.close();
        }
        Err(sdp)
    }

    /// Their offer or answer as engine gets it.
    pub(crate) async fn theirs(&self, sdp: String) -> Option<String> {
        match self.link() {
            None => Some(sdp),
            Some(link) => link.theirs(sdp).await,
        }
    }

    /// Address of theirs that page heard of later.
    pub(crate) fn candidate(&self, line: String) {
        if let Some(link) = self.link() {
            link.candidate(line);
        }
    }

    /// Core's relay servers anew: logins run out.
    pub(crate) fn servers(&self, servers: String) {
        if let Some(link) = self.link() {
            link.servers(servers);
        }
    }
}

/// Engine's word for a state (`RTCIceConnectionState`).
pub(crate) fn word(state: State) -> &'static str {
    match state {
        State::Checking => "checking",
        State::Connected => "connected",
        State::Disconnected => "disconnected",
        State::Failed => "failed",
    }
}

/// Bridge (`call_video.js`): way out is too weak for all we send, or carries it again.
pub(crate) fn weak_command(weak: bool) -> &'static str {
    if weak {
        "link-slow"
    } else {
        "link-well"
    }
}

/// Bridge (`call_video.js`): link is down, or up again. Engine, on loopback, can't tell.
pub(crate) fn command(state: State) -> Option<&'static str> {
    match state {
        State::Connected => Some("link-up"),
        State::Disconnected => Some("link-down"),
        State::Checking | State::Failed => None,
    }
}

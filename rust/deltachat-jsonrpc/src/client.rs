use std::collections::HashMap;
use std::ffi::OsStr;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde::Serialize;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::error::{RpcError, SpawnError};
use crate::log::log_to_stderr;
use crate::protocol::{RequestEnvelope, ResponseEnvelope};

/// Waiters by request id; `None` once transport gone, so later calls fail instead of waiting on
/// answer nobody reads.
type PendingMap = Arc<Mutex<Option<HashMap<u64, Answer>>>>;
type Answer = oneshot::Sender<Result<serde_json::Value, RpcError>>;

/// Lock ignoring poison: plain collections survive panic.
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Running `deltachat-rpc-server` over stdio.
///
/// Transport only (correlation, framing, process); payloads uninterpreted.
pub struct RpcClient {
    stdin_tx: mpsc::UnboundedSender<String>,
    pending: PendingMap,
    next_id: AtomicU64,
    child: Mutex<Option<Child>>,
    reader_task: Mutex<Option<JoinHandle<()>>>,
    writer_task: Mutex<Option<JoinHandle<()>>>,
    /// Last stderr lines, capped.
    stderr_tail: Arc<Mutex<Vec<String>>>,
    /// Timed calls unanswered; untimed ones (event polls, backups) not counted. See
    /// [`RpcClient::quiet_for`].
    in_flight: AtomicUsize,
    /// Last request sent or line read.
    last_traffic: Arc<Mutex<Instant>>,
}

// No fields: requests under way carry what people wrote.
impl std::fmt::Debug for RpcClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RpcClient").finish_non_exhaustive()
    }
}

/// Counts one timed call in flight; drop (answer, timeout, cancel) ends it.
struct InFlight<'a>(&'a RpcClient);

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        self.0.in_flight.fetch_sub(1, Ordering::SeqCst);
        *lock(&self.0.last_traffic) = Instant::now();
    }
}

const STDERR_TAIL_CAPACITY: usize = 200;

/// Call timeout in ms, generous (slow phone, real work). Bounded: unanswered request (task
/// panic, process still up) would hang caller forever.
static CALL_TIMEOUT_MS: AtomicU64 = AtomicU64::new(60_000);

/// Set [`RpcClient::call`]'s timeout for this process. Tests only: outlasting 60 s takes 60 s.
#[doc(hidden)]
pub fn set_call_timeout(limit: Duration) {
    let millis = u64::try_from(limit.as_millis()).unwrap_or(u64::MAX);
    CALL_TIMEOUT_MS.store(millis, Ordering::SeqCst);
}

/// Write request lines to stdin until closed or failed.
async fn write_requests(mut stdin: ChildStdin, mut requests: mpsc::UnboundedReceiver<String>) {
    while let Some(line) = requests.recv().await {
        if write_line(&mut stdin, &line).await.is_err() {
            break;
        }
    }
}

/// Write one request line, flushed.
async fn write_line(stdin: &mut ChildStdin, line: &str) -> std::io::Result<()> {
    stdin.write_all(line.as_bytes()).await?;
    stdin.write_all(b"\n").await?;
    stdin.flush().await
}

/// Match stdout answers to waiters; wake them at end.
///
/// EOF/read error: server gone. Bad UTF-8 line skipped (its call times out).
async fn read_responses(stdout: ChildStdout, pending: &PendingMap, heard: &Mutex<Instant>) {
    let mut lines = BufReader::new(stdout).lines();
    loop {
        let line = match lines.next_line().await {
            Ok(Some(line)) => line,
            Err(err) if err.kind() == std::io::ErrorKind::InvalidData => continue,
            Ok(None) | Err(_) => break,
        };
        *lock(heard) = Instant::now();
        let Some((id, outcome)) = parse_response(&line) else {
            continue;
        };
        // Remove first: no lock while sending.
        let waiting = lock(pending)
            .as_mut()
            .and_then(|waiting| waiting.remove(&id));
        if let Some(sender) = waiting {
            // Closed receiver: caller timed out.
            sender.send(outcome).ok();
        }
    }
    // Transport gone: wake waiters.
    let waiting = lock(pending).take().unwrap_or_default();
    for sender in waiting.into_values() {
        sender.send(Err(RpcError::TransportClosed)).ok();
    }
}

/// Answer on one stdout line, None if not a response.
fn parse_response(line: &str) -> Option<(u64, Result<serde_json::Value, RpcError>)> {
    if line.trim().is_empty() {
        return None;
    }
    let envelope = serde_json::from_str::<ResponseEnvelope>(line).ok()?;
    // Id-less answer unexpected (events are polled).
    let id = envelope.id?;
    let outcome = match (envelope.result, envelope.error) {
        (_, Some(err)) => Err(RpcError::Remote(err)),
        (Some(result), None) => Ok(result),
        (None, None) => Ok(serde_json::Value::Null),
    };
    Some((id, outcome))
}

/// Last stderr lines, for death message.
async fn keep_stderr_tail(stderr: ChildStderr, tail: &Mutex<Vec<String>>) {
    let mut lines = BufReader::new(stderr).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let mut kept = lock(tail);
        kept.push(line);
        let excess = kept.len().saturating_sub(STDERR_TAIL_CAPACITY);
        kept.drain(..excess);
    }
}

impl RpcClient {
    /// Spawn `program` with `args`, wire up stdio.
    ///
    /// # Errors
    ///
    /// Exec failed or stdio pipe missing.
    pub async fn spawn<S, I, A>(program: S, args: I) -> Result<Self, SpawnError>
    where
        S: AsRef<OsStr>,
        I: IntoIterator<Item = A>,
        A: AsRef<OsStr>,
    {
        Self::spawn_with_env(program, args, std::iter::empty::<(&OsStr, &OsStr)>()).await
    }

    /// [`RpcClient::spawn`] plus child env. Set `DC_ACCOUNTS_PATH`, else server uses cwd's
    /// `./accounts`.
    ///
    /// # Errors
    ///
    /// Same as [`RpcClient::spawn`].
    // Async with no await: `Command::spawn` needs active reactor.
    #[allow(clippy::unused_async, clippy::unused_async_trait_impl)]
    pub async fn spawn_with_env<S, I, A, E, K, V>(
        program: S,
        args: I,
        envs: E,
    ) -> Result<Self, SpawnError>
    where
        S: AsRef<OsStr>,
        I: IntoIterator<Item = A>,
        A: AsRef<OsStr>,
        E: IntoIterator<Item = (K, V)>,
        K: AsRef<OsStr>,
        V: AsRef<OsStr>,
    {
        let mut child = Command::new(program)
            .args(args)
            .envs(envs)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;

        let stdin = child.stdin.take().ok_or(SpawnError::MissingPipe)?;
        let stdout = child.stdout.take().ok_or(SpawnError::MissingPipe)?;
        let stderr = child.stderr.take().ok_or(SpawnError::MissingPipe)?;

        let pending: PendingMap = Arc::new(Mutex::new(Some(HashMap::new())));
        let stderr_tail = Arc::new(Mutex::new(Vec::new()));

        let (stdin_tx, stdin_rx) = mpsc::unbounded_channel::<String>();
        let writer_task = tokio::spawn(write_requests(stdin, stdin_rx));

        let reader_pending = Arc::clone(&pending);
        let last_traffic = Arc::new(Mutex::new(Instant::now()));
        let heard = Arc::clone(&last_traffic);
        let reader_task =
            tokio::spawn(async move { read_responses(stdout, &reader_pending, &heard).await });

        let stderr_capture = Arc::clone(&stderr_tail);
        tokio::spawn(async move { keep_stderr_tail(stderr, &stderr_capture).await });

        Ok(Self {
            stdin_tx,
            pending,
            next_id: AtomicU64::new(1),
            child: Mutex::new(Some(child)),
            reader_task: Mutex::new(Some(reader_task)),
            writer_task: Mutex::new(Some(writer_task)),
            stderr_tail,
            in_flight: AtomicUsize::new(0),
            last_traffic,
        })
    }

    /// Call RPC method: serialize params, deserialize result as `R`.
    ///
    /// Method names from core API (`--openrpc`); not validated.
    ///
    /// # Errors
    ///
    /// [`RpcError::Encode`]: params unserializable. [`RpcError::Remote`]: server error object.
    /// [`RpcError::Decode`]: result doesn't fit `R`. [`RpcError::TransportClosed`]: server gone.
    pub async fn call<P, R>(&self, method: &str, params: P) -> Result<R, RpcError>
    where
        P: Serialize,
        R: DeserializeOwned,
    {
        let limit = Duration::from_millis(CALL_TIMEOUT_MS.load(Ordering::SeqCst));
        let value = self.call_raw(method, &params, Some(limit)).await?;
        serde_json::from_value(value).map_err(|source| RpcError::Decode {
            method: method.to_owned(),
            source,
        })
    }

    /// Call method, no params.
    ///
    /// # Errors
    ///
    /// Same as [`RpcClient::call`].
    pub async fn call_unit<R>(&self, method: &str) -> Result<R, RpcError>
    where
        R: DeserializeOwned,
    {
        self.call(method, ()).await
    }

    /// Blocks server-side until output. No timeout.
    ///
    /// # Errors
    ///
    /// Same as [`RpcClient::call`], less [`RpcError::Timeout`].
    pub async fn call_polling<R>(&self, method: &str) -> Result<R, RpcError>
    where
        R: DeserializeOwned,
    {
        self.call_untimed(method, ()).await
    }

    /// Call answered only when its work ends (backup, transfer, import): no timeout. Ended by
    /// `stop_ongoing_process` or caller's own deadline.
    ///
    /// # Errors
    ///
    /// Same as [`RpcClient::call`], less [`RpcError::Timeout`].
    pub async fn call_untimed<P, R>(&self, method: &str, params: P) -> Result<R, RpcError>
    where
        P: Serialize,
        R: DeserializeOwned,
    {
        let value = self.call_raw(method, &params, None).await?;
        serde_json::from_value(value).map_err(|source| RpcError::Decode {
            method: method.to_owned(),
            source,
        })
    }

    async fn call_raw(
        &self,
        method: &str,
        params: &impl Serialize,
        timeout: Option<Duration>,
    ) -> Result<serde_json::Value, RpcError> {
        let params = serde_json::to_value(params).map_err(|source| RpcError::Encode {
            method: method.to_owned(),
            source,
        })?;
        let _counted = timeout.map(|_| {
            self.in_flight.fetch_add(1, Ordering::SeqCst);
            InFlight(self)
        });
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        match lock(&self.pending).as_mut() {
            Some(waiting) => waiting.insert(id, tx),
            None => return Err(RpcError::TransportClosed),
        };

        let request = RequestEnvelope {
            jsonrpc: "2.0",
            id,
            method,
            params,
        };
        let line = serde_json::to_string(&request).map_err(|source| RpcError::Encode {
            method: method.to_owned(),
            source,
        })?;

        if self.stdin_tx.send(line).is_err() {
            self.forget(id);
            return Err(RpcError::TransportClosed);
        }

        let Some(limit) = timeout else {
            return rx.await.unwrap_or(Err(RpcError::TransportClosed));
        };
        let Ok(answer) = tokio::time::timeout(limit, rx).await else {
            // Nobody reads it now; drop sender.
            self.forget(id);
            let err = RpcError::Timeout {
                method: method.to_owned(),
                seconds: limit.as_secs(),
            };
            // Reader is told no method: log is only place.
            log_to_stderr(format_args!("piirit: {err:#}"));
            return Err(err);
        };
        answer.unwrap_or(Err(RpcError::TransportClosed))
    }

    /// Drop waiter `id`; its answer, if any, goes nowhere.
    fn forget(&self, id: u64) {
        if let Some(waiting) = lock(&self.pending).as_mut() {
            waiting.remove(&id);
        }
    }

    /// How long no timed call has been open and server silent; `None` while one is open. Tests
    /// wait on it instead of fixed delays.
    #[must_use]
    pub fn quiet_for(&self) -> Option<Duration> {
        if self.in_flight.load(Ordering::SeqCst) > 0 {
            return None;
        }
        Some(lock(&self.last_traffic).elapsed())
    }

    /// Last `STDERR_TAIL_CAPACITY` stderr lines, oldest first.
    pub fn stderr_tail(&self) -> Vec<String> {
        lock(&self.stderr_tail).clone()
    }

    /// Server pid while running (`/proc/<pid>` profiling).
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        lock(&self.child).as_ref().and_then(Child::id)
    }

    /// Kill child, wait for tasks. Safe if child already exited.
    ///
    /// # Errors
    ///
    /// I/O error from waiting on child.
    pub async fn shutdown(&self) -> std::io::Result<()> {
        let child = lock(&self.child).take();
        if let Some(mut child) = child {
            // Fails only if child exited: fine.
            child.start_kill().ok();
            child.wait().await?;
        }
        let reader_task = lock(&self.reader_task).take();
        if let Some(task) = reader_task {
            // Panicked or cancelled: stopped.
            task.await.ok();
        }
        let writer_task = lock(&self.writer_task).take();
        if let Some(task) = writer_task {
            task.abort();
        }
        Ok(())
    }
}

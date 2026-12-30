//! Speech thread: owns [`Engine`], runs one job at a time. Never Qt thread or core's runtime:
//! a run takes cores for minutes.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use piirit_speech::{Engine, Error, Options, Outcome, Progress};

/// Longest audio decoded: 30 min of 16 kHz `f32` = 115 MB.
const MAX_SECONDS: u32 = 30 * 60;

/// Idle this long: engine unloaded (frees model's memory).
const IDLE: Duration = Duration::from_secs(60);

/// Message as `(account, msg)`.
pub(crate) type Key = (u32, u32);

/// One run.
pub(crate) struct Order {
    pub key: Key,
    /// Voice file.
    pub path: PathBuf,
    pub options: Options,
    /// Model file.
    pub model: PathBuf,
    /// Engine libraries.
    pub libs: PathBuf,
    /// Set: run stops at engine's next step.
    pub cancel: Arc<AtomicBool>,
}

/// What thread reports.
pub(crate) enum Report {
    /// Running: 0..=1000, text so far.
    Progress {
        key: Key,
        permille: u32,
        text: String,
    },
    /// Ended.
    Done {
        key: Key,
        result: Result<Outcome, Error>,
    },
}

enum Command {
    Run(Order),
    Unload,
}

/// Handle; dropping it ends thread once current run ends.
pub(crate) struct Worker {
    commands: mpsc::Sender<Command>,
}

impl Worker {
    /// Start thread. `report` called on it, in order.
    pub(crate) fn start(report: impl Fn(Report) + Send + 'static) -> Result<Self, String> {
        let (commands, receive) = mpsc::channel();
        std::thread::Builder::new()
            .name("piirit-speech".to_owned())
            .spawn(move || serve(&receive, &report))
            .map_err(|err| format!("could not start the speech thread: {err}"))?;
        Ok(Self { commands })
    }

    /// Queue run; false if thread gone.
    pub(crate) fn run(&self, order: Order) -> bool {
        self.commands.send(Command::Run(order)).is_ok()
    }

    /// Free engine now (feature off).
    pub(crate) fn unload(&self) {
        // Thread gone: nothing loaded.
        self.commands.send(Command::Unload).ok();
    }
}

/// Thread body. Blocks on channel; with engine loaded, at most [`IDLE`].
fn serve(commands: &mpsc::Receiver<Command>, report: &dyn Fn(Report)) {
    let mut engine: Option<Engine> = None;
    loop {
        let command = if engine.is_some() {
            match commands.recv_timeout(IDLE) {
                Ok(command) => command,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    engine = None;
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match commands.recv() {
                Ok(command) => command,
                Err(_) => return,
            }
        };
        match command {
            Command::Unload => engine = None,
            Command::Run(order) => {
                let result = run(&mut engine, &order, report);
                report(Report::Done {
                    key: order.key,
                    result,
                });
            }
        }
    }
}

/// Decode, load engine if needed, transcribe.
fn run(
    engine: &mut Option<Engine>,
    order: &Order,
    report: &dyn Fn(Report),
) -> Result<Outcome, Error> {
    if order.cancel.load(Ordering::Relaxed) {
        return Err(Error::Cancelled);
    }
    let samples = piirit_speech::decode(&order.path, MAX_SECONDS)?;
    if order.cancel.load(Ordering::Relaxed) {
        return Err(Error::Cancelled);
    }
    let loaded = match engine.take() {
        Some(loaded) => loaded,
        None => Engine::load(&order.libs, &order.model)?,
    };
    let engine = engine.insert(loaded);
    let mut last = (u32::MAX, String::new());
    let mut progress = |now: &Progress| {
        let permille = u32::from(now.permille.min(1000));
        // Only changes cross threads.
        if permille != last.0 || now.text != last.1 {
            last = (permille, now.text.clone());
            report(Report::Progress {
                key: order.key,
                permille,
                text: now.text.clone(),
            });
        }
        true
    };
    engine.transcribe(&samples, &order.options, &order.cancel, &mut progress)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::arithmetic_side_effects)]

    use super::{run, Order, Report};
    use piirit_speech::{Error, Options};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    /// `samples` repeated to `seconds`, as 16 kHz mono 16-bit WAV.
    fn write_wav(path: &Path, samples: &[f32], seconds: usize) {
        let count = seconds * 16_000;
        let data = u32::try_from(count * 2).expect("fits");
        let mut bytes = Vec::with_capacity(44 + count * 2);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        for field in [16_u32, 1 | (1 << 16), 16_000, 32_000, 2 | (16 << 16)] {
            bytes.extend_from_slice(&field.to_le_bytes());
        }
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data.to_le_bytes());
        for &sample in samples.iter().cycle().take(count) {
            #[allow(clippy::cast_possible_truncation)]
            let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        std::fs::write(path, bytes).expect("write wav");
    }

    /// #413: order's flag is what engine polls. Before fix this passed too (closure said
    /// stop); fails if `run` hands engine another flag.
    #[test]
    fn a_cancel_between_reports_stops_the_engine() {
        let whisper = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../third_party/whisper.cpp");
        let jfk = piirit_speech::decode(&whisper.join("samples/jfk.wav"), 60).expect("decode");
        // Long: four windows' work for cancel to cut short.
        let voice = std::env::temp_dir().join(format!("piirit-worker-{}.wav", std::process::id()));
        write_wav(&voice, &jfk, 120);
        let cancel = Arc::new(AtomicBool::new(false));
        let order = Order {
            key: (1, 2),
            path: voice.clone(),
            options: Options::default(),
            model: whisper.join("models/for-tests-ggml-tiny.bin"),
            libs: PathBuf::from(piirit_speech::BUILT_LIBS),
            cancel: Arc::clone(&cancel),
        };
        let reached = std::cell::RefCell::new(Vec::new());
        let report = |report: Report| {
            if let Report::Progress { permille, .. } = report {
                reached.borrow_mut().push(permille);
                cancel.store(true, Ordering::Relaxed);
            }
        };
        let result = run(&mut None, &order, &report);
        std::fs::remove_file(&voice).ok();
        assert_eq!(result, Err(Error::Cancelled));
        assert!(!reached.borrow().contains(&1000), "{:?}", reached.borrow());
    }
}

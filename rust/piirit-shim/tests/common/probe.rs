//! One Qt probe run: temp dir, env, engine, fake core, steps, what they recorded.
//!
//! Test keeps what is its own: probe QML, steps, asserts.

#![allow(clippy::panic)]

use std::cell::{Cell, UnsafeCell};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use piirit_shim::DeltaChatCore;
use qmetaobject::{QByteArray, QMetaType, QObjectBox, QString, QVariant, QmlEngine};
use serde_json::Value;

use super::{Plan, Steps, TempTree};

/// Value a probe function takes. `QVariant` has no `From<&str>`.
pub trait Arg {
    /// As Qt passes it.
    fn variant(self) -> QVariant;
}

impl Arg for &str {
    fn variant(self) -> QVariant {
        QString::from(self).into()
    }
}

impl Arg for String {
    fn variant(self) -> QVariant {
        QString::from(self).into()
    }
}

impl Arg for &String {
    fn variant(self) -> QVariant {
        QString::from(self.as_str()).into()
    }
}

macro_rules! arg {
    ($($kind:ty),*) => {
        $(impl Arg for $kind {
            fn variant(self) -> QVariant {
                self.into()
            }
        })*
    };
}
arg!(QString, QVariant, bool, i32, u32, f64);

/// Probe function `$name` called with `$arg`s; its answer as text.
#[allow(unused_macros)]
macro_rules! call {
    ($qml:expr, $name:expr $(, $arg:expr)* $(,)?) => {
        $qml.call($name, &[$($crate::common::probe::Arg::variant($arg)),*])
    };
}
pub(crate) use call;

/// What a step works with: engine, core, steps recorded so far.
// Field order = drop order: engine before core, which QML still reads as it goes.
pub struct Qml {
    engine: UnsafeCell<QmlEngine>,
    core: Option<QObjectBox<DeltaChatCore>>,
    steps: Steps,
    /// Every step ran.
    finished: Cell<bool>,
}

impl Qml {
    /// Engine, for what this handle does not wrap.
    // Steps run inside `exec`, which borrows engine too: no safe borrow spans both. Engine is
    // only a pointer to Qt's object, which allows calls from its own event loop.
    #[allow(unsafe_code, clippy::mut_from_ref)]
    pub fn engine(&self) -> &mut QmlEngine {
        // SAFETY: see above.
        unsafe { &mut *self.engine.get() }
    }

    /// Core made by [`Probe::core`].
    pub fn core(&self) -> &QObjectBox<DeltaChatCore> {
        self.core.as_ref().expect("probe has a core")
    }

    /// Probe function's answer, as Qt gave it.
    pub fn ask(&self, name: &str, args: &[QVariant]) -> QVariant {
        self.engine().invoke_method(name.into(), args)
    }

    /// Probe function's answer as text; empty if not text. See [`call!`].
    pub fn call(&self, name: &str, args: &[QVariant]) -> String {
        QString::from_qvariant(self.ask(name, args))
            .map(|value| value.to_string())
            .unwrap_or_default()
    }

    /// Load probe QML. In a step: once core answered.
    pub fn load(&self, qml: &str) {
        self.engine().load_data(QByteArray::from(qml));
    }

    /// Keep `value` under `label` for the asserts.
    pub fn record(&self, label: &str, value: impl Into<String>) {
        self.steps
            .borrow_mut()
            .push((label.to_string(), value.into()));
    }
}

/// Probe run. Order: [`Probe::env`], then [`Probe::core`], then the rest.
pub struct Probe {
    plan: Plan,
    qml: Option<Rc<Qml>>,
    journal: PathBuf,
    temp: TempTree,
}

impl Probe {
    /// Own `piirit-<name>-<pid>` temp dir (removed when dropped); fake core told to journal there
    /// and keep accounts there; Qt drawn offscreen.
    pub fn new(name: &str) -> Self {
        let temp = super::temp_tree(name);
        let journal = super::fresh_journal(&temp);
        std::fs::create_dir_all(temp.join("accounts")).expect("create the accounts dir");
        let accounts = temp.join("accounts");
        let probe = Self {
            plan: Plan::default(),
            qml: None,
            journal: journal.clone(),
            temp,
        };
        probe
            .env("QT_QPA_PLATFORM", "offscreen")
            .env("PIIRIT_FAKE_JOURNAL", journal)
            .env("PIIRIT_ACCOUNTS_DIR", accounts)
    }

    /// Set before Qt starts and server inherits.
    #[allow(unsafe_code, unused_unsafe)]
    pub fn env(self, key: &str, value: impl AsRef<OsStr>) -> Self {
        assert!(self.qml.is_none(), "{key} set after Qt started");
        // SAFETY: single-threaded: no Qt, no server yet.
        unsafe {
            std::env::set_var(key, value);
        }
        self
    }

    /// `core` context property, not started. Core made before engine, as app does.
    pub fn core(mut self) -> Self {
        assert!(self.qml.is_none(), "core is made before the engine");
        let qml = Self::engine(true);
        qml.engine()
            .set_object_property("core".into(), qml.core().pinned());
        self.qml = Some(qml);
        self
    }

    /// Start fake core server.
    pub fn start(mut self) -> Self {
        self.qml()
            .core()
            .pinned()
            .borrow_mut()
            .start(QString::from(env!("CARGO_BIN_EXE_fake-core-server")));
        self
    }

    /// Stub Silica importable.
    pub fn stubs(mut self) -> Self {
        self.qml().engine().add_import_path(QString::from(
            super::stubs_dir().to_string_lossy().into_owned(),
        ));
        self
    }

    /// Load probe QML now. Once core answered instead: [`Qml::load`] in a step.
    pub fn load(mut self, qml: &str) -> Self {
        self.qml().load(qml);
        self
    }

    /// Handle steps get; engine made on first use.
    pub fn qml(&mut self) -> Rc<Qml> {
        self.qml.get_or_insert_with(|| Self::engine(false)).clone()
    }

    fn engine(with_core: bool) -> Rc<Qml> {
        piirit_shim::register_qml_types();
        let core = with_core.then(|| QObjectBox::new(DeltaChatCore::default()));
        Rc::new(Qml {
            engine: UnsafeCell::new(QmlEngine::new()),
            core,
            steps: Steps::default(),
            finished: Cell::new(false),
        })
    }

    /// Test's temp dir.
    pub fn temp(&self) -> &Path {
        &self.temp
    }

    /// As [`Plan::after`].
    pub fn after(&mut self, wait: u64, step: impl FnOnce(&Qml) + 'static) {
        let qml = self.qml();
        self.plan.after(wait, move || step(&qml));
    }

    /// Last step's own calls to core, waited for: [`Probe::run`] quits without.
    pub fn settle(&mut self, wait: u64) {
        self.after(wait, |_| ());
    }

    /// As [`Plan::after_busy`].
    pub fn after_busy(&mut self, wait: u64, step: impl FnOnce(&Qml) + 'static) {
        let qml = self.qml();
        self.plan.after_busy(wait, move || step(&qml));
    }

    /// As [`Plan::until`].
    pub fn until(
        &mut self,
        every: u64,
        tries: u32,
        mut check: impl FnMut(&Qml, bool) -> bool + 'static,
    ) {
        let qml = self.qml();
        self.plan.until(every, tries, move |last| check(&qml, last));
    }

    /// Run steps in turn, quit after last one. Panics if something quit before.
    pub fn run(&mut self) {
        let qml = self.qml();
        let last = qml.clone();
        self.plan.poll(Duration::ZERO, 1, move |_| {
            last.finished.set(true);
            last.engine().quit();
            true
        });
        std::mem::take(&mut self.plan).run();
        qml.engine().exec();
        assert!(
            qml.finished.get(),
            "quit before the last step. steps: {:?}",
            self.steps()
        );
    }

    /// What `label` recorded first. Panics if its step never ran: "" could pass a "not this"
    /// assert.
    pub fn value(&self, label: &str) -> String {
        let steps = self.steps();
        steps.iter().find(|(name, _)| name == label).map_or_else(
            || panic!("no step recorded {label:?}. steps: {steps:?}"),
            |(_, value)| value.clone(),
        )
    }

    /// Every recorded step, in order: for assert messages.
    pub fn steps(&self) -> Vec<(String, String)> {
        self.qml
            .as_ref()
            .map(|qml| qml.steps.borrow().clone())
            .unwrap_or_default()
    }

    /// What fake core was asked: method and params per call, in order.
    pub fn calls(&self) -> Vec<(String, Value)> {
        super::calls(&self.journal)
    }

    /// Method names of [`Probe::calls`].
    pub fn methods(&self) -> Vec<String> {
        super::methods(&self.journal)
    }
}

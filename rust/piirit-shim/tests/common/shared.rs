//! Values a step reaches while `exec` runs: engine, core, what steps recorded.
//!
//! Step closures are `'static` and many share one value; a [`Handle`] is `Copy`, so each takes
//! its own, no raw pointer.

use std::any::Any;
use std::cell::RefCell;
use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::ops::Deref;
use std::rc::{Rc, Weak};

use qmetaobject::{QByteArray, QObject, QObjectPinned, QString, QVariant, QmlEngine};

thread_local! {
    /// Every value shared on this thread; [`Handle`] = place in here.
    static SHARED: RefCell<Vec<Weak<dyn Any>>> = const { RefCell::new(Vec::new()) };
}

/// Value owned by the test: dropped where the test drops it.
pub struct Shared<T> {
    value: Rc<T>,
    handle: Handle<T>,
}

impl<T: 'static> Shared<T> {
    pub fn new(value: T) -> Self {
        let value = Rc::new(value);
        let weak: Weak<dyn Any> = Rc::<T>::downgrade(&value);
        let at = SHARED.with(|shared| {
            let mut shared = shared.borrow_mut();
            shared.push(weak);
            shared.len() - 1
        });
        Self {
            value,
            handle: Handle {
                at,
                kind: PhantomData,
            },
        }
    }

    /// For steps to take along.
    pub fn handle(&self) -> Handle<T> {
        self.handle
    }
}

impl<T> Deref for Shared<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.value
    }
}

/// Way to a [`Shared`] value.
pub struct Handle<T> {
    at: usize,
    // `fn`: handle holds no `T`. Raw: no thread but its own finds the value.
    kind: PhantomData<*const fn() -> T>,
}

impl<T> Clone for Handle<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Handle<T> {}

impl<T: 'static> Handle<T> {
    /// The value. Panics once the test dropped it.
    pub fn get(self) -> Rc<T> {
        SHARED
            .with(|shared| shared.borrow().get(self.at).and_then(Weak::upgrade))
            .and_then(|value| value.downcast().ok())
            .expect("a step ran after its test let go of the value")
    }
}

impl<T: 'static> Shared<RefCell<T>> {
    /// Value steps change.
    pub fn cell(value: T) -> Self {
        Self::new(RefCell::new(value))
    }
}

impl<T: 'static> Handle<RefCell<T>> {
    pub fn set(self, value: T) {
        *self.get().borrow_mut() = value;
    }

    /// Copy of what is there now.
    pub fn read(self) -> T
    where
        T: Clone,
    {
        self.get().borrow().clone()
    }
}

impl<T: 'static> Handle<RefCell<Vec<T>>> {
    /// `item` is made before the borrow, so it may ask QML, or read what is there.
    pub fn push(self, item: T) {
        self.get().borrow_mut().push(item);
    }
}

/// Way to a [`Shared::cell`] value.
pub type CellHandle<T> = Handle<RefCell<T>>;

/// Engine whose [`Handle`] steps can call while [`Engine::exec`] runs.
pub struct Engine(QmlEngine);

/// Fresh engine, shared. One at a time per process.
pub fn engine() -> Shared<Engine> {
    Shared::new(Engine::new())
}

impl Engine {
    pub fn new() -> Self {
        Self(QmlEngine::new())
    }

    /// Engine, for what this type does not wrap.
    pub fn qml(&self) -> &QmlEngine {
        &self.0
    }

    /// Engine for one call. `QmlEngine` wants `&mut` even where Qt lets a step call while `exec`
    /// runs, so each call gets a copy: no two references to the same one.
    // Private: safe code could drop a copy, and Qt with it.
    #[allow(unsafe_code)]
    fn call(&self) -> ManuallyDrop<QmlEngine> {
        // SAFETY: `QmlEngine` is three pointers to Qt's objects, which no call replaces; bytes
        // may move (`cpp_class!`). Copy is never dropped and ends before `self`, which frees them.
        ManuallyDrop::new(unsafe { std::ptr::read(&self.0) })
    }

    /// Event loop, till [`Engine::quit`].
    pub fn exec(&self) {
        self.call().exec();
    }

    pub fn quit(&self) {
        self.call().quit();
    }

    pub fn load_data(&self, data: QByteArray) {
        self.call().load_data(data);
    }

    pub fn invoke_method(&self, name: QByteArray, args: &[QVariant]) -> QVariant {
        self.call().invoke_method(name, args)
    }

    pub fn add_import_path(&self, path: QString) {
        self.call().add_import_path(path);
    }

    pub fn set_property(&self, name: QString, value: QVariant) {
        self.call().set_property(name, value);
    }

    pub fn set_object_property<T: QObject + Sized>(&self, name: QString, value: QObjectPinned<T>) {
        self.call().set_object_property(name, value);
    }
}

/// As [`Engine`]'s own.
impl Handle<Engine> {
    pub fn quit(self) {
        self.get().quit();
    }

    pub fn load_data(self, data: QByteArray) {
        self.get().load_data(data);
    }

    pub fn invoke_method(self, name: QByteArray, args: &[QVariant]) -> QVariant {
        self.get().invoke_method(name, args)
    }
}

// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! A QML engine driven from Rust, to test what QML sees of Fluo's modules.

use std::{
    path::Path,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicPtr, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use cxx::UniquePtr;
use cxx_qt_lib::{QByteArray, QCoreApplication, QQmlApplicationEngine, QString, QUrl, QVariant};

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!(<QtCore/QObject>);
        /// The root object of a document: a QObject, under a name of its own
        /// to add methods to it
        #[cxx_name = "QObject"]
        type RootObject;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;

        /// # Safety
        ///
        /// `name` is a C string
        unsafe fn property(self: &RootObject, name: *const c_char) -> QVariant;

        /// # Safety
        ///
        /// `name` is a C string
        #[rust_name = "set_property"]
        unsafe fn setProperty(
            self: Pin<&mut RootObject>,
            name: *const c_char,
            value: &QVariant,
        ) -> bool;
    }
}

/// How long the tests wait for something to happen
const TIMEOUT: Duration = Duration::from_secs(10);

/// The root object of the documents. It evaluates the scripts of the test in its
/// own scope, and is followed by what the test declares.
const ROOT: &str = r#"
    id: root

    property string script
    property string result
    onScriptChanged: if (script) result = run(script)

    function run(script) {
        try {
            return String(eval(script));
        } catch (error) {
            return `exception: ${error}`;
        }
    }
"#;

/// A QML document that the test asks questions
pub struct Qml {
    root: *mut ffi::RootObject,
    // Dropped in this order: the engine, which owns the root, before the application
    _engine: UniquePtr<QQmlApplicationEngine>,
    app: Rc<UniquePtr<QCoreApplication>>,
}

impl Qml {
    /// Creates the application and loads a `QtObject` with `members`, with
    /// `module` imported from `import_path`.
    ///
    /// # Panics
    ///
    /// If the document cannot be loaded, which Qt explains on standard error.
    pub fn load(import_path: &Path, module: &str, members: &str) -> Qml {
        Qml::load_in(
            Rc::new(QCoreApplication::new()),
            import_path,
            module,
            members,
        )
    }

    /// Loads one more document, as [`Qml::load`] does, with an engine and so
    /// singletons of its own.
    ///
    /// # Panics
    ///
    /// As [`Qml::load`].
    pub fn load_another(&self, import_path: &Path, module: &str, members: &str) -> Qml {
        Qml::load_in(Rc::clone(&self.app), import_path, module, members)
    }

    fn load_in(
        app: Rc<UniquePtr<QCoreApplication>>,
        import_path: &Path,
        module: &str,
        members: &str,
    ) -> Qml {
        let source = format!("import QtQml\nimport {module}\n\nQtObject {{{ROOT}{members}}}\n");
        let mut engine = QQmlApplicationEngine::new();
        engine
            .pin_mut()
            .add_import_path(&QString::from(&*import_path.to_string_lossy()));

        let root = Arc::new(AtomicPtr::<ffi::RootObject>::default());
        let created = Arc::clone(&root);
        let _connection = engine
            .pin_mut()
            .on_object_created(move |_, object, _| created.store(object.cast(), Ordering::SeqCst));
        engine
            .pin_mut()
            .load_data(&QByteArray::from(source.as_str()), &QUrl::default());

        let root = root.load(Ordering::SeqCst);
        assert!(!root.is_null(), "the QML document cannot be loaded");
        Qml {
            root,
            _engine: engine,
            app,
        }
    }

    /// The value of a script, as a string.
    ///
    /// # Panics
    ///
    /// If the script throws.
    #[track_caller]
    pub fn eval(&mut self, script: &str) -> String {
        let result = self.try_eval(script);
        assert!(!result.starts_with("exception: "), "`{script}`: {result}");
        result
    }

    fn try_eval(&mut self, script: &str) -> String {
        // The same script is run again only if the property changes in between
        self.set_script("");
        self.set_script(script);
        // Safety: the root lives as long as the engine, and the name is a C string
        let result = unsafe { (*self.root).property(c"result".as_ptr()) };
        result
            .value::<QString>()
            .expect("the root object has a result")
            .to_string()
    }

    fn set_script(&mut self, script: &str) {
        let value = QVariant::from(&QString::from(script));
        // Safety: the root lives as long as the engine, is not moved, and the
        // name is a C string
        let set = unsafe {
            std::pin::Pin::new_unchecked(&mut *self.root).set_property(c"script".as_ptr(), &value)
        };
        assert!(set, "the root object has a script");
    }

    /// Runs the event loop for a while, to see that nothing happens
    pub fn run_for(&mut self, duration: Duration) {
        let end = Instant::now() + duration;
        while Instant::now() < end {
            self.app.process_events();
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Runs the event loop until `condition` holds, or the time is up
    fn process_events_until(&mut self, mut condition: impl FnMut(&mut Self) -> bool) -> bool {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            self.app.process_events();
            if condition(self) {
                return true;
            }
            if Instant::now() > deadline {
                return false;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits until a script has the `expected` value.
    ///
    /// # Panics
    ///
    /// If it does not happen in time.
    #[track_caller]
    pub fn wait_for(&mut self, script: &str, expected: &str) {
        let mut last = String::new();
        let found = self.process_events_until(|qml| {
            last = qml.try_eval(script);
            last == expected
        });
        assert!(found, "`{script}` is {last:?}, not {expected:?}");
    }

    /// Waits until something outside of QML happens.
    ///
    /// # Panics
    ///
    /// If it does not happen in time.
    #[track_caller]
    pub fn wait_until(&mut self, what: &str, mut condition: impl FnMut() -> bool) {
        let happened = self.process_events_until(|_| condition());
        assert!(happened, "timed out waiting for {what}");
    }
}

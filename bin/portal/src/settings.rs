// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! `org.freedesktop.impl.portal.Settings`: Fluo's own settings, the Settei
//! schemas under `io.liri.fluo.`, readable by sandboxed applications.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use settei::{
    backends::{SettingsBackend, Watch, default_backend},
    engine::{SettingsEngine, global_schemas, system_locale},
    schema::CompiledSchemas,
    value::Value as Setting,
};
use tokio::sync::mpsc;
use zbus::{
    Connection, interface,
    message::Header,
    object_server::SignalEmitter,
    zvariant::{OwnedValue, Value},
};

use crate::{
    frontend,
    portal::{Error, PATH, owned},
};

/// The namespaces this portal offers
pub(crate) const PREFIX: &str = "io.liri.fluo.";

/// A schema and a key that changed
pub(crate) type Change = (String, String);

pub(crate) struct Settings {
    engines: HashMap<String, SettingsEngine>,
    // A watch is Send but not Sync
    _watches: Mutex<Vec<Watch>>,
}

impl Settings {
    /// The settings on this system, and where their changes are reported
    pub(crate) fn load() -> (Self, mpsc::UnboundedReceiver<Change>) {
        let locale = system_locale();
        Self::new(global_schemas(), default_backend(), locale.as_deref())
    }

    pub(crate) fn new(
        schemas: &CompiledSchemas,
        backend: Arc<dyn SettingsBackend>,
        locale: Option<&str>,
    ) -> (Self, mpsc::UnboundedReceiver<Change>) {
        let (sender, receiver) = mpsc::unbounded_channel();
        let mut engines = HashMap::new();
        let mut watches = Vec::new();
        for id in schemas.schemas.keys().filter(|id| id.starts_with(PREFIX)) {
            let engine = match SettingsEngine::with_backend(schemas, id, locale, backend.clone()) {
                Ok(engine) => engine,
                Err(error) => {
                    eprintln!("Cannot offer {id}: {error}");
                    continue;
                }
            };
            let sender = sender.clone();
            let schema = id.clone();
            let callback = Arc::new(move |key: &str| {
                let _ = sender.send((schema.clone(), key.to_owned()));
            });
            match engine.watch(callback) {
                Ok(watch) => watches.push(watch),
                Err(error) => eprintln!("Cannot follow changes to {id}: {error}"),
            }
            engines.insert(id.clone(), engine);
        }
        let settings = Self {
            engines,
            _watches: Mutex::new(watches),
        };
        (settings, receiver)
    }

    fn get(&self, namespace: &str, key: &str) -> Result<OwnedValue, Error> {
        let engine = self
            .engines
            .get(namespace)
            .ok_or_else(|| Error::NotFound(format!("there is no namespace {namespace}")))?;
        let value = engine
            .get(key)
            .map_err(|_| Error::NotFound(format!("{namespace} has no key {key}")))?;
        Ok(to_dbus(value))
    }
}

#[interface(name = "org.freedesktop.impl.portal.Settings")]
impl Settings {
    async fn read_all(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        namespaces: Vec<String>,
    ) -> Result<HashMap<String, HashMap<String, OwnedValue>>, Error> {
        frontend::check(connection, &header).await?;
        let all = self
            .engines
            .iter()
            .filter(|(id, _)| matches(id, &namespaces))
            .map(|(id, engine)| {
                let values = engine
                    .schema()
                    .keys
                    .keys()
                    .filter_map(|key| Some((key.clone(), to_dbus(engine.get(key).ok()?))))
                    .collect();
                (id.clone(), values)
            })
            .collect();
        Ok(all)
    }

    async fn read(
        &self,
        #[zbus(connection)] connection: &Connection,
        #[zbus(header)] header: Header<'_>,
        namespace: &str,
        key: &str,
    ) -> Result<OwnedValue, Error> {
        frontend::check(connection, &header).await?;
        self.get(namespace, key)
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        1
    }

    #[zbus(signal)]
    async fn setting_changed(
        emitter: &SignalEmitter<'_>,
        namespace: &str,
        key: &str,
        value: Value<'_>,
    ) -> zbus::Result<()>;
}

/// Whether `namespace` is asked for: an empty list or an empty string asks for
/// everything, and a trailing `*` matches the rest of the name
fn matches(namespace: &str, patterns: &[String]) -> bool {
    patterns.is_empty()
        || patterns
            .iter()
            .any(|pattern| match pattern.strip_suffix('*') {
                _ if pattern.is_empty() => true,
                Some(prefix) => namespace.starts_with(prefix),
                None => namespace == pattern,
            })
}

fn to_dbus(value: Setting) -> OwnedValue {
    match value {
        Setting::Bool(value) => owned(value),
        Setting::Int32(value) => owned(value),
        Setting::Uint32(value) => owned(value),
        Setting::Int64(value) => owned(value),
        Setting::Uint64(value) => owned(value),
        Setting::Double(value) => owned(value),
        Setting::String(value) | Setting::Color(value) => owned(value),
        Setting::StringArray(value) => owned(value),
    }
}

/// Tells applications about changed settings
pub(crate) async fn follow(connection: Connection, mut changes: mpsc::UnboundedReceiver<Change>) {
    while let Some((namespace, key)) = changes.recv().await {
        let Ok(settings) = connection
            .object_server()
            .interface::<_, Settings>(PATH)
            .await
        else {
            return;
        };
        let value = settings.get().await.get(&namespace, &key);
        let Ok(value) = value else {
            continue;
        };
        let emitter = settings.signal_emitter();
        if let Err(error) =
            Settings::setting_changed(emitter, &namespace, &key, Value::from(value)).await
        {
            eprintln!("Could not emit SettingChanged: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use settei::backends::MemoryBackend;

    use super::*;

    const SCHEMAS: &str = r#"<schemalist>
  <enum id="io.liri.fluo.Mode">
    <value nick="solid" value="0"/>
    <value nick="wallpaper" value="1"/>
  </enum>
  <schema id="io.liri.fluo.test" path="/io/liri/fluo/test/">
    <key name="mode" enum="io.liri.fluo.Mode"><default>solid</default></key>
    <key name="size" type="uint"><default>3</default></key>
    <key name="color" type="color"><default>#336688</default></key>
    <key name="apps" type="stringlist"><default><item>a</item><item>b</item></default></key>
  </schema>
  <schema id="org.example.private" path="/org/example/private/">
    <key name="secret" type="string"><default>hidden</default></key>
  </schema>
</schemalist>"#;

    fn settings() -> (
        Settings,
        mpsc::UnboundedReceiver<Change>,
        Arc<MemoryBackend>,
    ) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("test.settei.xml"), SCHEMAS).unwrap();
        let schemas = CompiledSchemas::compile_dir(dir.path(), true).unwrap();
        let backend = Arc::new(MemoryBackend::default());
        let (settings, changes) = Settings::new(&schemas, backend.clone(), None);
        (settings, changes, backend)
    }

    #[test]
    fn matches_namespaces_as_the_specification_says() {
        let id = "io.liri.fluo.background";
        assert!(matches(id, &[]));
        assert!(matches(id, &["".into()]));
        assert!(matches(id, &[id.into()]));
        assert!(matches(id, &["io.liri.fluo.*".into()]));
        assert!(matches(id, &["org.other".into(), "io.liri.*".into()]));
        assert!(!matches(id, &["io.liri.fluo".into()]));
        assert!(!matches(id, &["org.*".into()]));
    }

    #[test]
    fn offers_only_fluo_schemas_with_dbus_types() {
        let (settings, _changes, _backend) = settings();
        assert_eq!(settings.engines.len(), 1);
        let value = |key: &str| settings.get("io.liri.fluo.test", key).unwrap();
        assert_eq!(&*value("mode"), &Value::from("solid"));
        assert_eq!(&*value("size"), &Value::from(3u32));
        assert_eq!(&*value("color"), &Value::from("#336688"));
        assert_eq!(&*value("apps"), &Value::from(vec!["a", "b"]));
        assert!(matches!(
            settings.get("org.example.private", "secret"),
            Err(Error::NotFound(_))
        ));
        assert!(matches!(
            settings.get("io.liri.fluo.test", "missing"),
            Err(Error::NotFound(_))
        ));
    }

    #[test]
    fn reports_changes() {
        let (settings, mut changes, _backend) = settings();
        settings.engines["io.liri.fluo.test"]
            .set("size", &Setting::Uint32(5))
            .unwrap();
        assert_eq!(
            changes.try_recv().unwrap(),
            ("io.liri.fluo.test".to_owned(), "size".to_owned())
        );
        assert_eq!(
            &*settings.get("io.liri.fluo.test", "size").unwrap(),
            &Value::from(5u32)
        );
    }
}

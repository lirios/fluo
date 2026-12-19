// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `Audio` QML singleton and the `AudioList` models that it owns.

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QMap, QMapPair_QString_QVariant,
    QModelIndex, QString, QVariant,
};
use fluo_audio::{
    Card, Change, Device, Event, Kind as ListKind, Profile, Role, Row, Service, Stream, Value, diff,
};

use self::qobject::{AudioList, Kind, QObject};

/// The role of the model for the first of `Role::ALL`, after `Qt::UserRole`
const FIRST_ROLE: i32 = 0x0100 + 1;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!("cxx-qt-lib/qlist.h");
        type QList_i32 = cxx_qt_lib::QList<i32>;
    }

    unsafe extern "C++Qt" {
        include!(<QtCore/QAbstractListModel>);
        #[qobject]
        type QAbstractListModel;
    }

    #[namespace = "rust::cxxqtlib1"]
    unsafe extern "C++" {
        include!("cxx-qt-lib/common.h");

        #[cxx_name = "make_unique"]
        #[rust_name = "new_audio_list"]
        unsafe fn new_audio_list(parent: *mut QObject) -> UniquePtr<AudioList>;
    }

    /// The list that a volume or a mute belongs to
    #[qenum(Audio)]
    enum Kind {
        Output,
        Input,
        Playback,
        Recording,
    }

    unsafe extern "RustQt" {
        /// Devices, streams or sound cards, with a row for each. All rows have
        /// the roles `key`, `name` and `description`.
        #[qobject]
        #[qml_element]
        #[qml_uncreatable]
        #[base = QAbstractListModel]
        #[qproperty(i32, count, READ, NOTIFY, FINAL)]
        type AudioList = super::AudioListRust;

        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &AudioList, parent: &QModelIndex) -> i32;

        #[qinvokable]
        #[cxx_override]
        fn data(self: &AudioList, index: &QModelIndex, role: i32) -> QVariant;

        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &AudioList) -> QHash_i32_QByteArray;

        #[inherit]
        fn index(self: &AudioList, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(
            self: Pin<&mut AudioList>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );

        /// # Safety
        ///
        /// If you call `begin_insert_rows`, it is your responsibility to ensure `end_insert_rows` is called
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        unsafe fn begin_insert_rows(
            self: Pin<&mut AudioList>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        /// # Safety
        ///
        /// Ends what `begin_insert_rows` began
        #[inherit]
        #[cxx_name = "endInsertRows"]
        unsafe fn end_insert_rows(self: Pin<&mut AudioList>);
        /// # Safety
        ///
        /// If you call `begin_remove_rows`, it is your responsibility to ensure `end_remove_rows` is called
        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        unsafe fn begin_remove_rows(
            self: Pin<&mut AudioList>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        /// # Safety
        ///
        /// Ends what `begin_remove_rows` began
        #[inherit]
        #[cxx_name = "endRemoveRows"]
        unsafe fn end_remove_rows(self: Pin<&mut AudioList>);
    }

    extern "RustQt" {
        /// The sound settings of PulseAudio or pipewire-pulse. What is set
        /// shows in the lists once the server confirms it.
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        // Whether a sound server is answering
        #[qproperty(bool, available, READ, NOTIFY, FINAL)]
        #[qproperty(*mut AudioList, outputs, READ, CONSTANT, FINAL)]
        #[qproperty(*mut AudioList, inputs, READ, CONSTANT, FINAL)]
        // What applications play
        #[qproperty(*mut AudioList, playback, READ, CONSTANT, FINAL)]
        // What applications record
        #[qproperty(*mut AudioList, recording, READ, CONSTANT, FINAL)]
        #[qproperty(*mut AudioList, cards, READ, CONSTANT, FINAL)]
        type Audio = super::AudioRust;

        /// Takes the `name` of an output
        #[qinvokable]
        #[cxx_name = "setDefaultOutput"]
        fn set_default_output(self: &Audio, name: &QString);

        /// Takes the `name` of an input
        #[qinvokable]
        #[cxx_name = "setDefaultInput"]
        fn set_default_input(self: &Audio, name: &QString);

        /// `volume` is 1 at 100%, and at most 1.5
        #[qinvokable]
        #[cxx_name = "setVolume"]
        fn set_volume(self: &Audio, kind: Kind, key: u32, volume: f64);

        #[qinvokable]
        #[cxx_name = "setMuted"]
        fn set_muted(self: &Audio, kind: Kind, key: u32, muted: bool);

        /// Takes the `key` of a card and the `name` of one of its `profiles`
        #[qinvokable]
        #[cxx_name = "setCardProfile"]
        fn set_card_profile(self: &Audio, key: u32, profile: &QString);
    }

    impl cxx_qt::Initialize for Audio {}
    impl cxx_qt::Threading for Audio {}
}

/// A row of any of the lists
#[derive(Clone, PartialEq)]
enum Item {
    Device(Device),
    Stream(Stream),
    Card(Card),
}

impl Row for Item {
    fn key(&self) -> u32 {
        match self {
            Item::Device(device) => device.key(),
            Item::Stream(stream) => stream.key(),
            Item::Card(card) => card.key(),
        }
    }

    fn value(&self, role: Role) -> Option<Value<'_>> {
        match self {
            Item::Device(device) => device.value(role),
            Item::Stream(stream) => stream.value(role),
            Item::Card(card) => card.value(role),
        }
    }
}

/// The number of a role in the model
fn number(role: Role) -> i32 {
    FIRST_ROLE + role as i32
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Key => "key",
        Role::Name => "name",
        Role::Description => "description",
        Role::Volume => "volume",
        Role::Muted => "muted",
        Role::IsDefault => "isDefault",
        Role::IconName => "iconName",
        Role::HasVolume => "hasVolume",
        Role::Profiles => "profiles",
        Role::ActiveProfile => "activeProfile",
    }
}

fn variant(value: Value<'_>) -> QVariant {
    match value {
        Value::Key(key) => QVariant::from(&key),
        Value::Text(text) => QVariant::from(&QString::from(text)),
        Value::Number(number) => QVariant::from(&number),
        Value::Flag(flag) => QVariant::from(&flag),
        Value::Profiles(profiles) => profiles_variant(profiles),
    }
}

/// The profiles as a list of `{name, description}`, which QML reads as an array
/// of objects
fn profiles_variant(profiles: &[Profile]) -> QVariant {
    let mut list = QList::<QVariant>::default();
    for profile in profiles {
        let mut map = QMap::<QMapPair_QString_QVariant>::default();
        map.insert(
            QString::from("name"),
            QVariant::from(&QString::from(&profile.name)),
        );
        map.insert(
            QString::from("description"),
            QVariant::from(&QString::from(&profile.description)),
        );
        list.append(QVariant::from(&map));
    }
    QVariant::from(&list)
}

#[derive(Default)]
pub struct AudioListRust {
    count: i32,
    rows: Vec<Item>,
}

impl qobject::AudioList {
    fn row_count(&self, parent: &QModelIndex) -> i32 {
        if parent.is_valid() {
            0
        } else {
            self.rust().rows.len() as i32
        }
    }

    fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        let row = usize::try_from(index.row())
            .ok()
            .filter(|_| index.is_valid())
            .and_then(|row| self.rust().rows.get(row));
        let role = usize::try_from(role - FIRST_ROLE)
            .ok()
            .and_then(|role| Role::ALL.get(role));
        row.zip(role)
            .and_then(|(row, role)| row.value(*role))
            .map(variant)
            .unwrap_or_default()
    }

    fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut roles = QHash::<QHashPair_i32_QByteArray>::default();
        for role in Role::ALL {
            roles.insert(number(role), QByteArray::from(role_name(role)));
        }
        roles
    }

    /// Takes the new rows, changing only what differs, so that views keep the
    /// delegates of the rows that stay
    fn replace(mut self: Pin<&mut Self>, rows: Vec<Item>) {
        let parent = QModelIndex::default();
        for change in diff(&self.rust().rows, &rows) {
            match change {
                Change::Remove(at) => {
                    let row = at as i32;
                    // Safety: the removal is ended right after
                    unsafe { self.as_mut().begin_remove_rows(&parent, row, row) };
                    self.as_mut().rust_mut().rows.remove(at);
                    unsafe { self.as_mut().end_remove_rows() };
                }
                Change::Insert(at) => {
                    let row = at as i32;
                    // Safety: the insertion is ended right after
                    unsafe { self.as_mut().begin_insert_rows(&parent, row, row) };
                    self.as_mut().rust_mut().rows.insert(at, rows[at].clone());
                    unsafe { self.as_mut().end_insert_rows() };
                }
                Change::Update(at) => {
                    let mut roles = QList::<i32>::default();
                    for role in self.rust().rows[at].changed_roles(&rows[at]) {
                        roles.append(number(role));
                    }
                    self.as_mut().rust_mut().rows[at] = rows[at].clone();
                    let index = self.index(at as i32, 0, &parent);
                    self.as_mut().data_changed(&index, &index, &roles);
                }
            }
        }
        let count = self.rust().rows.len() as i32;
        if self.rust().count != count {
            self.as_mut().rust_mut().count = count;
            self.as_mut().count_changed();
        }
    }
}

pub struct AudioRust {
    available: bool,
    outputs: *mut AudioList,
    inputs: *mut AudioList,
    playback: *mut AudioList,
    recording: *mut AudioList,
    cards: *mut AudioList,
    service: Option<Service>,
}

impl Default for AudioRust {
    fn default() -> Self {
        Self {
            available: false,
            outputs: std::ptr::null_mut(),
            inputs: std::ptr::null_mut(),
            playback: std::ptr::null_mut(),
            recording: std::ptr::null_mut(),
            cards: std::ptr::null_mut(),
            service: None,
        }
    }
}

impl cxx_qt::Initialize for qobject::Audio {
    fn initialize(mut self: Pin<&mut Self>) {
        let parent = self.as_mut().qobject_ptr();
        // The models are children of this object, which deletes them
        let new_list = || unsafe { qobject::new_audio_list(parent) }.into_raw();
        let mut state = self.as_mut().rust_mut();
        state.outputs = new_list();
        state.inputs = new_list();
        state.playback = new_list();
        state.recording = new_list();
        state.cards = new_list();

        let thread = self.qt_thread();
        // The service reports from its own thread, and stops once this object is gone
        let service =
            Service::start(move |event| thread.queue(move |audio| audio.apply(event)).is_ok());
        self.as_mut().rust_mut().service = Some(service);
    }
}

/// # Safety
///
/// The list is one of those that `Audio` owns, and lives as long as it
unsafe fn replace(list: *mut AudioList, rows: Vec<Item>) {
    // Safety: it is not moved
    unsafe { Pin::new_unchecked(&mut *list) }.replace(rows);
}

fn kind(kind: Kind) -> Option<ListKind> {
    Some(match kind {
        Kind::Output => ListKind::Output,
        Kind::Input => ListKind::Input,
        Kind::Playback => ListKind::Playback,
        Kind::Recording => ListKind::Recording,
        _ => return None,
    })
}

impl qobject::Audio {
    /// This object as its base, to be the parent of what it creates
    fn qobject_ptr(self: Pin<&mut Self>) -> *mut QObject {
        // Safety: it is not moved
        let this: *mut Self = unsafe { self.get_unchecked_mut() };
        this.cast()
    }

    fn apply(mut self: Pin<&mut Self>, event: Event) {
        let devices = |devices: Vec<Device>| devices.into_iter().map(Item::Device).collect();
        let streams = |streams: Vec<Stream>| streams.into_iter().map(Item::Stream).collect();
        // Safety of the calls to replace(): the lists are those of this object
        match event {
            Event::Available(available) => {
                if self.rust().available != available {
                    self.as_mut().rust_mut().available = available;
                    self.as_mut().available_changed();
                }
            }
            Event::Outputs(list) => unsafe { replace(self.rust().outputs, devices(list)) },
            Event::Inputs(list) => unsafe { replace(self.rust().inputs, devices(list)) },
            Event::Playback(list) => unsafe { replace(self.rust().playback, streams(list)) },
            Event::Recording(list) => unsafe { replace(self.rust().recording, streams(list)) },
            Event::Cards(list) => unsafe {
                replace(
                    self.rust().cards,
                    list.into_iter().map(Item::Card).collect(),
                )
            },
        }
    }

    fn set_default_output(&self, name: &QString) {
        if let Some(service) = &self.rust().service {
            service.set_default_output(name.to_string());
        }
    }

    fn set_default_input(&self, name: &QString) {
        if let Some(service) = &self.rust().service {
            service.set_default_input(name.to_string());
        }
    }

    fn set_volume(&self, list: Kind, key: u32, volume: f64) {
        if let (Some(service), Some(list)) = (&self.rust().service, kind(list)) {
            service.set_volume(list, key, volume);
        }
    }

    fn set_muted(&self, list: Kind, key: u32, muted: bool) {
        if let (Some(service), Some(list)) = (&self.rust().service, kind(list)) {
            service.set_muted(list, key, muted);
        }
    }

    fn set_card_profile(&self, key: u32, profile: &QString) {
        if let Some(service) = &self.rust().service {
            service.set_card_profile(key, profile.to_string());
        }
    }
}

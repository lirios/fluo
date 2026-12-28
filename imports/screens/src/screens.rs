// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `Screens` QML singleton and the `ScreenList` model that it owns.

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QHash, QHashPair_i32_QByteArray, QList, QMap, QMapPair_QString_QVariant,
    QModelIndex, QRect, QString, QStringList, QVariant,
};
use fluo_screens::{Draft, Event, Screen, Service, Transform, layout};

use self::qobject::{QObject, ScreenList, Side};

/// The role of the model for the first of `ROLES`, after `Qt::UserRole`
const FIRST_ROLE: i32 = 0x0100 + 1;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qrect.h");
        type QRect = cxx_qt_lib::QRect;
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
        #[rust_name = "new_screen_list"]
        unsafe fn new_screen_list(parent: *mut QObject) -> UniquePtr<ScreenList>;
    }

    /// A side of the other screens
    #[qenum(Screens)]
    enum Side {
        Left,
        Right,
        Above,
        Below,
    }

    unsafe extern "RustQt" {
        /// The screens that are plugged in, with the changes that were not
        /// applied yet. The roles are those of `ROLES`.
        #[qobject]
        #[qml_element]
        #[qml_uncreatable]
        #[base = QAbstractListModel]
        #[qproperty(i32, count, READ, NOTIFY, FINAL)]
        type ScreenList = super::ScreenListRust;

        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &ScreenList, parent: &QModelIndex) -> i32;

        #[qinvokable]
        #[cxx_override]
        fn data(self: &ScreenList, index: &QModelIndex, role: i32) -> QVariant;

        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &ScreenList) -> QHash_i32_QByteArray;

        #[inherit]
        fn index(self: &ScreenList, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;

        #[inherit]
        #[qsignal]
        #[cxx_name = "dataChanged"]
        fn data_changed(
            self: Pin<&mut ScreenList>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );

        /// # Safety
        ///
        /// If you call `begin_reset_model`, it is your responsibility to ensure `end_reset_model` is called
        #[inherit]
        #[cxx_name = "beginResetModel"]
        unsafe fn begin_reset_model(self: Pin<&mut ScreenList>);
        /// # Safety
        ///
        /// Ends what `begin_reset_model` began
        #[inherit]
        #[cxx_name = "endResetModel"]
        unsafe fn end_reset_model(self: Pin<&mut ScreenList>);
    }

    extern "RustQt" {
        /// The screens and how they are set up. What is set is a draft until
        /// `apply()`, and what was applied is undone after a while unless it
        /// is confirmed with `keep()`. Screens go by their `name`.
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        // Whether the compositor lets the screens be set up
        #[qproperty(bool, available, READ, NOTIFY, FINAL)]
        #[qproperty(*mut ScreenList, screens, READ, CONSTANT, FINAL)]
        // The names of the screens, in the order of the model
        #[qproperty(QStringList, names, READ, NOTIFY = draft_changed, FINAL)]
        // The part of the desktop that the screens take, in the coordinates of
        // the model, and how many of them are on
        #[qproperty(QRect, desktop, READ, NOTIFY = draft_changed, FINAL)]
        #[qproperty(i32, shown_count, cxx_name = "shownCount", READ, NOTIFY = draft_changed, FINAL)]
        // Whether there is something to apply
        #[qproperty(bool, changed, READ, NOTIFY = draft_changed, FINAL)]
        // Whether the compositor has not answered yet
        #[qproperty(bool, busy, READ, NOTIFY, FINAL)]
        // Whether a setup that was applied waits for `keep()`, and for how long
        #[qproperty(bool, confirming, READ, NOTIFY = confirm_changed, FINAL)]
        #[qproperty(i32, seconds_left, cxx_name = "secondsLeft", READ, NOTIFY = confirm_changed, FINAL)]
        type Screens = super::ScreensRust;

        #[qsignal]
        #[cxx_name = "draftChanged"]
        fn draft_changed(self: Pin<&mut Screens>);

        #[qsignal]
        #[cxx_name = "confirmChanged"]
        fn confirm_changed(self: Pin<&mut Screens>);

        /// What was applied does not work, and the screens are as before
        #[qsignal]
        #[cxx_name = "applyFailed"]
        fn apply_failed(self: Pin<&mut Screens>);

        /// The only screen that is on stays on
        #[qinvokable]
        #[cxx_name = "setEnabled"]
        fn set_enabled(self: Pin<&mut Screens>, name: &QString, enabled: bool);

        #[qinvokable]
        #[cxx_name = "setResolution"]
        fn set_resolution(self: Pin<&mut Screens>, name: &QString, width: i32, height: i32);

        /// Takes one of the `refreshRates`, in millihertz
        #[qinvokable]
        #[cxx_name = "setRefreshRate"]
        fn set_refresh_rate(self: Pin<&mut Screens>, name: &QString, refresh_rate: i32);

        #[qinvokable]
        #[cxx_name = "setScale"]
        fn set_scale(self: Pin<&mut Screens>, name: &QString, scale: f64);

        /// Takes a number of `wl_output.transform`
        #[qinvokable]
        #[cxx_name = "setTransform"]
        fn set_transform(self: Pin<&mut Screens>, name: &QString, transform: i32);

        /// Puts a screen as close to a position as the others allow
        #[qinvokable]
        #[cxx_name = "moveTo"]
        fn move_to(self: Pin<&mut Screens>, name: &QString, x: f64, y: f64);

        /// Puts a screen on a side of the others
        #[qinvokable]
        #[cxx_name = "placeBeside"]
        fn place_beside(self: Pin<&mut Screens>, name: &QString, side: Side);

        /// Forgets what was not applied
        #[qinvokable]
        fn reset(self: Pin<&mut Screens>);

        #[qinvokable]
        fn apply(self: Pin<&mut Screens>);

        /// Confirms the setup that was applied
        #[qinvokable]
        fn keep(self: &Screens);

        /// Goes back to the setup before the one that was applied
        #[qinvokable]
        fn revert(self: &Screens);
    }

    impl cxx_qt::Initialize for Screens {}
    impl cxx_qt::Threading for Screens {}
}

/// The roles of the model, and what a screen has for each. They are not named
/// as properties of items, so that these can be delegates.
type Role = (&'static str, fn(&Row) -> QVariant);

const ROLES: [Role; 17] = [
    // The connector
    ("name", |row| text(&row.screen.name)),
    ("make", |row| text(&row.screen.make)),
    // Empty when the monitor does not say
    ("modelName", |row| text(&row.screen.model)),
    ("builtIn", |row| QVariant::from(&row.screen.is_built_in())),
    ("shown", |row| QVariant::from(&row.screen.setup.enabled)),
    // Whether it is the only one that is on, which has to stay so
    ("lastOn", |row| QVariant::from(&row.last_on)),
    // On the desktop, in logical pixels
    ("desktopX", |row| QVariant::from(&row.position().0)),
    ("desktopY", |row| QVariant::from(&row.position().1)),
    ("desktopWidth", |row| QVariant::from(&row.screen.size().0)),
    ("desktopHeight", |row| QVariant::from(&row.screen.size().1)),
    // `{width, height}` of the mode, and of the ones to choose from
    ("resolution", |row| resolution(row.mode_size())),
    ("resolutions", |row| {
        list(row.screen.resolutions().into_iter().map(resolution))
    }),
    // In millihertz
    ("refreshRate", |row| {
        QVariant::from(&row.screen.setup.mode.map_or(0, |mode| mode.refresh))
    }),
    ("refreshRates", |row| {
        let rates = row.screen.refresh_rates(row.mode_size());
        list(rates.iter().map(QVariant::from))
    }),
    ("scaleFactor", |row| QVariant::from(&row.screen.setup.scale)),
    ("scaleFactors", |row| {
        list(row.screen.scales().iter().map(QVariant::from))
    }),
    // A number of `wl_output.transform`
    ("orientation", |row| {
        QVariant::from(&row.screen.setup.transform.number())
    }),
];

fn text(text: &str) -> QVariant {
    QVariant::from(&QString::from(text))
}

/// What QML reads as an array
fn list(items: impl Iterator<Item = QVariant>) -> QVariant {
    let mut list = QList::<QVariant>::default();
    for item in items {
        list.append(item);
    }
    QVariant::from(&list)
}

/// What QML reads as an object
fn resolution((width, height): (i32, i32)) -> QVariant {
    let mut map = QMap::<QMapPair_QString_QVariant>::default();
    map.insert(QString::from("width"), QVariant::from(&width));
    map.insert(QString::from("height"), QVariant::from(&height));
    QVariant::from(&map)
}

#[derive(Clone, PartialEq)]
struct Row {
    screen: Screen,
    last_on: bool,
}

impl Row {
    fn position(&self) -> (i32, i32) {
        self.screen.setup.position.unwrap_or_default()
    }

    fn mode_size(&self) -> (i32, i32) {
        self.screen.setup.mode.map_or((0, 0), |mode| mode.size())
    }
}

#[derive(Default)]
pub struct ScreenListRust {
    count: i32,
    rows: Vec<Row>,
}

impl qobject::ScreenList {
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
            .and_then(|role| ROLES.get(role));
        row.zip(role)
            .map(|(row, (_, value))| value(row))
            .unwrap_or_default()
    }

    fn role_names(&self) -> QHash<QHashPair_i32_QByteArray> {
        let mut roles = QHash::<QHashPair_i32_QByteArray>::default();
        for (role, (name, _)) in (FIRST_ROLE..).zip(ROLES) {
            roles.insert(role, QByteArray::from(name));
        }
        roles
    }

    /// Takes the new rows. Views keep their delegates, unless other screens
    /// were plugged in.
    fn replace(mut self: Pin<&mut Self>, rows: Vec<Row>) {
        let names = |rows: &[Row]| -> Vec<String> {
            rows.iter().map(|row| row.screen.name.clone()).collect()
        };
        if names(&self.rust().rows) != names(&rows) {
            // Safety: the reset is ended right after
            unsafe { self.as_mut().begin_reset_model() };
            self.as_mut().rust_mut().rows = rows;
            unsafe { self.as_mut().end_reset_model() };
            let count = self.rust().rows.len() as i32;
            if self.rust().count != count {
                self.as_mut().rust_mut().count = count;
                self.as_mut().count_changed();
            }
            return;
        }
        for (at, row) in rows.into_iter().enumerate() {
            let old = &self.rust().rows[at];
            if *old == row {
                continue;
            }
            let mut roles = QList::<i32>::default();
            for (role, (_, value)) in (FIRST_ROLE..).zip(ROLES) {
                if value(old) != value(&row) {
                    roles.append(role);
                }
            }
            self.as_mut().rust_mut().rows[at] = row;
            let index = self.index(at as i32, 0, &QModelIndex::default());
            self.as_mut().data_changed(&index, &index, &roles);
        }
    }
}

pub struct ScreensRust {
    available: bool,
    screens: *mut ScreenList,
    names: QStringList,
    desktop: QRect,
    shown_count: i32,
    changed: bool,
    busy: bool,
    confirming: bool,
    seconds_left: i32,
    draft: Draft,
    service: Option<Service>,
}

impl Default for ScreensRust {
    fn default() -> Self {
        Self {
            available: false,
            screens: std::ptr::null_mut(),
            names: QStringList::default(),
            desktop: QRect::default(),
            shown_count: 0,
            changed: false,
            busy: false,
            confirming: false,
            seconds_left: 0,
            draft: Draft::default(),
            service: None,
        }
    }
}

impl cxx_qt::Initialize for qobject::Screens {
    fn initialize(mut self: Pin<&mut Self>) {
        // Safety: it is not moved
        let this: *mut Self = unsafe { self.as_mut().get_unchecked_mut() };
        // The model is a child of this object, which deletes it
        let screens = unsafe { qobject::new_screen_list(this.cast::<QObject>()) }.into_raw();
        self.as_mut().rust_mut().screens = screens;

        let thread = self.qt_thread();
        // The service reports from its own thread, and stops once this object is gone
        let service =
            Service::start(move |event| thread.queue(move |screens| screens.follow(event)).is_ok());
        self.as_mut().rust_mut().service = Some(service);
    }
}

impl qobject::Screens {
    fn follow(mut self: Pin<&mut Self>, event: Event) {
        match event {
            Event::Available(available) => {
                if self.rust().available != available {
                    self.as_mut().rust_mut().available = available;
                    self.as_mut().available_changed();
                }
                if !available {
                    self.as_mut().set_busy(false);
                }
            }
            Event::Screens(screens) => self.edit(|draft| draft.update(screens)),
            Event::Applied(worked) => {
                self.as_mut().set_busy(false);
                if !worked {
                    self.as_mut().apply_failed();
                }
            }
            Event::Confirm(left) => {
                let mut state = self.as_mut().rust_mut();
                state.confirming = left.is_some();
                state.seconds_left = left.unwrap_or_default() as i32;
                self.as_mut().confirm_changed();
            }
        }
    }

    fn set_busy(mut self: Pin<&mut Self>, busy: bool) {
        if self.rust().busy != busy {
            self.as_mut().rust_mut().busy = busy;
            self.as_mut().busy_changed();
        }
    }

    /// Changes the draft, and shows it
    fn edit(mut self: Pin<&mut Self>, change: impl FnOnce(&mut Draft)) {
        let mut state = self.as_mut().rust_mut();
        change(&mut state.draft);
        let draft = &state.draft;
        let rows: Vec<_> = draft
            .screens()
            .iter()
            .map(|screen| Row {
                screen: screen.clone(),
                last_on: draft.is_last_on(&screen.name),
            })
            .collect();
        let mut names = QStringList::default();
        for screen in draft.screens() {
            names.append(QString::from(&screen.name));
        }
        let desktop = draft.desktop();
        let changed = draft.is_changed();
        state.desktop = QRect::new(desktop.x, desktop.y, desktop.width, desktop.height);
        state.names = names;
        state.shown_count = rows.iter().filter(|row| row.screen.setup.enabled).count() as i32;
        state.changed = changed;
        let screens = state.screens;
        // Safety: the list is that of this object, and is not moved
        unsafe { Pin::new_unchecked(&mut *screens) }.replace(rows);
        self.as_mut().draft_changed();
    }

    fn set_enabled(self: Pin<&mut Self>, name: &QString, enabled: bool) {
        self.edit(|draft| draft.set_enabled(&name.to_string(), enabled));
    }

    fn set_resolution(self: Pin<&mut Self>, name: &QString, width: i32, height: i32) {
        self.edit(|draft| draft.set_resolution(&name.to_string(), (width, height)));
    }

    fn set_refresh_rate(self: Pin<&mut Self>, name: &QString, refresh_rate: i32) {
        self.edit(|draft| draft.set_refresh_rate(&name.to_string(), refresh_rate));
    }

    fn set_scale(self: Pin<&mut Self>, name: &QString, scale: f64) {
        self.edit(|draft| draft.set_scale(&name.to_string(), scale));
    }

    fn set_transform(self: Pin<&mut Self>, name: &QString, transform: i32) {
        if let Some(transform) = Transform::from_number(transform) {
            self.edit(|draft| draft.set_transform(&name.to_string(), transform));
        }
    }

    fn move_to(self: Pin<&mut Self>, name: &QString, x: f64, y: f64) {
        let position = (x.round() as i32, y.round() as i32);
        self.edit(|draft| draft.move_to(&name.to_string(), position));
    }

    fn place_beside(self: Pin<&mut Self>, name: &QString, side: Side) {
        let side = match side {
            Side::Left => layout::Side::Left,
            Side::Right => layout::Side::Right,
            Side::Above => layout::Side::Above,
            Side::Below => layout::Side::Below,
            _ => return,
        };
        self.edit(|draft| draft.place_beside(&name.to_string(), side));
    }

    fn reset(self: Pin<&mut Self>) {
        self.edit(Draft::reset);
    }

    fn apply(mut self: Pin<&mut Self>) {
        if self.rust().busy || !self.rust().available {
            return;
        }
        self.as_mut().set_busy(true);
        let state = self.rust();
        if let Some(service) = &state.service {
            service.apply(state.draft.setups());
        }
    }

    fn keep(&self) {
        if let Some(service) = &self.rust().service {
            service.keep();
        }
    }

    fn revert(&self) {
        if let Some(service) = &self.rust().service {
            service.revert();
        }
    }
}

// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `Dialogs` QML singleton.

// For the signal of a request, which cxx-qt does not let carry the attribute
#![allow(clippy::too_many_arguments)]

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{QList, QMap, QMapPair_QString_QVariant, QString, QStringList, QVariant};
use fluo_dialogs::{AccessRequest, AppChooserRequest, Choice, Event, LauncherRequest, Service};

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
        include!("cxx-qt-lib/qlist.h");
        type QList_QVariant = cxx_qt_lib::QList<cxx_qt_lib::QVariant>;
    }

    extern "RustQt" {
        /// The dialogs that the portal asks the shell for. They come one at a
        /// time, each with a ticket to answer it with.
        ///
        /// Every text of a request may come from an application, so it must
        /// be shown as plain text.
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        // Whether the portal can reach the shell
        #[qproperty(bool, available, READ, NOTIFY, FINAL)]
        type Dialogs = super::DialogsRust;

        /// Ask the user to allow or deny something. `deny_label`,
        /// `grant_label` and `icon` may be empty.
        ///
        /// With an empty `kind` the texts are `title`, `subtitle` and `body`.
        /// Otherwise the shell writes them: `account` asks to share the
        /// user's name, `subject`, and picture, `image`, for the reason in
        /// `body`; `background` asks whether the application named `subject`
        /// may go on without a window, with a choice of `allow` or `forbid`;
        /// `usb` asks for the USB devices in `choices`; `wallpaper` asks to
        /// show `image` on the desktop.
        ///
        /// Each of `choices` has an `id`, a `label`, `options` with an `id`
        /// and a `label` each, and the `selected` value. Without options it
        /// is a yes or no choice, selected as `true` or `false`.
        #[qsignal]
        #[cxx_name = "accessRequested"]
        fn access_requested(
            self: Pin<&mut Dialogs>,
            ticket: u32,
            app_id: QString,
            kind: QString,
            subject: QString,
            image: QString,
            title: QString,
            subtitle: QString,
            body: QString,
            deny_label: QString,
            grant_label: QString,
            icon: QString,
            choices: QList_QVariant,
        );

        /// Ask the user to pick one of `choices`, desktop file IDs without
        /// `.desktop`, to open `uri` or `filename` with. Any of these two and
        /// `last_choice`, the one picked before, may be empty.
        #[qsignal]
        #[cxx_name = "appChooserRequested"]
        fn app_chooser_requested(
            self: Pin<&mut Dialogs>,
            ticket: u32,
            app_id: QString,
            choices: QStringList,
            last_choice: QString,
            uri: QString,
            filename: QString,
        );

        /// Ask the user to confirm a launcher that an application installs,
        /// named `name`, which may be changed when `editable_name` is true.
        /// `icon` may be empty, and `address` is only set for a web
        /// application.
        #[qsignal]
        #[cxx_name = "launcherRequested"]
        fn launcher_requested(
            self: Pin<&mut Dialogs>,
            ticket: u32,
            app_id: QString,
            name: QString,
            icon: QString,
            address: QString,
            editable_name: bool,
        );

        /// Offer these applications instead
        #[qsignal]
        #[cxx_name = "choicesChanged"]
        fn choices_changed(self: Pin<&mut Dialogs>, ticket: u32, choices: QStringList);

        /// The request needs no answer any more: take its dialog down
        #[qsignal]
        #[cxx_name = "requestClosed"]
        fn request_closed(self: Pin<&mut Dialogs>, ticket: u32);

        /// The user allows it, with the selected value of each choice, in
        /// their order
        #[qinvokable]
        fn grant(self: Pin<&mut Dialogs>, ticket: u32, selected: &QStringList);

        /// The user picks the application to use, or confirms a launcher with
        /// its name
        #[qinvokable]
        fn choose(self: Pin<&mut Dialogs>, ticket: u32, value: &QString);

        /// The user refuses
        #[qinvokable]
        fn deny(self: Pin<&mut Dialogs>, ticket: u32);
    }

    impl cxx_qt::Initialize for Dialogs {}
    impl cxx_qt::Threading for Dialogs {}
}

#[derive(Default)]
pub struct DialogsRust {
    available: bool,
    service: Option<Service>,
}

impl cxx_qt::Initialize for qobject::Dialogs {
    fn initialize(mut self: Pin<&mut Self>) {
        let thread = self.qt_thread();
        // The service reports from other threads, and stops once this object
        // is gone
        let service = Service::start(move |event| {
            // Only fails when this object is gone, and the service with it
            let _ = thread.queue(move |dialogs| dialogs.apply(event));
        });
        self.as_mut().rust_mut().service = Some(service);
    }
}

impl qobject::Dialogs {
    fn grant(self: Pin<&mut Self>, ticket: u32, selected: &QStringList) {
        let selected: Vec<String> = selected.iter().map(ToString::to_string).collect();
        if let Some(service) = &self.rust().service {
            service.grant(ticket, &selected);
        }
    }

    fn choose(self: Pin<&mut Self>, ticket: u32, value: &QString) {
        if let Some(service) = &self.rust().service {
            service.choose(ticket, &value.to_string());
        }
    }

    fn deny(self: Pin<&mut Self>, ticket: u32) {
        if let Some(service) = &self.rust().service {
            service.deny(ticket);
        }
    }

    /// Takes what the service says, on the Qt thread
    fn apply(mut self: Pin<&mut Self>, event: Event) {
        match event {
            Event::Serving => {
                self.as_mut().rust_mut().available = true;
                self.available_changed();
            }
            Event::Access { ticket, request } => self.access(ticket, &request),
            Event::AppChooser { ticket, request } => self.app_chooser(ticket, &request),
            Event::Launcher { ticket, request } => self.launcher(ticket, &request),
            Event::Choices { ticket, choices } => self.choices_changed(ticket, strings(&choices)),
            Event::Closed { ticket } => self.request_closed(ticket),
        }
    }

    fn access(self: Pin<&mut Self>, ticket: u32, request: &AccessRequest) {
        self.access_requested(
            ticket,
            QString::from(&request.app_id),
            QString::from(&request.kind),
            QString::from(&request.subject),
            QString::from(&request.image),
            QString::from(&request.title),
            QString::from(&request.subtitle),
            QString::from(&request.body),
            QString::from(&request.deny_label),
            QString::from(&request.grant_label),
            QString::from(&request.icon),
            list(request.choices.iter().map(choice)),
        );
    }

    fn launcher(self: Pin<&mut Self>, ticket: u32, request: &LauncherRequest) {
        self.launcher_requested(
            ticket,
            QString::from(&request.app_id),
            QString::from(&request.name),
            QString::from(&request.icon),
            QString::from(&request.address),
            request.editable_name,
        );
    }

    fn app_chooser(self: Pin<&mut Self>, ticket: u32, request: &AppChooserRequest) {
        self.app_chooser_requested(
            ticket,
            QString::from(&request.app_id),
            strings(&request.choices),
            QString::from(&request.last_choice),
            QString::from(&request.uri),
            QString::from(&request.filename),
        );
    }
}

fn strings(items: &[String]) -> QStringList {
    let mut list = QList::<QString>::default();
    for item in items {
        list.append(QString::from(item));
    }
    QStringList::from(&list)
}

/// A choice as a JavaScript object
fn choice(choice: &Choice) -> QVariant {
    let options = choice
        .options
        .iter()
        .map(|(id, label)| object([("id", text(id)), ("label", text(label))]));
    object([
        ("id", text(&choice.id)),
        ("label", text(&choice.label)),
        ("options", QVariant::from(&list(options))),
        ("selected", text(&choice.selected)),
    ])
}

fn text(value: &str) -> QVariant {
    QVariant::from(&QString::from(value))
}

fn list(items: impl Iterator<Item = QVariant>) -> QList<QVariant> {
    let mut list = QList::default();
    for item in items {
        list.append(item);
    }
    list
}

fn object<const N: usize>(fields: [(&str, QVariant); N]) -> QVariant {
    let mut map = QMap::<QMapPair_QString_QVariant>::default();
    for (key, value) in fields {
        map.insert(QString::from(key), value);
    }
    QVariant::from(&map)
}

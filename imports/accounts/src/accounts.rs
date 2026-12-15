// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `Accounts` singleton, the `UserAccount`s it hands out and the
//! `UsersModel` that lists them.

use core::pin::Pin;
use std::{collections::HashMap, sync::Arc};

use cxx::UniquePtr;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::{
    QByteArray, QDateTime, QHash, QList, QMap, QMapPair_QString_QVariant, QModelIndex,
    QObjectMutPtr, QString, QStringList, QTimeZone, QUrl, QVariant,
};
use fluo_accounts::{
    Event, ExpirationPolicy, Failure, Found, LoginEntry, Request, Service, UserCall, UserProps,
};

use self::qobject::{AccountType, PasswordMode, QObject, UserAccount, UsersModel};

/// The role of the model that holds the user
const USER_ROLE: i32 = 0x0100 + 1;

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qstringlist.h");
        type QStringList = cxx_qt_lib::QStringList;
        include!("cxx-qt-lib/qdatetime.h");
        type QDateTime = cxx_qt_lib::QDateTime;
        include!("cxx-qt-lib/qurl.h");
        type QUrl = cxx_qt_lib::QUrl;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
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
        #[rust_name = "new_user_account"]
        unsafe fn new_user_account(parent: *mut QObject) -> UniquePtr<UserAccount>;

        #[cxx_name = "make_unique"]
        #[rust_name = "new_users_model"]
        unsafe fn new_users_model(parent: *mut QObject) -> UniquePtr<UsersModel>;
    }

    #[qenum(UserAccount)]
    enum AccountType {
        Standard,
        Administrator,
    }

    #[qenum(UserAccount)]
    enum PasswordMode {
        Regular,
        SetAtLogin,
        NoPassword,
    }

    extern "RustQt" {
        /// One org.freedesktop.Accounts.User object. Properties are read-only:
        /// use the setters, which update them once the daemon confirms the
        /// change and emit `requestFailed()` otherwise.
        #[qobject]
        #[qml_element]
        #[qml_uncreatable]
        #[qproperty(bool, loaded, cxx_name = "loaded", READ, NOTIFY, FINAL)]
        #[qproperty(QString, user_name, cxx_name = "userName", READ, NOTIFY, FINAL)]
        #[qproperty(QString, real_name, cxx_name = "realName", READ, NOTIFY, FINAL)]
        #[qproperty(
            QString,
            home_directory,
            cxx_name = "homeDirectory",
            READ,
            NOTIFY,
            FINAL
        )]
        #[qproperty(QString, shell, cxx_name = "shell", READ, NOTIFY, FINAL)]
        #[qproperty(QString, email, cxx_name = "email", READ, NOTIFY, FINAL)]
        #[qproperty(QString, language, cxx_name = "language", READ, NOTIFY, FINAL)]
        #[qproperty(QStringList, languages, cxx_name = "languages", READ, NOTIFY, FINAL)]
        #[qproperty(QString, session, cxx_name = "session", READ, NOTIFY, FINAL)]
        #[qproperty(QString, session_type, cxx_name = "sessionType", READ, NOTIFY, FINAL)]
        #[qproperty(QString, x_session, cxx_name = "xSession", READ, NOTIFY, FINAL)]
        #[qproperty(QString, location, cxx_name = "location", READ, NOTIFY, FINAL)]
        #[qproperty(i64, login_frequency, cxx_name = "loginFrequency", READ, NOTIFY, FINAL)]
        #[qproperty(QString, icon_file, cxx_name = "iconFile", READ, NOTIFY, FINAL)]
        #[qproperty(bool, saved, cxx_name = "saved", READ, NOTIFY, FINAL)]
        #[qproperty(bool, locked, cxx_name = "locked", READ, NOTIFY, FINAL)]
        #[qproperty(QString, password_hint, cxx_name = "passwordHint", READ, NOTIFY, FINAL)]
        #[qproperty(
            bool,
            automatic_login,
            cxx_name = "automaticLogin",
            READ,
            NOTIFY,
            FINAL
        )]
        #[qproperty(bool, system_account, cxx_name = "systemAccount", READ, NOTIFY, FINAL)]
        #[qproperty(bool, local_account, cxx_name = "localAccount", READ, NOTIFY, FINAL)]
        #[qproperty(bool, uses_homed, cxx_name = "usesHomed", READ, NOTIFY, FINAL)]
        #[qproperty(i64, user_id, cxx_name = "userId", READ, NOTIFY, FINAL)]
        #[qproperty(
            AccountType,
            account_type,
            cxx_name = "accountType",
            READ,
            NOTIFY,
            FINAL
        )]
        #[qproperty(
            PasswordMode,
            password_mode,
            cxx_name = "passwordMode",
            READ,
            NOTIFY,
            FINAL
        )]
        #[qproperty(QDateTime, login_time, cxx_name = "loginTime", READ, NOTIFY, FINAL)]
        #[qproperty(QString, display_name, cxx_name = "displayName", READ, NOTIFY, FINAL)]
        #[qproperty(QUrl, icon_source, cxx_name = "iconSource", READ, NOTIFY, FINAL)]
        #[qproperty(
            QVariant,
            login_history,
            cxx_name = "loginHistory",
            READ,
            NOTIFY,
            FINAL
        )]
        #[qproperty(
            QVariant,
            expiration_policy,
            cxx_name = "expirationPolicy",
            READ,
            NOTIFY,
            FINAL
        )]
        type UserAccount = super::UserAccountRust;

        #[qinvokable]
        #[cxx_name = "setUserName"]
        fn set_user_name(self: Pin<&mut UserAccount>, value: &QString);

        #[qinvokable]
        #[cxx_name = "setRealName"]
        fn set_real_name(self: Pin<&mut UserAccount>, value: &QString);

        #[qinvokable]
        #[cxx_name = "setEmail"]
        fn set_email(self: Pin<&mut UserAccount>, value: &QString);

        #[qinvokable]
        #[cxx_name = "setLanguage"]
        fn set_language(self: Pin<&mut UserAccount>, value: &QString);

        #[qinvokable]
        #[cxx_name = "setSession"]
        fn set_session(self: Pin<&mut UserAccount>, value: &QString);

        #[qinvokable]
        #[cxx_name = "setSessionType"]
        fn set_session_type(self: Pin<&mut UserAccount>, value: &QString);

        #[qinvokable]
        #[cxx_name = "setXSession"]
        fn set_x_session(self: Pin<&mut UserAccount>, value: &QString);

        #[qinvokable]
        #[cxx_name = "setLocation"]
        fn set_location(self: Pin<&mut UserAccount>, value: &QString);

        #[qinvokable]
        #[cxx_name = "setHomeDirectory"]
        fn set_home_directory(self: Pin<&mut UserAccount>, value: &QString);

        #[qinvokable]
        #[cxx_name = "setShell"]
        fn set_shell(self: Pin<&mut UserAccount>, value: &QString);

        #[qinvokable]
        #[cxx_name = "setIconFile"]
        fn set_icon_file(self: Pin<&mut UserAccount>, value: &QString);

        #[qinvokable]
        #[cxx_name = "setPasswordHint"]
        fn set_password_hint(self: Pin<&mut UserAccount>, value: &QString);

        #[qinvokable]
        #[cxx_name = "setLanguages"]
        fn set_languages(self: Pin<&mut UserAccount>, languages: &QStringList);

        #[qinvokable]
        #[cxx_name = "setLocked"]
        fn set_locked(self: Pin<&mut UserAccount>, locked: bool);

        #[qinvokable]
        #[cxx_name = "setAccountType"]
        fn set_account_type(self: Pin<&mut UserAccount>, account_type: AccountType);

        #[qinvokable]
        #[cxx_name = "setPasswordMode"]
        fn set_password_mode(self: Pin<&mut UserAccount>, mode: PasswordMode);

        #[qinvokable]
        #[cxx_name = "setAutomaticLogin"]
        fn set_automatic_login(self: Pin<&mut UserAccount>, enabled: bool);

        /// The password is hashed locally, the daemon never receives it in clear
        #[qinvokable]
        #[cxx_name = "setPassword"]
        fn set_password(self: Pin<&mut UserAccount>, password: &QString, hint: &QString);

        #[qinvokable]
        #[cxx_name = "setPassword"]
        fn set_password_without_hint(self: Pin<&mut UserAccount>, password: &QString);

        /// Not read automatically, because it requires authorization
        #[qinvokable]
        #[cxx_name = "loadExpirationPolicy"]
        fn load_expiration_policy(self: Pin<&mut UserAccount>);

        /// The daemon does not announce expiration changes, call
        /// `loadExpirationPolicy()` to read them again. A negative number of
        /// days removes that limit.
        #[qinvokable]
        #[cxx_name = "setPasswordExpirationPolicy"]
        fn set_password_expiration_policy(
            self: Pin<&mut UserAccount>,
            min_days_between_changes: i64,
            max_days_between_changes: i64,
            days_to_warn: i64,
            days_after_expiration_until_lock: i64,
        );

        /// An invalid date means that the account never expires
        #[qinvokable]
        #[cxx_name = "setAccountExpiration"]
        fn set_account_expiration(self: Pin<&mut UserAccount>, expiration: &QDateTime);

        /// The daemon took the password given to `setPassword()`
        #[qsignal]
        #[cxx_name = "passwordSet"]
        fn password_set(self: Pin<&mut UserAccount>);

        #[qsignal]
        #[cxx_name = "requestFailed"]
        fn request_failed(
            self: Pin<&mut UserAccount>,
            method: QString,
            error_name: QString,
            error_message: QString,
        );
    }

    extern "RustQt" {
        /// The accounts listed by AccountsService, exposed through the `user` role
        #[qobject]
        #[qml_element]
        #[qml_uncreatable]
        #[base = QAbstractListModel]
        #[qproperty(i32, count, READ, NOTIFY, FINAL)]
        type UsersModel = super::UsersModelRust;

        /// # Safety
        ///
        /// The model owns no user, and the caller keeps the object alive while it is listed
        #[qinvokable]
        unsafe fn get(self: &UsersModel, row: i32) -> *mut UserAccount;

        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "rowCount"]
        fn row_count(self: &UsersModel, parent: &QModelIndex) -> i32;

        #[qinvokable]
        #[cxx_override]
        fn data(self: &UsersModel, index: &QModelIndex, role: i32) -> QVariant;

        #[qinvokable]
        #[cxx_override]
        #[cxx_name = "roleNames"]
        fn role_names(self: &UsersModel) -> QHash_i32_QByteArray;

        /// # Safety
        ///
        /// If you call `begin_insert_rows`, it is your responsibility to ensure `end_insert_rows` is called
        #[inherit]
        #[cxx_name = "beginInsertRows"]
        unsafe fn begin_insert_rows(
            self: Pin<&mut UsersModel>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        /// # Safety
        ///
        /// Ends what `begin_insert_rows` began
        #[inherit]
        #[cxx_name = "endInsertRows"]
        unsafe fn end_insert_rows(self: Pin<&mut UsersModel>);
        /// # Safety
        ///
        /// If you call `begin_remove_rows`, it is your responsibility to ensure `end_remove_rows` is called
        #[inherit]
        #[cxx_name = "beginRemoveRows"]
        unsafe fn begin_remove_rows(
            self: Pin<&mut UsersModel>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        /// # Safety
        ///
        /// Ends what `begin_remove_rows` began
        #[inherit]
        #[cxx_name = "endRemoveRows"]
        unsafe fn end_remove_rows(self: Pin<&mut UsersModel>);
    }

    extern "RustQt" {
        /// Frontend to the org.freedesktop.Accounts system service. Every
        /// method is asynchronous and reports errors with `requestFailed()`.
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        // Whether the daemon is answering
        #[qproperty(bool, available, READ, NOTIFY, FINAL)]
        #[qproperty(
            QString,
            daemon_version,
            cxx_name = "daemonVersion",
            READ,
            NOTIFY,
            FINAL
        )]
        #[qproperty(bool, has_no_users, cxx_name = "hasNoUsers", READ, NOTIFY, FINAL)]
        #[qproperty(
            bool,
            has_multiple_users,
            cxx_name = "hasMultipleUsers",
            READ,
            NOTIFY,
            FINAL
        )]
        // The account running this process, null until loaded
        #[qproperty(*mut UserAccount, current_user, cxx_name = "currentUser", READ, NOTIFY, FINAL)]
        #[qproperty(*mut UsersModel, users, READ, CONSTANT, FINAL)]
        // Languages of all users, most used first. Empty until
        // `loadUsersLanguages()` is called
        #[qproperty(
            QStringList,
            users_languages,
            cxx_name = "usersLanguages",
            READ,
            NOTIFY,
            FINAL
        )]
        type Accounts = super::AccountsRust;

        #[qinvokable]
        #[cxx_name = "loadUsersLanguages"]
        fn load_users_languages(self: Pin<&mut Accounts>);

        /// Emit `userFound()`
        #[qinvokable]
        #[cxx_name = "findUserById"]
        fn find_user_by_id(self: Pin<&mut Accounts>, user_id: i64);

        #[qinvokable]
        #[cxx_name = "findUserByName"]
        fn find_user_by_name(self: Pin<&mut Accounts>, user_name: &QString);

        /// Emits `userCreated()`
        #[qinvokable]
        #[cxx_name = "createUser"]
        fn create_user(
            self: Pin<&mut Accounts>,
            user_name: &QString,
            real_name: &QString,
            account_type: AccountType,
        );

        #[qinvokable]
        #[cxx_name = "createUser"]
        fn create_standard_user(self: Pin<&mut Accounts>, user_name: &QString, real_name: &QString);

        #[qinvokable]
        #[cxx_name = "deleteUser"]
        fn delete_user(self: Pin<&mut Accounts>, user_id: i64, remove_files: bool);

        /// Add an account to the users model
        #[qinvokable]
        #[cxx_name = "cacheUser"]
        fn cache_user(self: Pin<&mut Accounts>, user_name: &QString);

        /// Remove an account from the users model
        #[qinvokable]
        #[cxx_name = "uncacheUser"]
        fn uncache_user(self: Pin<&mut Accounts>, user_name: &QString);

        /// # Safety
        ///
        /// The user is owned by `Accounts`
        #[qsignal]
        #[cxx_name = "userFound"]
        unsafe fn user_found(self: Pin<&mut Accounts>, user: *mut UserAccount);

        /// # Safety
        ///
        /// The user is owned by `Accounts`
        #[qsignal]
        #[cxx_name = "userCreated"]
        unsafe fn user_created(self: Pin<&mut Accounts>, user: *mut UserAccount);

        #[qsignal]
        #[cxx_name = "requestFailed"]
        fn request_failed(
            self: Pin<&mut Accounts>,
            method: QString,
            error_name: QString,
            error_message: QString,
        );
    }

    impl cxx_qt::Initialize for Accounts {}
    impl cxx_qt::Threading for Accounts {}
}

/// The properties as Rust types, for [`qobject::UserAccount`]
pub struct UserAccountRust {
    loaded: bool,
    user_name: QString,
    real_name: QString,
    home_directory: QString,
    shell: QString,
    email: QString,
    language: QString,
    languages: QStringList,
    session: QString,
    session_type: QString,
    x_session: QString,
    location: QString,
    login_frequency: i64,
    icon_file: QString,
    saved: bool,
    locked: bool,
    password_hint: QString,
    automatic_login: bool,
    system_account: bool,
    local_account: bool,
    uses_homed: bool,
    user_id: i64,
    account_type: AccountType,
    password_mode: PasswordMode,
    login_time: QDateTime,
    display_name: QString,
    icon_source: QUrl,
    login_history: QVariant,
    expiration_policy: QVariant,
    /// What was last read, to tell what changed
    props: UserProps,
    path: String,
    service: Option<Arc<Service>>,
}

impl Default for UserAccountRust {
    fn default() -> Self {
        Self {
            loaded: false,
            user_name: QString::default(),
            real_name: QString::default(),
            home_directory: QString::default(),
            shell: QString::default(),
            email: QString::default(),
            language: QString::default(),
            languages: QStringList::default(),
            session: QString::default(),
            session_type: QString::default(),
            x_session: QString::default(),
            location: QString::default(),
            login_frequency: 0,
            icon_file: QString::default(),
            saved: false,
            locked: false,
            password_hint: QString::default(),
            automatic_login: false,
            system_account: false,
            local_account: false,
            uses_homed: false,
            user_id: -1,
            account_type: AccountType::Standard,
            password_mode: PasswordMode::Regular,
            login_time: QDateTime::default(),
            display_name: QString::default(),
            icon_source: QUrl::default(),
            login_history: history_variant(&[]),
            expiration_policy: policy_variant(None),
            props: UserProps::default(),
            path: String::new(),
            service: None,
        }
    }
}

/// Sets a property of a user when it differs, and emits its signal
macro_rules! sync {
    ($self:ident, $old:ident, $new:ident, $($field:ident, $signal:ident, |$value:ident| $convert:expr;)+) => {$(
        if $old.$field != $new.$field {
            let $value = &$new.$field;
            $self.as_mut().rust_mut().$field = $convert;
            $self.as_mut().$signal();
        }
    )+};
}

impl qobject::UserAccount {
    /// Takes what was read from the daemon
    fn apply(mut self: Pin<&mut Self>, new: UserProps) {
        let old = self.rust().props.clone();
        sync! {self, old, new,
            user_name, user_name_changed, |v| QString::from(v);
            real_name, real_name_changed, |v| QString::from(v);
            home_directory, home_directory_changed, |v| QString::from(v);
            shell, shell_changed, |v| QString::from(v);
            email, email_changed, |v| QString::from(v);
            language, language_changed, |v| QString::from(v);
            languages, languages_changed, |v| strings(v);
            session, session_changed, |v| QString::from(v);
            session_type, session_type_changed, |v| QString::from(v);
            x_session, x_session_changed, |v| QString::from(v);
            location, location_changed, |v| QString::from(v);
            login_frequency, login_frequency_changed, |v| *v;
            icon_file, icon_file_changed, |v| QString::from(v);
            saved, saved_changed, |v| *v;
            locked, locked_changed, |v| *v;
            password_hint, password_hint_changed, |v| QString::from(v);
            automatic_login, automatic_login_changed, |v| *v;
            system_account, system_account_changed, |v| *v;
            local_account, local_account_changed, |v| *v;
            uses_homed, uses_homed_changed, |v| *v;
            user_id, user_id_changed, |v| *v;
            account_type, account_type_changed, |v| account_type(*v);
            password_mode, password_mode_changed, |v| password_mode(*v);
            login_time, login_time_changed, |v| datetime(*v);
            login_history, login_history_changed, |v| history_variant(v);
        }
        if old.display_name() != new.display_name() {
            self.as_mut().rust_mut().display_name = QString::from(new.display_name());
            self.as_mut().display_name_changed();
        }
        self.as_mut().rust_mut().props = new;

        // The daemon may report a file that does not exist, and a new picture
        // is saved under the same name
        let source = icon_source(&self.rust().props.icon_file);
        if self.rust().icon_source != source {
            self.as_mut().rust_mut().icon_source = source;
            self.as_mut().icon_source_changed();
        }

        if !*self.loaded() {
            self.as_mut().rust_mut().loaded = true;
            self.as_mut().loaded_changed();
        }
    }

    fn set_policy(mut self: Pin<&mut Self>, policy: ExpirationPolicy) {
        let policy = policy_variant(Some(policy));
        if self.rust().expiration_policy != policy {
            self.as_mut().rust_mut().expiration_policy = policy;
            self.as_mut().expiration_policy_changed();
        }
    }

    /// Asks the daemon, and says so if there is nothing to ask
    fn ask(self: Pin<&mut Self>, method: &str, call: UserCall) {
        let asked = {
            let this = self.rust();
            this.service
                .as_ref()
                .is_some_and(|service| service.user(&this.path, call))
        };
        if !asked {
            self.request_failed(
                QString::from(method),
                QString::from(SERVICE_UNKNOWN),
                QString::from("fluo-accounts is not running"),
            );
        }
    }

    fn text(self: Pin<&mut Self>, method: &'static str, value: &QString) {
        self.ask(method, UserCall::Text(method, value.to_string()));
    }

    fn set_user_name(self: Pin<&mut Self>, value: &QString) {
        self.text("SetUserName", value);
    }

    fn set_real_name(self: Pin<&mut Self>, value: &QString) {
        self.text("SetRealName", value);
    }

    fn set_email(self: Pin<&mut Self>, value: &QString) {
        self.text("SetEmail", value);
    }

    fn set_language(self: Pin<&mut Self>, value: &QString) {
        self.text("SetLanguage", value);
    }

    fn set_session(self: Pin<&mut Self>, value: &QString) {
        self.text("SetSession", value);
    }

    fn set_session_type(self: Pin<&mut Self>, value: &QString) {
        self.text("SetSessionType", value);
    }

    fn set_x_session(self: Pin<&mut Self>, value: &QString) {
        self.text("SetXSession", value);
    }

    fn set_location(self: Pin<&mut Self>, value: &QString) {
        self.text("SetLocation", value);
    }

    fn set_home_directory(self: Pin<&mut Self>, value: &QString) {
        self.text("SetHomeDirectory", value);
    }

    fn set_shell(self: Pin<&mut Self>, value: &QString) {
        self.text("SetShell", value);
    }

    fn set_icon_file(self: Pin<&mut Self>, value: &QString) {
        self.text("SetIconFile", value);
    }

    fn set_password_hint(self: Pin<&mut Self>, value: &QString) {
        self.text("SetPasswordHint", value);
    }

    fn set_languages(self: Pin<&mut Self>, languages: &QStringList) {
        let languages = languages.iter().map(ToString::to_string).collect();
        self.ask("SetLanguages", UserCall::Texts("SetLanguages", languages));
    }

    fn set_locked(self: Pin<&mut Self>, locked: bool) {
        self.ask("SetLocked", UserCall::Flag("SetLocked", locked));
    }

    fn set_account_type(self: Pin<&mut Self>, account_type: AccountType) {
        self.ask(
            "SetAccountType",
            UserCall::Number("SetAccountType", account_type.repr),
        );
    }

    fn set_password_mode(self: Pin<&mut Self>, mode: PasswordMode) {
        self.ask(
            "SetPasswordMode",
            UserCall::Number("SetPasswordMode", mode.repr),
        );
    }

    fn set_automatic_login(self: Pin<&mut Self>, enabled: bool) {
        self.ask(
            "SetAutomaticLogin",
            UserCall::Flag("SetAutomaticLogin", enabled),
        );
    }

    fn set_password(self: Pin<&mut Self>, password: &QString, hint: &QString) {
        self.ask(
            "SetPassword",
            UserCall::Password {
                password: password.to_string(),
                hint: hint.to_string(),
            },
        );
    }

    fn set_password_without_hint(self: Pin<&mut Self>, password: &QString) {
        self.set_password(password, &QString::default());
    }

    fn load_expiration_policy(self: Pin<&mut Self>) {
        self.ask("GetPasswordExpirationPolicy", UserCall::LoadPolicy);
    }

    fn set_password_expiration_policy(
        self: Pin<&mut Self>,
        min_days_between_changes: i64,
        max_days_between_changes: i64,
        days_to_warn: i64,
        days_after_expiration_until_lock: i64,
    ) {
        self.ask(
            "SetPasswordExpirationPolicy",
            UserCall::PasswordPolicy([
                min_days_between_changes,
                max_days_between_changes,
                days_to_warn,
                days_after_expiration_until_lock,
            ]),
        );
    }

    fn set_account_expiration(self: Pin<&mut Self>, expiration: &QDateTime) {
        let seconds = if expiration.is_valid() {
            expiration.to_secs_since_epoch()
        } else {
            -1
        };
        self.ask(
            "SetUserExpirationPolicy",
            UserCall::AccountExpiration(seconds),
        );
    }
}

/// What the daemon says, with the values it does not know kept as they are
fn account_type(repr: i32) -> AccountType {
    match repr {
        0 => AccountType::Standard,
        1 => AccountType::Administrator,
        repr => AccountType { repr },
    }
}

fn password_mode(repr: i32) -> PasswordMode {
    match repr {
        0 => PasswordMode::Regular,
        1 => PasswordMode::SetAtLogin,
        2 => PasswordMode::NoPassword,
        repr => PasswordMode { repr },
    }
}

const SERVICE_UNKNOWN: &str = "org.freedesktop.DBus.Error.ServiceUnknown";

fn strings(values: &[String]) -> QStringList {
    values.iter().map(QString::from).collect()
}

/// Seconds since the epoch, or an invalid time when they are 0
fn datetime(seconds: i64) -> QDateTime {
    if seconds > 0 {
        QDateTime::from_secs_since_epoch(seconds, &QTimeZone::system_time_zone())
    } else {
        QDateTime::default()
    }
}

/// The sessions as a list of `{loginTime, logoutTime, type}`, which QML reads
/// as an array of objects. The logout time is invalid while a session is open.
fn history_variant(history: &[LoginEntry]) -> QVariant {
    let mut list = QList::<QVariant>::default();
    for entry in history {
        let mut map = QMap::<QMapPair_QString_QVariant>::default();
        map.insert(
            QString::from("loginTime"),
            QVariant::from(&datetime(entry.login_time)),
        );
        map.insert(
            QString::from("logoutTime"),
            QVariant::from(&datetime(entry.logout_time)),
        );
        map.insert(
            QString::from("type"),
            QVariant::from(&QString::from(&entry.kind)),
        );
        list.append(QVariant::from(&map));
    }
    QVariant::from(&list)
}

/// The policy as `{valid, accountExpiration, ...}`, which QML reads as an
/// object. It is not valid until it was read.
fn policy_variant(policy: Option<ExpirationPolicy>) -> QVariant {
    let mut map = QMap::<QMapPair_QString_QVariant>::default();
    let valid = policy.is_some();
    let policy = policy.unwrap_or(ExpirationPolicy {
        account_expiration: 0,
        last_password_change: 0,
        min_days_between_changes: -1,
        max_days_between_changes: -1,
        days_to_warn: -1,
        days_after_expiration_until_lock: -1,
    });
    let mut put = |name: &str, value: QVariant| map.insert(QString::from(name), value);
    put("valid", QVariant::from(&valid));
    put(
        "accountExpiration",
        QVariant::from(&datetime(policy.account_expiration)),
    );
    put(
        "lastPasswordChange",
        QVariant::from(&datetime(policy.last_password_change)),
    );
    put(
        "minDaysBetweenChanges",
        QVariant::from(&policy.min_days_between_changes),
    );
    put(
        "maxDaysBetweenChanges",
        QVariant::from(&policy.max_days_between_changes),
    );
    put("daysToWarn", QVariant::from(&policy.days_to_warn));
    put(
        "daysAfterExpirationUntilLock",
        QVariant::from(&policy.days_after_expiration_until_lock),
    );
    QVariant::from(&map)
}

/// The picture as a URL, if it is a file that can be read. A new picture is
/// saved under the same name, so the modification time in the query makes
/// `Image` load it again.
fn icon_source(icon_file: &str) -> QUrl {
    let Ok(path) = std::fs::canonicalize(icon_file) else {
        return QUrl::default();
    };
    let Ok(metadata) = std::fs::metadata(&path) else {
        return QUrl::default();
    };
    if icon_file.is_empty() || !metadata.is_file() || std::fs::File::open(&path).is_err() {
        return QUrl::default();
    }
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |time| time.as_millis());
    let mut url = QUrl::default();
    url.set_scheme(&QString::from("file"));
    url.set_path(&QString::from(path.to_string_lossy().as_ref()));
    url.set_query(&QString::from(&modified.to_string()));
    url
}

#[derive(Default)]
pub struct UsersModelRust {
    count: i32,
    users: Vec<*mut UserAccount>,
}

impl qobject::UsersModel {
    unsafe fn get(&self, row: i32) -> *mut UserAccount {
        usize::try_from(row)
            .ok()
            .and_then(|row| self.rust().users.get(row))
            .copied()
            .unwrap_or(std::ptr::null_mut())
    }

    fn row_count(&self, parent: &QModelIndex) -> i32 {
        if parent.is_valid() {
            0
        } else {
            self.rust().users.len() as i32
        }
    }

    fn data(&self, index: &QModelIndex, role: i32) -> QVariant {
        if role != USER_ROLE || !index.is_valid() {
            return QVariant::default();
        }
        match usize::try_from(index.row())
            .ok()
            .and_then(|row| self.rust().users.get(row))
        {
            // Safety: the user is a QObject, and lives as long as it is listed
            Some(&user) => {
                QVariant::from(&unsafe { QObjectMutPtr::from_raw(user.cast::<QObject>()) })
            }
            None => QVariant::default(),
        }
    }

    fn role_names(&self) -> QHash<cxx_qt_lib::QHashPair_i32_QByteArray> {
        let mut roles = QHash::<cxx_qt_lib::QHashPair_i32_QByteArray>::default();
        roles.insert(USER_ROLE, QByteArray::from("user"));
        roles
    }

    fn add(mut self: Pin<&mut Self>, user: *mut UserAccount) {
        if self.rust().users.contains(&user) {
            return;
        }
        let row = self.rust().users.len() as i32;
        // Safety: the insertion is ended right after
        unsafe {
            self.as_mut()
                .begin_insert_rows(&QModelIndex::default(), row, row)
        };
        self.as_mut().rust_mut().users.push(user);
        unsafe { self.as_mut().end_insert_rows() };
        self.count_changed_to(row + 1);
    }

    fn remove(mut self: Pin<&mut Self>, user: *mut UserAccount) {
        let Some(row) = self.rust().users.iter().position(|&listed| listed == user) else {
            return;
        };
        // Safety: the removal is ended right after
        unsafe {
            self.as_mut()
                .begin_remove_rows(&QModelIndex::default(), row as i32, row as i32)
        };
        self.as_mut().rust_mut().users.remove(row);
        unsafe { self.as_mut().end_remove_rows() };
        let count = self.rust().users.len() as i32;
        self.count_changed_to(count);
    }

    fn count_changed_to(mut self: Pin<&mut Self>, count: i32) {
        if self.rust().count != count {
            self.as_mut().rust_mut().count = count;
            self.as_mut().count_changed();
        }
    }
}

pub struct AccountsRust {
    available: bool,
    daemon_version: QString,
    has_no_users: bool,
    has_multiple_users: bool,
    current_user: *mut UserAccount,
    users: *mut UsersModel,
    users_languages: QStringList,
    service: Option<Arc<Service>>,
    /// Every user that was read, by object path, owned here and by Qt as children
    accounts: HashMap<String, UniquePtr<UserAccount>>,
}

impl Default for AccountsRust {
    fn default() -> Self {
        Self {
            available: false,
            daemon_version: QString::default(),
            has_no_users: false,
            has_multiple_users: false,
            current_user: std::ptr::null_mut(),
            users: std::ptr::null_mut(),
            users_languages: QStringList::default(),
            service: None,
            accounts: HashMap::new(),
        }
    }
}

impl cxx_qt::Initialize for qobject::Accounts {
    fn initialize(mut self: Pin<&mut Self>) {
        let parent = self.as_mut().qobject_ptr();
        // The model is a child of this object, which deletes it
        let users = unsafe { qobject::new_users_model(parent) }.into_raw();
        self.as_mut().rust_mut().users = users;

        let thread = self.qt_thread();
        // The service reports from its own thread, and stops once this object is gone
        let service = Service::start(move |event| {
            thread.queue(move |accounts| accounts.apply(event)).is_ok()
        });
        self.as_mut().rust_mut().service = Some(Arc::new(service));
    }
}

/// Sets a field and emits its signal, when it differs
macro_rules! update {
    ($self:ident, $field:ident, $value:expr, $changed:ident) => {{
        let value = $value;
        if $self.rust().$field != value {
            $self.as_mut().rust_mut().$field = value;
            $self.as_mut().$changed();
        }
    }};
}

impl qobject::Accounts {
    /// This object as its base, to be the parent of what it creates
    fn qobject_ptr(self: Pin<&mut Self>) -> *mut QObject {
        // Safety: it is not moved
        let this: *mut Self = unsafe { self.get_unchecked_mut() };
        this.cast()
    }

    fn request(self: Pin<&mut Self>, method: &str, request: Request) {
        let asked = self
            .rust()
            .service
            .as_ref()
            .is_some_and(|service| service.request(request));
        if !asked {
            self.request_failed(
                QString::from(method),
                QString::from(SERVICE_UNKNOWN),
                QString::from("fluo-accounts is not running"),
            );
        }
    }

    fn load_users_languages(self: Pin<&mut Self>) {
        self.request("GetUsersLanguages", Request::LoadUsersLanguages);
    }

    fn find_user_by_id(self: Pin<&mut Self>, user_id: i64) {
        self.request("FindUserById", Request::FindUserById(user_id));
    }

    fn find_user_by_name(self: Pin<&mut Self>, user_name: &QString) {
        self.request(
            "FindUserByName",
            Request::FindUserByName(user_name.to_string()),
        );
    }

    fn create_user(
        self: Pin<&mut Self>,
        user_name: &QString,
        real_name: &QString,
        account_type: AccountType,
    ) {
        self.request(
            "CreateUser",
            Request::CreateUser {
                user_name: user_name.to_string(),
                real_name: real_name.to_string(),
                account_type: account_type.repr,
            },
        );
    }

    fn create_standard_user(self: Pin<&mut Self>, user_name: &QString, real_name: &QString) {
        self.create_user(user_name, real_name, AccountType::Standard);
    }

    fn delete_user(self: Pin<&mut Self>, user_id: i64, remove_files: bool) {
        self.request(
            "DeleteUser",
            Request::DeleteUser {
                user_id,
                remove_files,
            },
        );
    }

    fn cache_user(self: Pin<&mut Self>, user_name: &QString) {
        self.request("CacheUser", Request::CacheUser(user_name.to_string()));
    }

    fn uncache_user(self: Pin<&mut Self>, user_name: &QString) {
        self.request("UncacheUser", Request::UncacheUser(user_name.to_string()));
    }

    /// The user of an object path, once it was read
    fn account(&self, path: &str) -> *mut UserAccount {
        self.rust()
            .accounts
            .get(path)
            .map_or(std::ptr::null_mut(), |user| user.as_mut_ptr())
    }

    /// The user of an object path, which is created the first time
    fn ensure_user(mut self: Pin<&mut Self>, path: &str) -> *mut UserAccount {
        let existing = self.account(path);
        if !existing.is_null() {
            return existing;
        }
        let parent = self.as_mut().qobject_ptr();
        let mut user = unsafe { qobject::new_user_account(parent) };
        let pointer = user.as_mut_ptr();
        let service = self.rust().service.clone();
        if let Some(mut user) = user.as_mut() {
            let mut state = user.as_mut().rust_mut();
            state.path = path.to_owned();
            state.service = service;
        }
        self.as_mut()
            .rust_mut()
            .accounts
            .insert(path.to_owned(), user);
        pointer
    }

    /// Takes what the service found, on the Qt thread
    fn apply(mut self: Pin<&mut Self>, event: Event) {
        match event {
            Event::Available(available) => update!(self, available, available, available_changed),
            Event::Daemon {
                version,
                has_no_users,
                has_multiple_users,
            } => {
                update!(
                    self,
                    daemon_version,
                    QString::from(&version),
                    daemon_version_changed
                );
                update!(self, has_no_users, has_no_users, has_no_users_changed);
                update!(
                    self,
                    has_multiple_users,
                    has_multiple_users,
                    has_multiple_users_changed
                );
            }
            Event::UsersLanguages(languages) => {
                update!(
                    self,
                    users_languages,
                    strings(&languages),
                    users_languages_changed
                )
            }
            Event::User { path, props } => {
                let user = self.as_mut().ensure_user(&path);
                // Safety: the user is owned by this object
                unsafe { user_mut(user) }.apply(props);
            }
            // The service reports a user before it lists it
            Event::Listed(path) => {
                let user = self.account(&path);
                if !user.is_null() {
                    // Safety: the model is a child of this object
                    unsafe { model_mut(self.rust().users) }.add(user);
                }
            }
            Event::Unlisted(path) => {
                let user = self.account(&path);
                if !user.is_null() {
                    unsafe { model_mut(self.rust().users) }.remove(user);
                }
            }
            Event::Forgotten(path) => {
                // Deletes it, and Qt takes it off its parent
                self.as_mut().rust_mut().accounts.remove(&path);
            }
            Event::Current(path) => {
                let user = self.account(&path);
                update!(self, current_user, user, current_user_changed);
            }
            Event::Found { path, how } => {
                let user = self.account(&path);
                // Safety: the user is owned by this object
                match how {
                    Found::Find => unsafe { self.user_found(user) },
                    Found::Create => unsafe { self.user_created(user) },
                }
            }
            Event::Policy { path, policy } => {
                let user = self.account(&path);
                if !user.is_null() {
                    unsafe { user_mut(user) }.set_policy(policy);
                }
            }
            Event::PasswordSet(path) => {
                let user = self.account(&path);
                if !user.is_null() {
                    // Safety: the user is owned by this object
                    unsafe { user_mut(user) }.password_set();
                }
            }
            Event::Failed(Failure {
                path,
                method,
                name,
                message,
            }) => {
                let (method, name, message) = (
                    QString::from(&method),
                    QString::from(&name),
                    QString::from(&message),
                );
                let user = path
                    .as_deref()
                    .map_or(std::ptr::null_mut(), |path| self.account(path));
                if user.is_null() {
                    self.request_failed(method, name, message);
                } else {
                    unsafe { user_mut(user) }.request_failed(method, name, message);
                }
            }
        }
    }
}

/// # Safety
///
/// The pointer is of a live user, and is used on the Qt thread
unsafe fn user_mut<'a>(user: *mut UserAccount) -> Pin<&'a mut UserAccount> {
    unsafe { Pin::new_unchecked(&mut *user) }
}

/// # Safety
///
/// The pointer is of the live model, and is used on the Qt thread
unsafe fn model_mut<'a>(model: *mut UsersModel) -> Pin<&'a mut UsersModel> {
    unsafe { Pin::new_unchecked(&mut *model) }
}

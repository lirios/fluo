// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What QML sees of `Fluo.Services.AccountsService`, against a mock
//! AccountsService on a private bus that stands in for the system bus.

mod common;

use std::{
    collections::{BTreeSet, HashMap},
    ffi::{CStr, CString, c_char},
    sync::{Arc, Mutex},
};

use fluo_qml_tests::Qml;
use zbus::{
    Connection, interface,
    object_server::SignalEmitter,
    zvariant::{ObjectPath, OwnedObjectPath, Value},
};

const MANAGER_PATH: &str = "/org/freedesktop/Accounts";

fn path(uid: u64) -> ObjectPath<'static> {
    ObjectPath::try_from(format!("{MANAGER_PATH}/User{uid}")).unwrap()
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.freedesktop.Accounts.Error")]
enum Error {
    PermissionDenied(String),
}

/// What the mock was told
#[derive(Default)]
struct Told {
    password: Option<String>,
    /// The arguments of the last change of an expiration policy
    policy: Vec<i64>,
}

#[derive(Clone, Default)]
struct Mock {
    users: Arc<Mutex<BTreeSet<u64>>>,
    told: Arc<Mutex<Told>>,
}

impl Mock {
    fn policy(&self) -> Vec<i64> {
        self.told.lock().unwrap().policy.clone()
    }

    fn set_policy(&self, policy: &[i64]) {
        self.told.lock().unwrap().policy = policy.to_vec();
    }

    async fn add_user(&self, daemon: &Connection, uid: u64, name: &str, real_name: &str) {
        let user = User {
            uid,
            name: name.into(),
            real_name: real_name.into(),
            icon_file: String::new(),
            mock: self.clone(),
        };
        daemon.object_server().at(path(uid), user).await.unwrap();
        self.users.lock().unwrap().insert(uid);
    }

    async fn remove_user(&self, daemon: &Connection, uid: u64) {
        daemon
            .object_server()
            .remove::<User, _>(path(uid))
            .await
            .unwrap();
        self.users.lock().unwrap().remove(&uid);
    }
}

struct Manager(Mock);

#[interface(name = "org.freedesktop.Accounts")]
impl Manager {
    #[zbus(property)]
    fn daemon_version(&self) -> String {
        "test".into()
    }

    #[zbus(property)]
    fn has_multiple_users(&self) -> bool {
        true
    }

    fn list_cached_users(&self) -> Vec<OwnedObjectPath> {
        let users = self.0.users.lock().unwrap();
        users.iter().map(|uid| path(*uid).into()).collect()
    }

    fn find_user_by_id(&self, id: i64) -> OwnedObjectPath {
        path(id as u64).into()
    }

    fn get_users_languages(&self) -> Vec<String> {
        vec!["it_IT.UTF-8".into(), "en_US.UTF-8".into()]
    }

    #[zbus(signal)]
    async fn user_added(emitter: &SignalEmitter<'_>, user: ObjectPath<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn user_deleted(emitter: &SignalEmitter<'_>, user: ObjectPath<'_>) -> zbus::Result<()>;
}

struct User {
    uid: u64,
    name: String,
    real_name: String,
    icon_file: String,
    mock: Mock,
}

#[interface(name = "org.freedesktop.Accounts.User")]
impl User {
    #[zbus(property)]
    fn uid(&self) -> u64 {
        self.uid
    }

    #[zbus(property)]
    fn user_name(&self) -> String {
        self.name.clone()
    }

    #[zbus(property)]
    fn real_name(&self) -> String {
        self.real_name.clone()
    }

    #[zbus(property)]
    fn account_type(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn icon_file(&self) -> String {
        self.icon_file.clone()
    }

    #[zbus(property)]
    fn login_history(&self) -> Vec<(i64, i64, HashMap<String, Value<'static>>)> {
        let session = |kind: &'static str| HashMap::from([("type".into(), Value::from(kind))]);
        vec![(1000, 2000, session("tty2")), (3000, 0, session(":0"))]
    }

    #[zbus(property)]
    fn languages(&self) -> Vec<String> {
        vec!["it_IT.UTF-8".into()]
    }

    async fn set_real_name(
        &mut self,
        name: String,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        self.real_name = name;
        let _ = Self::changed(&emitter).await;
    }

    async fn set_icon_file(
        &mut self,
        icon_file: String,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        self.icon_file = icon_file;
        let _ = Self::changed(&emitter).await;
    }

    fn set_shell(&self, _shell: String) -> Result<(), Error> {
        Err(Error::PermissionDenied("Not allowed".into()))
    }

    fn set_password(&self, hash: String, _hint: String) {
        self.mock.told.lock().unwrap().password = Some(hash);
    }

    fn get_password_expiration_policy(&self) -> (i64, i64, i64, i64, i64, i64) {
        (86400, -1, 1, 90, 7, -1)
    }

    fn set_password_expiration_policy(&self, min: i64, max: i64, warn: i64, lock: i64) {
        self.mock.set_policy(&[min, max, warn, lock]);
    }

    fn set_user_expiration_policy(&self, seconds: i64) {
        self.mock.set_policy(&[seconds]);
    }

    #[zbus(signal)]
    async fn changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

/// Whether `hash` is what `crypt(3)` makes of `password`
fn is_hash_of(hash: &str, password: &CStr) -> bool {
    #[link(name = "crypt")]
    unsafe extern "C" {
        fn crypt(phrase: *const c_char, setting: *const c_char) -> *mut c_char;
    }
    let hash = CString::new(hash).unwrap();
    // Safety: both are C strings, and no other thread calls it
    let hashed = unsafe { crypt(password.as_ptr(), hash.as_ptr()) };
    // Safety: a result that is not null is a C string
    !hashed.is_null() && unsafe { CStr::from_ptr(hashed) } == hash.as_c_str()
}

const MEMBERS: &str = r#"
    readonly property var accounts: Accounts
    readonly property var user: Accounts.currentUser
    property var found: null
    property var failures: []
    property int passwordsSet: 0

    // The users as a view gets them, through the model's role
    readonly property Instantiator rows: Instantiator {
        model: Accounts.users

        delegate: QtObject {
            required property UserAccount user
        }
    }

    readonly property Connections userConnections: Connections {
        target: root.user

        function onPasswordSet() {
            root.passwordsSet += 1;
        }

        function onRequestFailed(method, errorName, errorMessage) {
            root.failures = root.failures.concat(`${method} ${errorName}`);
        }
    }

    Component.onCompleted: Accounts.userFound.connect(user => { found = user; })
"#;

fn main() {
    let Some(setup) = common::setup() else {
        return;
    };

    // The mock answers from these threads while this one runs Qt
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let me = u64::from(rustix::process::getuid().as_raw());
    let mock = Mock::default();
    let daemon = runtime.block_on(async {
        let daemon = setup.bus.connect().await;
        daemon
            .object_server()
            .at(MANAGER_PATH, Manager(mock.clone()))
            .await
            .unwrap();
        mock.add_user(&daemon, me, "alice", "Alice").await;
        mock.add_user(&daemon, me + 1, "bob", "").await;
        daemon
            .request_name("org.freedesktop.Accounts")
            .await
            .unwrap();
        daemon
    });

    let mut qml = Qml::load(&setup.modules, "Fluo.Services.AccountsService", MEMBERS);

    // It loads the accounts
    qml.wait_for("accounts.available", "true");
    qml.wait_for("accounts.daemonVersion", "test");
    qml.wait_for("accounts.hasMultipleUsers", "true");
    qml.wait_for("accounts.users.count", "2");
    qml.wait_for("user?.displayName", "Alice");
    // The user name stands in for a missing real name
    qml.wait_for(
        "[0, 1].map(row => accounts.users.get(row).displayName).sort().join()",
        "Alice,bob",
    );

    // It exposes the users through the model
    qml.wait_for("rows.count", "2");
    qml.wait_for(
        "[0, 1].map(row => rows.objectAt(row).user)
             .map(user => `${user.userName} ${user.loaded}`).sort().join()",
        "alice true,bob true",
    );

    // It finds users. The account types are registered with the class
    qml.wait_for("UserAccount.Administrator", "1");
    qml.eval(&format!("accounts.findUserById({})", me + 1));
    qml.wait_for("found?.userName", "bob");

    // It follows changes
    qml.eval("user.setRealName('Alice Liddell')");
    qml.wait_for("user.displayName", "Alice Liddell");

    // It exposes only existing icons
    let icon = setup.dir.path().join("icon");
    std::fs::write(&icon, "").unwrap();
    qml.eval(&format!("user.setIconFile('{}')", icon.display()));
    qml.wait_for(
        "user.iconSource.toString().split('?')[0]",
        &format!("file://{}", icon.display()),
    );
    qml.eval("user.setIconFile('/nonexistent')");
    qml.wait_for("user.iconSource.toString()", "");

    // It sends hashed passwords
    qml.eval("user.setPassword('secret')");
    qml.wait_until("the password", || {
        mock.told.lock().unwrap().password.is_some()
    });
    let hash = mock.told.lock().unwrap().password.clone().unwrap();
    assert_ne!(hash, "secret");
    assert!(is_hash_of(&hash, c"secret"), "{hash}");
    qml.wait_for("passwordsSet", "1");

    // It exposes the login history
    qml.wait_for(
        "user.loginHistory.map(entry => [
             entry.loginTime.getTime(), entry.logoutTime.getTime() || 0, entry.type
         ].join(' ')).join()",
        "1000000 2000000 tty2,3000000 0 :0",
    );

    // It reads the languages of the users
    qml.eval("accounts.loadUsersLanguages()");
    qml.wait_for("accounts.usersLanguages.join()", "it_IT.UTF-8,en_US.UTF-8");

    // It reads the expiration policy
    qml.wait_for("user.expirationPolicy.valid", "false");
    qml.eval("user.loadExpirationPolicy()");
    qml.wait_for(
        "[user.expirationPolicy.valid, user.expirationPolicy.accountExpiration.getTime(),
          user.expirationPolicy.minDaysBetweenChanges,
          user.expirationPolicy.maxDaysBetweenChanges, user.expirationPolicy.daysToWarn,
          user.expirationPolicy.daysAfterExpirationUntilLock].join(' ')",
        "true 86400000 1 90 7 -1",
    );

    // It writes the expiration policy
    qml.eval("user.setPasswordExpirationPolicy(1, 90, 7, -1)");
    qml.wait_until("the password policy", || mock.policy() == [1, 90, 7, -1]);
    qml.eval("user.setAccountExpiration(new Date(86400 * 1000))");
    qml.wait_until("the account expiration", || mock.policy() == [86400]);
    qml.eval("user.setAccountExpiration(new Date(NaN))");
    qml.wait_until("no account expiration", || mock.policy() == [-1]);

    // It reports errors
    qml.eval("user.setShell('/bin/false')");
    qml.wait_for(
        "failures.join()",
        "SetShell org.freedesktop.Accounts.Error.PermissionDenied",
    );

    // It follows added and deleted users
    let carol = me + 2;
    let emitter = SignalEmitter::new(&daemon, MANAGER_PATH).unwrap();
    runtime.block_on(async {
        mock.add_user(&daemon, carol, "carol", "Carol").await;
        Manager::user_added(&emitter, path(carol)).await.unwrap();
    });
    qml.wait_for("accounts.users.count", "3");
    runtime.block_on(async {
        mock.remove_user(&daemon, carol).await;
        Manager::user_deleted(&emitter, path(carol)).await.unwrap();
    });
    qml.wait_for("accounts.users.count", "2");
}

// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `org.freedesktop.Accounts` serves.

use zbus::{proxy, zvariant::ObjectPath, zvariant::OwnedObjectPath};

pub const SERVICE: &str = "org.freedesktop.Accounts";
pub const MANAGER_PATH: &str = "/org/freedesktop/Accounts";
pub const USER_INTERFACE: &str = "org.freedesktop.Accounts.User";

/// The manager. Its methods that change anything let polkit ask the user to
/// authenticate, and wait for as long as that takes.
#[proxy(
    interface = "org.freedesktop.Accounts",
    default_service = "org.freedesktop.Accounts",
    default_path = "/org/freedesktop/Accounts",
    gen_blocking = false
)]
pub trait Accounts {
    fn list_cached_users(&self) -> zbus::Result<Vec<OwnedObjectPath>>;
    fn find_user_by_id(&self, id: i64) -> zbus::Result<OwnedObjectPath>;
    fn find_user_by_name(&self, name: &str) -> zbus::Result<OwnedObjectPath>;
    #[zbus(allow_interactive_auth)]
    fn create_user(
        &self,
        name: &str,
        full_name: &str,
        account_type: i32,
    ) -> zbus::Result<OwnedObjectPath>;
    #[zbus(allow_interactive_auth)]
    fn delete_user(&self, id: i64, remove_files: bool) -> zbus::Result<()>;
    #[zbus(allow_interactive_auth)]
    fn cache_user(&self, name: &str) -> zbus::Result<OwnedObjectPath>;
    #[zbus(allow_interactive_auth)]
    fn uncache_user(&self, name: &str) -> zbus::Result<()>;
    fn get_users_languages(&self) -> zbus::Result<Vec<String>>;
    #[zbus(signal)]
    fn user_added(&self, user: ObjectPath<'_>) -> zbus::Result<()>;
    #[zbus(signal)]
    fn user_deleted(&self, user: ObjectPath<'_>) -> zbus::Result<()>;
}

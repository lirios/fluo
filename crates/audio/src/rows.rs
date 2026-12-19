// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The lists as rows of a model: what each row holds, and how one list turns
//! into the next, so that a view can keep its delegates.

use crate::{Card, Device, Profile, Stream};

/// What can be asked of a row
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The index of the server, which names the row
    Key,
    Name,
    Description,
    Volume,
    Muted,
    IsDefault,
    IconName,
    HasVolume,
    Profiles,
    ActiveProfile,
}

impl Role {
    pub const ALL: [Role; 10] = [
        Role::Key,
        Role::Name,
        Role::Description,
        Role::Volume,
        Role::Muted,
        Role::IsDefault,
        Role::IconName,
        Role::HasVolume,
        Role::Profiles,
        Role::ActiveProfile,
    ];
}

/// What a row holds for a role
#[derive(Debug, PartialEq)]
pub enum Value<'a> {
    Key(u32),
    Text(&'a str),
    Number(f64),
    Flag(bool),
    Profiles(&'a [Profile]),
}

/// A row of one of the lists
pub trait Row: PartialEq {
    fn key(&self) -> u32;

    /// Nothing when rows of this kind have no such role
    fn value(&self, role: Role) -> Option<Value<'_>>;

    /// The roles whose value differs in `other`
    fn changed_roles(&self, other: &Self) -> Vec<Role> {
        Role::ALL
            .into_iter()
            .filter(|role| self.value(*role) != other.value(*role))
            .collect()
    }
}

impl Row for Device {
    fn key(&self) -> u32 {
        self.index
    }

    fn value(&self, role: Role) -> Option<Value<'_>> {
        Some(match role {
            Role::Key => Value::Key(self.index),
            Role::Name => Value::Text(&self.name),
            Role::Description => Value::Text(&self.description),
            Role::Volume => Value::Number(self.volume),
            Role::Muted => Value::Flag(self.muted),
            Role::IsDefault => Value::Flag(self.is_default),
            _ => return None,
        })
    }
}

/// The name of a stream is that of its application, and its description is
/// what it plays or records
impl Row for Stream {
    fn key(&self) -> u32 {
        self.index
    }

    fn value(&self, role: Role) -> Option<Value<'_>> {
        Some(match role {
            Role::Key => Value::Key(self.index),
            Role::Name => Value::Text(&self.app_name),
            Role::Description => Value::Text(&self.title),
            Role::Volume => Value::Number(self.volume),
            Role::Muted => Value::Flag(self.muted),
            Role::IconName => Value::Text(&self.icon),
            Role::HasVolume => Value::Flag(self.has_volume),
            _ => return None,
        })
    }
}

impl Row for Card {
    fn key(&self) -> u32 {
        self.index
    }

    fn value(&self, role: Role) -> Option<Value<'_>> {
        Some(match role {
            Role::Key => Value::Key(self.index),
            Role::Name => Value::Text(&self.name),
            Role::Description => Value::Text(&self.description),
            Role::Profiles => Value::Profiles(&self.profiles),
            Role::ActiveProfile => Value::Text(&self.active_profile),
            _ => return None,
        })
    }
}

/// One step from a list to another, at a position of the list as the steps
/// before it left it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Remove(usize),
    /// The row of the new list at the same position goes there
    Insert(usize),
    /// The row there is now that of the new list at the same position
    Update(usize),
}

/// The steps from `old` to `new`, both sorted by their keys
pub fn diff<T: Row>(old: &[T], new: &[T]) -> Vec<Change> {
    let mut changes = Vec::new();
    // The position in the list being changed, and so in `new`
    let mut at = 0;
    let mut old = old.iter().peekable();
    loop {
        match (old.peek(), new.get(at)) {
            (Some(before), Some(after)) if before.key() == after.key() => {
                if *before != after {
                    changes.push(Change::Update(at));
                }
                old.next();
                at += 1;
            }
            (Some(before), after) if after.is_none_or(|after| before.key() < after.key()) => {
                changes.push(Change::Remove(at));
                old.next();
            }
            (_, Some(_)) => {
                changes.push(Change::Insert(at));
                at += 1;
            }
            _ => return changes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(index: u32, volume: f64) -> Device {
        Device {
            index,
            name: format!("device{index}"),
            description: String::new(),
            volume,
            muted: false,
            is_default: false,
        }
    }

    /// Does what the steps say, as a model does
    fn apply(old: &[Device], new: &[Device]) -> Vec<Device> {
        let mut list = old.to_vec();
        for change in diff(old, new) {
            match change {
                Change::Remove(at) => {
                    list.remove(at);
                }
                Change::Insert(at) => list.insert(at, new[at].clone()),
                Change::Update(at) => list[at] = new[at].clone(),
            }
        }
        list
    }

    #[test]
    fn updates_a_row_in_place() {
        let old = [device(1, 0.5), device(2, 0.5)];
        let new = [device(1, 0.5), device(2, 0.7)];
        assert_eq!(diff(&old, &new), [Change::Update(1)]);
        assert_eq!(old[1].changed_roles(&new[1]), [Role::Volume]);
    }

    #[test]
    fn removes_and_inserts_only_what_differs() {
        let old = [device(1, 0.1), device(3, 0.3), device(5, 0.5)];
        let new = [device(2, 0.2), device(3, 0.3), device(6, 0.6)];
        assert_eq!(
            diff(&old, &new),
            [
                Change::Remove(0),
                Change::Insert(0),
                Change::Remove(2),
                Change::Insert(2)
            ]
        );
        assert_eq!(apply(&old, &new), new);
    }

    #[test]
    fn fills_and_empties_a_list() {
        let list = [device(1, 0.1), device(2, 0.2)];
        assert_eq!(apply(&[], &list), list);
        assert_eq!(apply(&list, &[]), []);
        assert_eq!(diff(&list, &list), []);
    }
}

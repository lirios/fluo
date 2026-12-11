// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The parts of the Desktop Entry specification Fluo needs: reading
//! entries and their actions, finding them by desktop file ID, and building
//! the command line from `Exec`.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
};

const MAIN_GROUP: &str = "Desktop Entry";

#[derive(Debug)]
pub struct DesktopEntry {
    path: PathBuf,
    // Values as written, before unescaping
    groups: HashMap<String, HashMap<String, String>>,
}

impl DesktopEntry {
    pub fn load(path: &Path) -> io::Result<Self> {
        let text = fs::read_to_string(path)?;
        Ok(Self::parse(path, &text))
    }

    pub fn parse(path: &Path, text: &str) -> Self {
        let mut groups: HashMap<String, HashMap<String, String>> = HashMap::new();
        let mut group = None;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                group = Some(name.to_owned());
                groups.entry(name.to_owned()).or_default();
                continue;
            }
            let (Some(group), Some((key, value))) = (&group, line.split_once('=')) else {
                continue;
            };
            // The first of duplicated keys wins
            groups
                .entry(group.clone())
                .or_default()
                .entry(key.trim().to_owned())
                .or_insert_with(|| value.trim_start().to_owned());
        }
        Self {
            path: path.to_path_buf(),
            groups,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn raw(&self, group: &str, key: &str) -> Option<&str> {
        self.groups.get(group)?.get(key).map(String::as_str)
    }

    pub fn string(&self, key: &str) -> Option<String> {
        self.raw(MAIN_GROUP, key)
            .map(|value| unescape(value, false))
    }

    pub fn boolean(&self, key: &str) -> bool {
        self.raw(MAIN_GROUP, key)
            .is_some_and(|v| v.trim() == "true")
    }

    pub fn list(&self, key: &str) -> Vec<String> {
        self.raw(MAIN_GROUP, key)
            .map(split_list)
            .unwrap_or_default()
    }

    /// A list from any group, for key files that share the format
    pub(crate) fn list_in(&self, group: &str, key: &str) -> Vec<String> {
        self.raw(group, key).map(split_list).unwrap_or_default()
    }

    /// A localized string, following the specification's matching order
    fn localized(&self, group: &str, key: &str, locale: Option<&str>) -> Option<String> {
        let keys = locale.map(locale_keys).unwrap_or_default();
        keys.iter()
            .find_map(|suffix| self.raw(group, &format!("{key}[{suffix}]")))
            .or_else(|| self.raw(group, key))
            .map(|value| unescape(value, false))
    }

    /// The name to show, or the file name when there is none
    pub fn name(&self, locale: Option<&str>) -> String {
        self.localized(MAIN_GROUP, "Name", locale)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| {
                let stem = self.path.file_stem().unwrap_or_default();
                stem.to_string_lossy().into_owned()
            })
    }

    pub fn has_action(&self, action: &str) -> bool {
        self.list("Actions").iter().any(|id| id == action)
            && self.groups.contains_key(&action_group(action))
    }

    /// The command line for the entry, or one of its actions, opening `uris`
    pub fn command(
        &self,
        action: Option<&str>,
        uris: &[String],
        locale: Option<&str>,
    ) -> Result<Vec<String>, String> {
        let group = action.map_or_else(|| MAIN_GROUP.to_owned(), action_group);
        let exec = self
            .raw(&group, "Exec")
            .map(|value| unescape(value, false))
            .filter(|exec| !exec.trim().is_empty())
            .ok_or_else(|| format!("{} has no Exec in [{group}]", self.path.display()))?;
        let args = split_exec(&exec).map_err(|error| {
            format!("{}: invalid Exec \"{exec}\": {error}", self.path.display())
        })?;
        let fields = Fields {
            uris,
            files: uris.iter().filter_map(|uri| local_path(uri)).collect(),
            icon: self.string("Icon").filter(|icon| !icon.is_empty()),
            name: self.name(locale),
            path: self.path.to_string_lossy().into_owned(),
        };
        let command: Vec<String> = args.iter().flat_map(|arg| fields.expand(arg)).collect();
        if command.is_empty() {
            return Err(format!("{}: Exec \"{exec}\" is empty", self.path.display()));
        }
        Ok(command)
    }
}

fn action_group(action: &str) -> String {
    format!("Desktop Action {action}")
}

/// Finds the file of a desktop file ID in the `applications` directories
pub fn find(app_id: &str, data_dirs: &[PathBuf]) -> Option<PathBuf> {
    let id = app_id.strip_suffix(".desktop").unwrap_or(app_id);
    let invalid = id.is_empty()
        || id.contains(['/', '\0'])
        || id
            .split('-')
            .any(|part| part.is_empty() || part == "." || part == "..");
    if invalid {
        return None;
    }
    data_dirs
        .iter()
        .find_map(|dir| lookup(&dir.join("applications"), id))
}

// A dash in an ID may also stand for a subdirectory: kde-foo is kde/foo.desktop
fn lookup(dir: &Path, id: &str) -> Option<PathBuf> {
    let file = dir.join(format!("{id}.desktop"));
    if file.is_file() {
        return Some(file);
    }
    id.match_indices('-').find_map(|(index, _)| {
        let subdir = dir.join(&id[..index]);
        subdir
            .is_dir()
            .then(|| lookup(&subdir, &id[index + 1..]))
            .flatten()
    })
}

// lang_COUNTRY@MODIFIER, lang_COUNTRY, lang@MODIFIER, lang
fn locale_keys(locale: &str) -> Vec<String> {
    let (rest, modifier) = match locale.split_once('@') {
        Some((rest, modifier)) => (rest, Some(modifier)),
        None => (locale, None),
    };
    let rest = rest.split_once('.').map_or(rest, |(rest, _)| rest);
    let (lang, country) = match rest.split_once('_') {
        Some((lang, country)) => (lang, Some(country)),
        None => (rest, None),
    };
    if lang.is_empty() || lang == "C" || lang == "POSIX" {
        return Vec::new();
    }
    let mut keys = Vec::new();
    if let (Some(country), Some(modifier)) = (country, modifier) {
        keys.push(format!("{lang}_{country}@{modifier}"));
    }
    if let Some(country) = country {
        keys.push(format!("{lang}_{country}"));
    }
    if let Some(modifier) = modifier {
        keys.push(format!("{lang}@{modifier}"));
    }
    keys.push(lang.to_owned());
    keys
}

fn unescape(value: &str, list: bool) -> String {
    let mut text = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            text.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => text.push(' '),
            Some('n') => text.push('\n'),
            Some('t') => text.push('\t'),
            Some('r') => text.push('\r'),
            Some('\\') => text.push('\\'),
            Some(';') if list => text.push(';'),
            Some(other) => {
                text.push('\\');
                text.push(other);
            }
            None => text.push('\\'),
        }
    }
    text
}

fn split_list(value: &str) -> Vec<String> {
    let mut items = Vec::new();
    let mut item = String::new();
    let mut escaped = false;
    for c in value.chars() {
        if escaped {
            item.push('\\');
            item.push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == ';' {
            items.push(unescape(&std::mem::take(&mut item), true));
        } else {
            item.push(c);
        }
    }
    if escaped {
        item.push('\\');
    }
    items.push(unescape(&item, true));
    items.retain(|item| !item.is_empty());
    items
}

#[derive(Debug, PartialEq)]
struct Arg {
    text: String,
    quoted: bool,
}

// Splits Exec into arguments; quoted ones keep field codes as text
fn split_exec(exec: &str) -> Result<Vec<Arg>, &'static str> {
    let mut args = Vec::new();
    let mut current: Option<Arg> = None;
    let mut chars = exec.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\n' => args.extend(current.take()),
            '"' => {
                let arg = current.get_or_insert_with(|| Arg {
                    text: String::new(),
                    quoted: false,
                });
                arg.quoted = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(c @ ('"' | '`' | '$' | '\\')) => arg.text.push(c),
                            Some(c) => {
                                arg.text.push('\\');
                                arg.text.push(c);
                            }
                            None => return Err("unterminated quote"),
                        },
                        Some(c) => arg.text.push(c),
                        None => return Err("unterminated quote"),
                    }
                }
            }
            c => current
                .get_or_insert_with(|| Arg {
                    text: String::new(),
                    quoted: false,
                })
                .text
                .push(c),
        }
    }
    args.extend(current);
    Ok(args)
}

struct Fields<'a> {
    uris: &'a [String],
    files: Vec<String>,
    icon: Option<String>,
    name: String,
    path: String,
}

impl Fields<'_> {
    fn expand(&self, arg: &Arg) -> Vec<String> {
        if arg.quoted {
            return vec![arg.text.replace("%%", "%")];
        }
        match arg.text.as_str() {
            "%F" => return self.files.clone(),
            "%U" => return self.uris.to_vec(),
            "%i" => {
                return self
                    .icon
                    .iter()
                    .flat_map(|icon| ["--icon".to_owned(), icon.clone()])
                    .collect();
            }
            _ => {}
        }
        let mut text = String::new();
        let mut only_codes = true;
        let mut chars = arg.text.chars();
        while let Some(c) = chars.next() {
            if c != '%' {
                text.push(c);
                only_codes = false;
                continue;
            }
            match chars.next() {
                Some('f') => text.push_str(self.files.first().map_or("", String::as_str)),
                Some('u') => text.push_str(self.uris.first().map_or("", String::as_str)),
                Some('c') => text.push_str(&self.name),
                Some('k') => text.push_str(&self.path),
                Some('%') => {
                    text.push('%');
                    only_codes = false;
                }
                // Deprecated, or not allowed inside another argument
                Some(_) => {}
                None => {
                    text.push('%');
                    only_codes = false;
                }
            }
        }
        // An argument that was only a field code with nothing to put in goes away
        if text.is_empty() && only_codes {
            Vec::new()
        } else {
            vec![text]
        }
    }
}

/// The local path of a `file:` URI or an absolute path
fn local_path(uri: &str) -> Option<String> {
    if uri.starts_with('/') {
        return Some(uri.to_owned());
    }
    let rest = uri.strip_prefix("file://")?;
    // Only the local host
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    path.starts_with('/').then(|| percent_decode(path))
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(byte)) => {
                decoded.push(byte);
                i += 3;
            }
            (byte, _) => {
                decoded.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(text: &str) -> DesktopEntry {
        DesktopEntry::parse(Path::new("/apps/org.example.App.desktop"), text)
    }

    fn command(text: &str, uris: &[&str]) -> Result<Vec<String>, String> {
        let uris: Vec<String> = uris.iter().map(|uri| uri.to_string()).collect();
        entry(text).command(None, &uris, None)
    }

    #[test]
    fn reads_strings_booleans_and_lists() {
        let entry = entry(
            "# comment\n[Desktop Entry]\nName = Example\\sApp\nHidden=true\n\
             OnlyShowIn=GNOME;Fluo;\nKeywords=a\\;b;c\n[Other]\nName=Ignored\n",
        );
        assert_eq!(entry.string("Name").as_deref(), Some("Example App"));
        assert!(entry.boolean("Hidden"));
        assert!(!entry.boolean("Terminal"));
        assert_eq!(entry.list("OnlyShowIn"), ["GNOME", "Fluo"]);
        assert_eq!(entry.list("Keywords"), ["a;b", "c"]);
    }

    #[test]
    fn picks_the_closest_translation() {
        let entry = entry(
            "[Desktop Entry]\nName=Files\nName[it]=File\nName[it_IT]=Archivio\n\
             Name[sr@latin]=Datoteke\n",
        );
        assert_eq!(entry.name(Some("it_IT.UTF-8")), "Archivio");
        assert_eq!(entry.name(Some("it_CH")), "File");
        assert_eq!(entry.name(Some("sr_RS@latin")), "Datoteke");
        assert_eq!(entry.name(Some("de_DE")), "Files");
        assert_eq!(entry.name(Some("C")), "Files");
        assert_eq!(entry.name(None), "Files");
    }

    #[test]
    fn falls_back_to_the_file_name() {
        assert_eq!(entry("[Desktop Entry]\n").name(None), "org.example.App");
    }

    #[test]
    fn splits_exec_with_quotes() {
        assert_eq!(
            command(
                r#"[Desktop Entry]
Exec=app --title "Hello World" "a\\"b" "c\\\\d" "$\\$x" plain"#,
                &[]
            ),
            Ok(vec![
                "app".into(),
                "--title".into(),
                "Hello World".into(),
                "a\"b".into(),
                "c\\d".into(),
                "$$x".into(),
                "plain".into()
            ])
        );
        assert!(command("[Desktop Entry]\nExec=app \"open", &[]).is_err());
        assert!(command("[Desktop Entry]\nExec=", &[]).is_err());
        assert!(command("[Desktop Entry]\nName=x\n", &[]).is_err());
    }

    #[test]
    fn removes_field_codes_without_uris() {
        assert_eq!(
            command("[Desktop Entry]\nExec=app %U --file=%f %F %u 100%%", &[]),
            Ok(vec!["app".into(), "--file=".into(), "100%".into()])
        );
    }

    #[test]
    fn expands_uris_and_files() {
        let uris = ["file:///tmp/a%20b.txt", "https://example.org/", "/srv/c"];
        assert_eq!(
            command("[Desktop Entry]\nExec=app %U", &uris),
            Ok(vec![
                "app".into(),
                "file:///tmp/a%20b.txt".into(),
                "https://example.org/".into(),
                "/srv/c".into()
            ])
        );
        assert_eq!(
            command("[Desktop Entry]\nExec=app %F", &uris),
            Ok(vec!["app".into(), "/tmp/a b.txt".into(), "/srv/c".into()])
        );
        assert_eq!(
            command("[Desktop Entry]\nExec=app %f", &uris),
            Ok(vec!["app".into(), "/tmp/a b.txt".into()])
        );
        assert_eq!(
            command("[Desktop Entry]\nExec=app --open=%u", &uris),
            Ok(vec!["app".into(), "--open=file:///tmp/a%20b.txt".into()])
        );
    }

    #[test]
    fn expands_icon_name_and_location() {
        assert_eq!(
            command(
                "[Desktop Entry]\nName=Example\nIcon=example\nExec=app %i %c %k %d \"%c\"",
                &[]
            ),
            Ok(vec![
                "app".into(),
                "--icon".into(),
                "example".into(),
                "Example".into(),
                "/apps/org.example.App.desktop".into(),
                "%c".into()
            ])
        );
        assert_eq!(
            command("[Desktop Entry]\nExec=app %i", &[]),
            Ok(vec!["app".into()])
        );
    }

    #[test]
    fn reads_actions() {
        let entry = entry(
            "[Desktop Entry]\nExec=app\nActions=new-window;missing;\n\
             [Desktop Action new-window]\nName=New Window\nExec=app --new-window\n",
        );
        assert!(entry.has_action("new-window"));
        assert!(!entry.has_action("missing"));
        assert!(!entry.has_action("other"));
        assert_eq!(
            entry.command(Some("new-window"), &[], None),
            Ok(vec!["app".into(), "--new-window".into()])
        );
    }

    #[test]
    fn finds_entries_by_id() {
        let data = tempfile::tempdir().unwrap();
        let system = tempfile::tempdir().unwrap();
        let apps = data.path().join("applications");
        fs::create_dir_all(apps.join("kde")).unwrap();
        fs::write(apps.join("org.example.App.desktop"), "").unwrap();
        fs::write(apps.join("kde/org.kde.App.desktop"), "").unwrap();
        let system_apps = system.path().join("applications");
        fs::create_dir_all(&system_apps).unwrap();
        fs::write(system_apps.join("org.example.App.desktop"), "").unwrap();
        fs::write(system_apps.join("org.example.Other.desktop"), "").unwrap();
        let dirs = [data.path().to_path_buf(), system.path().to_path_buf()];

        assert_eq!(
            find("org.example.App", &dirs),
            Some(apps.join("org.example.App.desktop"))
        );
        assert_eq!(
            find("org.example.App.desktop", &dirs),
            Some(apps.join("org.example.App.desktop"))
        );
        assert_eq!(
            find("kde-org.kde.App", &dirs),
            Some(apps.join("kde/org.kde.App.desktop"))
        );
        assert_eq!(
            find("org.example.Other", &dirs),
            Some(system_apps.join("org.example.Other.desktop"))
        );
        for id in ["missing", "", "../x", "..-applications-x", "a--b"] {
            assert_eq!(find(id, &dirs), None, "{id}");
        }
    }
}

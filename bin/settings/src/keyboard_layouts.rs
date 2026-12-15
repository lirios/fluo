// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The keyboard layouts that XKB knows, from its rules list.

use std::fs;

const RULES: &str = "/usr/share/X11/xkb/rules/evdev.lst";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub code: String,
    pub name: String,
}

/// The layouts of this system sorted by name, or none without XKB's data
pub fn load() -> Vec<Layout> {
    fs::read_to_string(RULES)
        .map(|rules| parse(&rules))
        .unwrap_or_default()
}

/// The `! layout` section of a rules list
fn parse(rules: &str) -> Vec<Layout> {
    let mut layouts: Vec<Layout> = rules
        .lines()
        .skip_while(|line| line.trim() != "! layout")
        .skip(1)
        .take_while(|line| !line.starts_with('!'))
        .filter_map(|line| line.trim().split_once(char::is_whitespace))
        // Not a layout, but the lack of one
        .filter(|(code, _)| *code != "custom")
        .map(|(code, name)| Layout {
            code: code.to_owned(),
            name: name.trim().to_owned(),
        })
        .collect();
    layouts.sort_by(|a, b| a.name.cmp(&b.name));
    layouts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_layout_section() {
        let rules = "! model\n  pc105  Generic\n\n! layout\n  us     English (US)\n  \
                     custom  A user-defined custom Layout\n  it     Italian\n\n\
                     ! variant\n  intl   us: International\n";
        let codes: Vec<String> = parse(rules).into_iter().map(|layout| layout.code).collect();
        assert_eq!(codes, ["us", "it"]);
    }
}

// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! The command line.

use clap::{Parser, builder::PossibleValuesParser};

use crate::modules::MODULES;

/// Settings of the Fluo desktop
#[derive(Debug, Parser)]
#[command(name = "fluo-settings", version)]
pub struct Cli {
    /// The module to open
    #[arg(value_parser = PossibleValuesParser::new(MODULES))]
    pub module: Option<String>,

    /// Print the modules and exit
    #[arg(long, conflicts_with_all = ["module", "dbus_service"])]
    pub list_modules: bool,

    /// Show nothing until asked over D-Bus, for D-Bus activation
    #[arg(long, conflicts_with = "module")]
    pub dbus_service: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_a_known_module_only() {
        let cli = Cli::try_parse_from(["fluo-settings", "power"]).unwrap();
        assert_eq!(cli.module.as_deref(), Some("power"));
        assert!(Cli::try_parse_from(["fluo-settings", "nothing"]).is_err());
        assert!(Cli::try_parse_from(["fluo-settings", "--dbus-service", "power"]).is_err());
    }
}

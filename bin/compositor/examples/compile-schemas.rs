// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Compiles the settings schemas of the source tree, to run Fluo from it
//! without installing them. It is built with the settei that the compositor
//! reads them with:
//!
//! ```sh
//! cargo run -p fluo-compositor --example compile-schemas -- data/settings target/schemas
//! ```
//!
//! Then point `SETTEI_SCHEMA_DIR` at the second directory.

use std::{env, error::Error, path::PathBuf};

use settei::schema::CompiledSchemas;

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1).map(PathBuf::from);
    let (Some(schemas), Some(target), None) = (args.next(), args.next(), args.next()) else {
        return Err("usage: compile-schemas SCHEMA_DIR TARGET_DIR".into());
    };
    CompiledSchemas::compile_dir(schemas, true)?.write_to_dir(&target)?;
    Ok(())
}

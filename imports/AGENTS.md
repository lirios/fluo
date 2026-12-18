## Conventions

- Every module is written in Rust with cxx-qt: a crate in its own directory under `imports/`,
  with a `cdylib` named after the URI with underscores (`Fluo_Services_Brightness`) that calls
  `fluo_qml_plugin::export_plugin!`, a build script that calls `fluo_qml_plugin::build`, and an
  entry in `MODULES` in `xtask/src/main.rs`.
- Keep its logic in a plain Rust crate (`crates/<name>`) and test it there: the module has no
  Rust tests, because a test harness would need all of Qt. Test what QML sees in `tests/`.
- A missing backend or device is not an error: expose it as a property (`available`).
- See `docs/architecture/brightness.md` for how the modules are built.

## Conventions

- Put `using namespace Qt::StringLiterals;` in `.cpp` files and write string literals as
  `u"text"_s` (`QString`) and `"text"_L1` (`QLatin1StringView`, for comparisons and lookups).
  Do not use `QStringLiteral`, `QLatin1String` or `QLatin1Char`; use `u'c'` for characters.
- Add each module to `services/CMakeLists.txt` with `liri_add_qml_module`, and add its source
  directory to the target's include directories.
- A missing backend or device is not an error: expose it as a property (`available`).
- A module written in Rust with cxx-qt is a crate in its own directory under `imports/`, with a
  `staticlib` named after the URI with underscores (`Fluo_Services_Brightness`), and one
  `fluo_add_rust_qml_module` call in `crates/CMakeLists.txt` instead of `liri_add_qml_module`.
  Keep its logic in a plain Rust crate (`crates/<name>`) and test it there. See
  `docs/architecture/brightness.md`.

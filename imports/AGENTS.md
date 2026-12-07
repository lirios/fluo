## Conventions

- Put `using namespace Qt::StringLiterals;` in `.cpp` files and write string literals as
  `u"text"_s` (`QString`) and `"text"_L1` (`QLatin1StringView`, for comparisons and lookups).
  Do not use `QStringLiteral`, `QLatin1String` or `QLatin1Char`; use `u'c'` for characters.
- Add each module to `services/CMakeLists.txt` with `liri_add_qml_module`, and add its source
  directory to the target's include directories.
- A missing backend or device is not an error: expose it as a property (`available`).

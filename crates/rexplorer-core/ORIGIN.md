# rexplorer-core for Liquid

Windows Shell folder, item, icon and COM support from [CodingDiego/rexplorer v1.5.0](https://github.com/CodingDiego/rexplorer/tree/v1.5.0/crates/core/src). Copyright 2026 Diego Palacios, MIT. See [LICENSE](LICENSE).

Archive SHA-256 29a81fbfd435fbe5786392fd13c9d2a442bbcf6082b0ba9151eb7e62777dc9cd.

Liquid uses a bounded folder enumerator, its own translations, host and shader surfaces. Only the device-name check from archive.rs is needed. The standalone application, its updates, registration code, archive engine and upstream test suites are outside this build. Integration tests run in smooth-shell.

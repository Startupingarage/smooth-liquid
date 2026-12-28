# rexplorer for Smooth Liquid

Based on [CodingDiego/rexplorer v1.5.0](https://github.com/CodingDiego/rexplorer/tree/v1.5.0). Copyright 2026 Diego Palacios. The upstream [MIT license](LICENSE) is preserved. The integrated application uses Smooth Liquid code and is distributed under [GPL-3.0-only](../../LICENSE).

The source ZIP used for this integration has SHA-256 `29a81fbfd435fbe5786392fd13c9d2a442bbcf6082b0ba9151eb7e62777dc9cd`.

## Changes for Liquid

- [Build](../../tools/Build.ps1) compiles the manager from this workspace, with the same Direct3D compositor as the taskbar. The installer embeds the resulting binary. The manager runs on demand in a separate process.
- The [glass worker](crates/app/src/glass.rs) renders a shared background behind native tabs, toolbar, sidebar and file views. The [window frame](crates/app/src/frame.rs) integrates window controls with the tabs, preserves resizing and stores placement in the module profile.
- [Search and disk usage](crates/app/src/liquid.rs) can use the bundled fd and dust on local drives. The manager verifies the helpers before launch, limits time and output, and keeps its native implementations as fallbacks.
- The Liquid host manages installation, updates and optional folder handling. The module does not install an independent updater, take over desktop icons or share a session with standalone rexplorer. Its profile and application ID are separate.
- The RAR reader and its non-free dependency are excluded. Open RAR files with an associated application. The embedded [quick panel](../../crates/rexplorer-core/ORIGIN.md) uses a separate subset of the MIT Shell helpers.
- The 0.5.9 test suite includes a minimal right-to-left language fixture, uses localized Windows storage units and checks the RAR delegation boundary separately from the cached listing and drag behavior.

Run the commands in [BUILDING.md](../../BUILDING.md) to reproduce the integration. The standalone upstream installer is not required.

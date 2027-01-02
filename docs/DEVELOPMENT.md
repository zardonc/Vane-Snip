# Windows development

Read the checkout's `LOCAL-DEV-ENV.md` first. The supported application target
is `x86_64-pc-windows-msvc`; Rust is pinned by `rust-toolchain.toml`. Install
Visual Studio Build Tools with the Desktop development with C++ workload and
the Windows SDK. Run from PowerShell 7 with the MSVC environment initialized.

Copy `.cargo/config.example.toml` to `.cargo/config.toml`. Give each checkout
its own final output directory. The intermediate directory normally inherits
the public cache's workspace hash. If an existing directory contains artifacts
from another compiler, select a new intermediate namespace under the public
cache with `build.build-dir`; keep the old cache in place. Resolve Cargo with
`rustup which cargo` and prepend that executable's directory to `PATH` for
every invocation. Do not mix rustc versions in one build.

```powershell
pwsh -File scripts/verify.ps1
cargo run --locked -p vane-snip
```

Verification compiles before executing tests. Individual test executables have
a 60-second execution limit. Full command output is retained in the ignored
`target/implementation-evidence` directory. `cargo run -p xtask --locked --
licenses` checks the active Windows dependency graph's SPDX expressions; a
GPL, LGPL or AGPL-only license, an unknown license, or a missing declaration
fails closed. An OR expression may use an explicitly permitted license branch.
The Windows GPUI graph includes `option-ext` under MPL-2.0. Its source remains
unmodified; retain its license and source availability notices when packaging.
The guard permits this file-level license, and rejects GPL-family requirements.
The guard also permits the exact `Apache-2.0 WITH LLVM-exception` expression
used by `winx`, a Windows dependency of the capability-based credential store;
retain its license and exception notices when packaging.

The domain package owns appearance, localization, image geometry and workflow
policies. The application owns GPUI views and Windows adapters, including
`windows_credentials` and the translation composition root. The core
`SecretStore` port keeps model resolution platform independent. Shared settings
handles use one synchronized connection per canonical directory; update a
section through `SettingsService` or `SettingsDatabase::update_application`
instead of writing a stale whole-window snapshot. OCR, AI recognition and
translation use these boundaries; MCP remains a separate extension boundary.

Brilliant's specified off-track fill (`#8B949B`) has only 2.60–2.87:1 contrast
against its pastel stages. Keep that fill and the white thumb, but add a 1px
`#666666` boundary in light mode to meet non-text contrast at the control edge.
The theme test checks the boundary rather than asserting an impossible ratio
for the specified fill.

# Local development environment

Shared guidance for repositories on this Windows workstation. Apply the sections
relevant to the project's stack; project instructions define versions, build
commands and acceptance checks. When reusing this guide on another machine,
replace the public cache root in the configuration and examples.

## Toolchains

- Use PowerShell 7 on Windows, uv for Python and nvm for Node.js.
- Follow the project's version files, package-manager declaration and lockfiles.
  Install dependencies with its documented locked or frozen command.
- Resolve executables with `Get-Command`; check versions and help when needed.
  An available MCP tool does not imply that its corresponding CLI is installed.
- If Python resolves to the Windows Store alias, use `uv python find` with the
  project's required version and prepend that installation directory to the
  current process's `PATH`.
- For Rust, resolve Cargo from the repository root with `rustup which cargo`.
  Use that binary and keep its toolchain directory first on `PATH` when invoking
  project scripts. Restore temporary environment changes with `try/finally`.
- Initialize MSVC for Windows native builds that require it. Follow the
  project's platform prerequisites and its own verification commands.

## Browser

Use Obscura MCP first. Discover the required MCP tools by name, then:

1. Navigate with `browser_navigate`.
2. Find relevant text with `browser_search`, or read specific values with `browser_evaluate`.
3. For page structure, use `browser_markdown` or `browser_snapshot` with a bounded `max_chars` (start at 4,000).
4. Before clicking or filling, obtain current references from `browser_interactive_elements`.

Use Chrome DevTools MCP when Obscura is blocked. Using the system browser requires explicit user approval.

### Optional Obscura CLI

MCP availability does not imply that the `obscura` executable is installed. Use these CLI examples only when `Get-Command obscura` succeeds; consult `obscura fetch --help` for flags.

Save large output to ignored files:

```powershell
obscura fetch https://example.com --dump text --output target/obscura-page.txt
```

For the project's local dev server, the CLI requires private-network access:

```powershell
obscura fetch http://127.0.0.1:1420 --allow-private-network --dump text --output target/obscura-local.txt
```

## Rust build cache

### Configuration

The public Cargo cache root on this machine is
`C:\Users\inthe\IdeaProjects\cargo-build-cache`. The user-level
`%USERPROFILE%\.cargo\config.toml` contains:

```toml
[build]
build-dir = "C:/Users/inthe/IdeaProjects/cargo-build-cache/{workspace-path-hash}"

[profile.dev]
debug = "line-tables-only"

[profile.dev.package."*"]
debug = false

[cache]
auto-clean-frequency = "1 day"
```

Intermediate artifacts are isolated by workspace. Each project or parallel
checkout should select a unique final output namespace in its
`.cargo/config.toml`; replace `my-project-main` below:

```toml
[build]
target-dir = "C:/Users/inthe/IdeaProjects/cargo-build-cache/targets/my-project-main"
```

Keep the project's selected toolchain. `build-dir` requires Cargo 1.91 or later;
the new directory layout requires Cargo 1.100 or later. A custom `CARGO_HOME`
needs its own user configuration.

Repository configuration, environment variables and command-line overrides can
change the effective paths. Use absolute paths under the public root for
checkouts elsewhere, and verify both directories before building. Keep an
independent `rust-analyzer.cargo.targetDir` unset when using normal Cargo output.

### Effective paths and development profiles

After dependency setup, run this from the repository root. Add `--offline`
when the required dependencies are already cached:

```powershell
$ErrorActionPreference = 'Stop'
$taskCargo = rustup which cargo
if ($LASTEXITCODE -ne 0) { throw 'Selected Cargo is unavailable' }
$taskMetadataJson = & $taskCargo metadata --locked --no-deps --format-version 1
if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed' }
$taskMetadata = $taskMetadataJson | ConvertFrom-Json
$taskBuildRoot = [IO.Path]::GetFullPath($taskMetadata.build_directory)
$taskTargetRoot = [IO.Path]::GetFullPath($taskMetadata.target_directory)
```

Keep existing target directories, WASM, resources, packages and evidence in
place. Resource preparation paths remain independent of Cargo output paths.

Workspace code retains filename/line information in backtraces; non-workspace
dependencies omit debug information. The `test` profile inherits `dev`; keep
project-specific optimization settings and daily incremental compilation.
Different effective settings may still produce separate cached artifacts.

Cargo configuration overrides matching manifest profile settings. For temporary
full-debug builds with local-variable inspection, use:

```powershell
& $taskCargo --config 'profile.dev.debug=2' --config 'profile.dev.package."*".debug=2' build --locked
```

The standard profiles provide these space-saving defaults without a custom
default profile. Configure `build.profile`, `install.profile` or `trim-paths`
only when the project needs their specific behavior.

### NTFS compression and maintenance

On NTFS, mark the public root for compression inheritance and apply recursive
compression only to the resolved workspace's intermediate directory. New files
inherit their parent directory's compression state; existing files need the
recursive operation:

```powershell
$taskCacheRoot = 'C:\Users\inthe\IdeaProjects\cargo-build-cache'
$taskCachePrefix = [IO.Path]::GetFullPath($taskCacheRoot).TrimEnd('\') + '\'
if (!$taskBuildRoot.StartsWith($taskCachePrefix, [StringComparison]::OrdinalIgnoreCase)) {
  throw 'Intermediate directory is outside the public cache root'
}
New-Item -ItemType Directory -Force -Path $taskCacheRoot | Out-Null
& compact.exe /c /i /q $taskCacheRoot
if ($LASTEXITCODE -ne 0) { throw 'Directory compression failed' }
New-Item -ItemType Directory -Force -Path $taskBuildRoot | Out-Null
& compact.exe /c "/s:$taskBuildRoot" /i /q
if ($LASTEXITCODE -ne 0) { throw 'Intermediate compression reported an error' }
```

Inspect the command summary for skipped files and verify file compression
attributes. Savings and performance depend on the workload.

The explicit `1 day` GC setting is Cargo's default check frequency. It manages
registry/git download caches, not compiled artifacts; automatic deletion is
disabled offline. Cleanup requires confirmed ownership, inactivity and
authorized scope. Preserve existing targets and user data; a toolchain upgrade
alone does not establish that the public cache can be deleted.

## Verification and tool output

- Use the project's documented checks. Record commands, results, source
  revision and material limitations. Separate compilation from timed test
  execution and preserve the project's timeouts.
- For UI checks, inspect the project's browser/test configuration and establish
  that one relevant flow runs before expanding the suite. Resolve startup
  restrictions before treating them as assertion failures. Browser preview
  does not establish native storage, offline or release readiness.
- Follow the user or workflow's browser selection. Discover available tools,
  read bounded page state and obtain current locators before UI actions.
- Store logs and captures in a project/task-specific evidence directory:
  under the resolved target for Cargo projects, or the project's designated
  artifact directory otherwise. Create directories before parallel writers.
- Keep combined tool output within 6,000 characters. Retain complete responses,
  select fields or line ranges, and check the total before displaying it.
  In `functions.exec`, use `store()` for full results and emit one bounded
  `text()` summary. Inspect every exit status.
- Check command success before parsing captures. Parse complete JSON before
  selecting fields; preserve raw logs when stripping terminal escapes.
- Search with `rg`, read relevant instructions once and reuse retained results.
  Batch independent reads; keep dependent operations and mutations sequential.
- Keep credentials in environment variables or ignored private configuration.
  Keep secrets and private service settings out of documentation and logs.
- Stop only services and test processes started for the task. Preserve unrelated
  processes, existing edits and learning data.

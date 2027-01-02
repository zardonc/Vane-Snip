# PR #14 diagnosis and repair coverage

Review baseline: `0a30a1f`, branch `feat/model-recognition-translation`.
The supplied review has 9 standards findings, 15 spec findings and 8 structural
observations. The pre-existing model-settings test-selector refactor is retained.

## Standards findings

| ID | Treatment and evidence |
| --- | --- |
| 1 | Translation observes LiveTheme and system appearance; panes/status use Palette. Native tests inspect painted colors in Light, Dark and System. |
| 2 | One four-control translation header; options expand below. Embedded Back replaces Pin. Editor keeps a single visible annotation-ignore toggle beneath the floating dock (removed duplicate menu entry). |
| 3 | Model edit/delete, key save, pin, cancel, swap and translation controls use bundled icons (including `Pencil`, `Pin`, `X`, `ArrowLeftRight` in `ExtraIcons`), tooltips and accessible labels where clear. Pin reflects active state. |
| 4 | Sage/ice/charcoal result stages, themed inner cards and code font; peach/sage provenance badges; primary copy split capsule; ice feedback with information marker. |
| 5 | Model UI, diagnostics, language names and translation actions use core en/zh catalogs (`Catalog::global` shared in recognition, recognition settings, models, and translation). Picker values are independent of translated labels. |
| 6 | Screenshot OCR errors remain typed through execution and presentation. Regressions cover context-wrapped missing-language errors and localized help. |
| 7 | DeepL uses SecretInput, clearing on page exit/hide/close. Decrypted provider buffers use Zeroizing. Native lifecycle/credential tests cover owned buffers. External limits are documented. |
| 8 | DPAPI/filesystem implementation moved to app; core exposes SecretStore. App composes configured translation. SettingsService exposes profile/routes operations; canonical database handles share connection/cache with external-write invalidation. |
| 9 | Integration, editor header, schema/capture settings, development ports and credential/provider limitations updated against code. |

## Spec findings

| ID | Treatment and evidence |
| --- | --- |
| Missing 1 | Slot one accepts Google, Microsoft, DeepL Free/Pro and model profiles. Channel/binding commit atomically. Picker confirmation persists before translation; native reopen and atomic-rejection tests cover it. |
| Missing 2 | Per-type stages and primary copy split capsule implemented; exact-source copying remains independent of rendered output. |
| Missing 3 | Numbered paragraph cues show paired peach cards below editable/resizable panes. Cue controls wrap and scroll. Language labels localized; embedded Back replaces Pin. Pairing is ordinal, not inferred semantic alignment. |
| Missing 4 | Transient question editor and Ask action; question reaches model prompt, replacement image clears draft. Native real-request test covers submission. |
| Missing 5 | Covered by Standards 7 and DeepL lifecycle tests. |
| Missing 6 | Loopback profiles use sage local badge and no-key-required status. Remote profiles retain credential requirements. |
| Scope 1 | Probe sends one deterministic 64x32 OK image; wire regression rejects the former two-image request. Protocol success does not prove vision comprehension. |
| Scope 2 | QR remains offline; its dead editable AI prompt is excluded from settings. |
| Wrong 1 | Exact model-source copy retains code indentation/nested Markdown. Native copy regression covers the actual window. |
| Wrong 2 | Offline text has an unambiguous LastUsed identifier. Versioned legacy ambiguity resolves locally; explicit AI defaults remain explicit. Persistence/privacy regressions cover this. |
| Wrong 3 | Direct image translation uses visual slot two and bounded white-matted JPEG. Retranslate retains image; native loopback tests verify two requests, route and encoding. |
| Wrong 4 | Short multiline input stays in one request. Oversized input splits at bounded Unicode-safe paragraph positions, retaining separators. |
| Wrong 5 | Detection removes tiny output-token cap and strips reasoning before language validation. Controlled-provider tests cover thinking and visible streaming. |
| Wrong 6 | Both temporary-model menu actions bypass QR once. Real generated QR and four loopback requests cover overrides and subsequent question submission. |
| Wrong 7 | Resolution retains LlmError; presentation translates typed diagnostics and gives localized recovery for unknown configuration failures. |

## Structural observations

| Category | Treatment and retained boundaries |
| --- | --- |
| Duplicated code | Shared thinking filter/visible streaming, alpha matte, upload encoder and core screenshot workflow remove duplicated policies. Window registries retain different acquisition/target semantics and separate race regressions. Provider framing stays protocol-specific. |
| Primitive obsession | Typed translation errors, private credential LoadError, ProfileField, stable picker identities. Language tags remain interoperable strings at wire/storage boundaries. |
| Divergent change | Grouped ModelSettingsState; extracted profile/translation/routing/draft page sections; native adapter and provider composition moved out of core. Recognition retains cohesive ephemeral policy. |
| Repeated switches | ModelRoutes route/route_mut and shared recognized-type labels centralize common policy; protocol-specific mapping and UI-specific action captions retain explicit matches. |
| Data clumps | ImageTranslationRequest and ResolvedModel group request/provider context; shared screenshot execution coordinates languages/cancellation. Wire functions retain explicit protocol-required fields. |
| Feature envy | SettingsService owns durable profile/route operations; grouped form state/extracted sections localize GPUI callbacks. Atomic section writes protect other windows. |
| Speculative generality | App calls ScreenshotTranslation::run_with. Unused duplicate `ports::SecretStore` removed. `#[allow(dead_code)]` remains on `LlmResponseFormat::JsonObject` (`crates/core/src/llm/mod.rs:82`). Gemini implements nonstream/JSON; Anthropic implements nonstream and explicitly rejects unsupported JSON. Wire tests cover contracts. |
| Mysterious name | NetworkOrTimeout renamed Network, distinct from Timeout. RecognitionOutput.produced_by_model separates provenance from actual request mode. |

## Diagnosis evidence

Red regressions reproduced offline/AI confusion, indentation loss, multiline
fragmentation, extra probe image, PNG upload, DeepL lifecycle retention and OCR
error erasure. Cross-window settings reproduced stale cached prompts; shared
section transactions/cache invalidation now preserve the other window's edit.

Full verification exposed two deterministic image-translation timeouts. A new
encoder test proved thumbnail(2048,2048) enlarged a 2x2 image to 2048x2048,
taking about two seconds. Encoding now resizes only oversized images. Its size
regression passes, and both original failures pass together in about 0.01s
without extending their deadlines.

## Verification and limits

Run scripts/verify.ps1: format, all-target checks, Clippy with warnings denied,
licenses, test compilation, executables with a 60-second deadline each, doctests.
Logs stay in ignored target/implementation-evidence. The complete script passed (see current CI/local `scripts/verify.ps1` run for exact
executable counts). Format, all-target checks, Clippy, licenses and CRLF-aware
diff checks passed. An earlier full application run hit the existing 60-second
limit; the stopped editor case passed independently in 1.24 seconds, and the
subsequent complete run passed under the unchanged limit. No specific runtime
defect was established for that earlier execution overrun.

No live paid provider, language-pack removal or manual pixel comparison was
used. Native GPUI and loopback tests verify application behavior, not remote
availability or OS/third-party memory zeroization. See
docs/model-credential-limitations.md for those boundaries.

## Round 7 follow-up (baseline `6f8d143`)

The failures came from separate UI and execution channel policies, inherited
light rich-text colors on a dark stage, an omitted untrusted-link callback,
and Select wrappers requesting the entire parent size. The repair keeps policy
in core transactions and makes the code-stage presentation explicit.

| Finding | Repair and regression coverage |
| --- | --- |
| Legacy Model without Slot 1 | Core reconciles the stored channel to Google in the same Immediate transaction used by `run()`. Opening/reloading reconciles too. Explicit Model selection without a binding returns typed `LlmError::Unconfigured`; valid channels and inactive bindings are preserved. Core transaction and actual native `run()`/Retranslate regressions cover external legacy writes. |
| NEW-R7-1 / code contrast | Explicit link/hover, inline code foreground/background, selection, muted text and borders use semantic code-stage colors. The actual style function has AA contrast assertions; code remains on the dark stage in both application appearances. |
| NEW-R7-2 / untrusted links | The code TextView restores its no-op link-click callback. Native tests click file, arbitrary scheme and HTTPS links in both Light and Dark and require that the test platform opens no URL. The original file-link click was observed opening a URL before the repair. |
| NEW-R7-3 / top bar | Four icon actions: Back/Pin, language options, Retranslate/Cancel, Copy. A language summary fills the remaining space; language/channel controls expand below. Selects have fixed outer width/height; language triggers are 224px and popups 256px. Native 720px embedded/standalone tests assert action boundaries and equal control centers. The independent window has a 720x480 minimum and an explicit titlebar. |
| NEW-R7-4 / error coupling | Core returns `LlmError::Unconfigured`; presentation downcasts the error. The local marker, substring matching and unreachable Finished revert branch are removed. Provider selection reverts from current settings on persistence failure. |
| NEW-R7-5 / syntax ownership and repaint cache | `text_highlighting` owns one lazily initialized SyntaxSet for the code stage, themed Markdown and the source Editor. The component syntect backend is disabled. The code highlighter uses one stable shared Arc; interned Scope prefix comparisons replace per-token string construction. Regressions cover one initialization across adapters, Arc identity, theme resets, unchanged repaint caching and source range/fold coverage. |
| NEW-R7-6 / language validation | Core validates source/target before writing. Invalid-language regressions assert no stored changes. |
| NEW-R7-7 / SQLite duplication | Application settings JSON reads and writes share helpers across loading, section updates, profile deletion and translation transactions. |
| NEW-R7-8 / constants and dependencies | Code-stage/syntax colors live in `vane_core::theme`; exact syntect/two-face versions live in workspace dependencies. The lockfile adds no packages. |
| NEW-R7-9 / stale language overwrite | Channel-only persistence preserves Settings languages and alternate target. The core regression verifies languages survive a channel change and rejected Model selection leaves the saved state unchanged. |

The syntax duplication is now resolved without changing dependency internals:
gpui-component's syntect feature is disabled, and its public TextViewDefaults
and Editor highlighter interfaces use the application's shared parser. Kit's
themed rich-text styles remain installed. When Theme::sync_base replaces those
defaults, the application reinstalls only its parser callback. Source Editor
highlighting, contiguous style coverage, string/comment context and brace folds
use that same syntax collection. Direct ropey access uses the exact version
already present in the lockfile; no new lockfile packages are added.

The dependency-feature check first failed with both application and component
syntax backends enabled, and now passes with the component backend disabled.
Native regressions exercise all three consumers and assert one initialization;
normal Markdown retains its highlighter after Light/Dark theme changes and a
direct Theme::sync_base call, and an unchanged repaint adds no parser calls.

Round-specific commands and red/green evidence are stored under ignored
`target/implementation-evidence/round8-*`. Cached artifacts initially mixed
Rust compiler versions; this round uses an independent build directory under
the workstation's public Cargo cache without deleting the existing cache.
Tooling checks are recorded as verification evidence, outside Standards.
No manual OS window/popup pixel comparison or live paid-provider test is claimed.

Final follow-up verification: `scripts/verify.ps1` passed formatting, workspace
all-target compilation, Clippy with warnings denied, and license checks. All 23
test executables passed, totaling 247 tests; the application passed all 117 tests
in 56.67s under the unchanged 60-second process deadline. Workspace doctests
also passed. Dependency-feature ownership and diff whitespace checks passed.
These tool results are verification evidence outside the Standards findings.
The final complete run supersedes the preliminary application run's wrapper
exit-boundary race. No Round-7 finding remains open in the supplied scope.

# PR #13 review repairs (#3, #4, #5)

## December 30 review at `1bf4c24`

The seven findings supplied against `main@69ebe967` are repaired as follows.
This scope includes the capture foundation where required by the findings.

| Axis / finding | Repair | Regression evidence |
| --- | --- | --- |
| Standards: shortcut conflict contrast | Conflict text and border use the current palette's `peach_ink`. Light contrast is 6.10:1; Dark is 10.78:1. | Actual helper-rendered text style is opaque and meets 4.5:1 under both live theme preferences. |
| Standards: primary theme duplication | Editor and Shell call the existing shared primary-button configuration. | Existing rendered primary-button tests cover both appearances and normal/hover/pressed states. |
| Standards: string-based OCR error classification | Native missing-language producers return `MissingOcrLanguages`; the result window preserves `anyhow::Error` and classifies by type before presentation. | Context wrappers preserve the type and bilingual help; generic string lookalikes are rejected. |
| Spec: default Enter behavior | Enter copies the screenshot; Ctrl+R recognizes. Existing persisted custom bindings remain intact. | Actual settings defaults regression; the original Enter binding failed before the repair. |
| Spec: stale image decode | Open/Paste allocate a request before acquisition. Clipboard and decode callbacks reject stale successes/errors before result replacement. | Controlled slow-A/fast-B completion through the real Shell boundary retains B and ignores A's error. |
| Spec: redaction inside a hollow rectangle | Rectangle hit testing covers its painted border rather than empty interior. | Core border/interior assertions and actual GPUI Redact drag preserve the rectangle, selected tool and undo history. The old dock-action test now selects the border. |
| Spec: secondary-screen menu ownership | Release coordinates clamp toward the selection interior; monitor gaps fall back to the largest selection intersection. | Negative-origin secondary edges, seam endpoints and cross-monitor drags in both directions select a monitor intersecting the selection. |

Validation on December 30, 2026 passed `scripts/verify.ps1`: formatting, locked
workspace/all-target checking, Clippy with warnings denied, the 559-package
active Windows license guard, 104 tests (43 application, 60 core, 1 license
guard; zero ignored), and doctests. Compilation and execution were separate,
with a 60-second limit per executable. All four native smokes passed on the same
application source: editor, Settings/capture, Windows OCR and result window.
The final documentation updates followed these checks without source changes.

Fresh independent focused Standards and Spec rechecks inspected the repair
against `1bf4c24` and closed all three Standards and four Spec findings, with
no new concrete findings in this scope. Their reports are retained at
`target/implementation-evidence/seven-findings-{standards,spec}-recheck.md`.
These are static repair reviews, not exhaustive whole-PR or manual acceptance.
The race regression drives successful decode receivers in B-before-A order;
stale/current error assertions call the production acceptance helper directly.
Monitor regressions cover edges and seams; the gap fallback was inspected
statically. Mixed-DPI hardware, third-party clipboard/save consumers, live IME,
missing-language configuration and other native acceptance gates below remain.

### Earlier review history

Baseline: `bdf781e290e1fd53f49100728c64344bf1a0ad8013a93a450f198d8cfb041f6f`
(2026-12-29). The external `review-fixes.md` receipt records the final commit,
tree, branch, worktree, exact commands and complete log paths. This document
describes implementation validation; independent rechecks belong to the coordinator.

| Axis / finding | Repair | Regression evidence |
| --- | --- | --- |
| Standards S1 | Settings publishes one live theme preference. Editor/result roots resolve their real window appearance, observe preference/appearance changes and use semantic surfaces, ink, borders and controls. Light retains Brilliant's oatmeal and pastel colors. | Real GPUI painted-root tests for Dark, Light and Follow System, subsequent changes, and the Settings persistence/publication test; native theme captures. |
| Standards S2 | Expected shortcut/directory failures retain typed codes/context until the UI formats the active catalog. OS details remain secondary. The native image filter uses the bilingual catalog. | Bare A, modifier-only, duplicate and OS-port conflicts, relative folders, both locale catalogs, actual SQLite reopening/lock rollback, and both image-filter labels/formats. |
| Standards S3 | One floating six-tool dock contains history, style disclosure and compact zoom/More menus. Styles are an explicitly requested, occluding popover. Entire menu buttons open their menus; unavailable Delete/Clear actions are disabled. | Native clicks on all six tools, selected style change, Undo/Redo, Delete/Clear, zoom/fit, popover disclosure and one-row bounds. |
| Standards S4 | Filled arrow painting consumes the same arrowhead vertices as hit testing. | Existing arrow selection/export and six-tool regression coverage. |
| Standards S5 | One CaptureWindows completion operation releases the session, sends CaptureEnded once and returns handles; callers retain their distinct removal loops. | Busy recognition gating, direct handoff followed by external close, repeated external completion and release assertions. |
| Spec S1 | Text keeps explicit wrap width and caches occupied height from cosmic-text's layout runs. Text/font/size/width changes invalidate the cache; selection, handles and text clicks use these bounds. Cache state is excluded from scene equality/history. | Actual A\nB second-line select/move/reopen/caret clicks; hit testing against lower exported ink after wrapping/enlargement, replacement and resizing. |
| Spec S2 | Empty/trailing logical lines contribute byte caret stops from the shaper's line metrics. Current caret geometry is synchronous while raster preview remains asynchronous. | A\n, A\n\n, blank paragraphs, Chinese/emoji UTF-16 and marked text; actual painted caret and EntityInputHandler bounds/point conversion. |

Behavioral repairs have recorded runtime red/green assertions. Earlier failed
test compilations and fixture setup mistakes are retained separately and are
not counted as runtime regression results.

Final validation uses Rust 1.101.0 and initialized MSVC, a distinct Cargo target
and intermediate cache, and `scripts/verify.ps1` (separate compilation; 60 seconds
per test executable). Complete logs are in `target/implementation-evidence`.
Final `scripts/verify.ps1` passed format, all-target checking, Clippy with warnings
denied, the 559-package active Windows license guard, all 72 tests (49 core,
22 application, 1 license guard), and doctests, including a fresh final rerun
after the result smoke's foreground setup was corrected. The separate native
build and editor, Settings/capture, Windows OCR and result-window smokes passed.
Editor/result screenshots verify Light, Dark and actual-System-Light surfaces.
Native OCR returned `VANE 123`; result copy and mode rerun passed. The initial
Settings run missed its existing 3-second capture deadline; unchanged-binary
retries passed, and the initial failure is retained as a timing limitation.

Manual acceptance remains necessary for mixed-DPI <=2px alignment, live IMM32
candidate positioning across monitors and IMEs, missing-language configuration,
third-party window buffers/clipboard formats/save dialogs, real OS hotkey
reservations and toggling Windows appearance while windows remain open. Automated
Follow System rendering uses the actual appearance available to each test/native
window; it does not fabricate a per-window system preference or change OS settings.

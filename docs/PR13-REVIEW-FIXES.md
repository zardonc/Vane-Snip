# PR #13 review repairs (#3, #4, #5)

## Complete review follow-up to `9bdb083`

The complete review identified three additional capture defects and two
Standards items. Native overlay close bypassed capture completion, silent
fullscreen Save displayed the action capsule while its worker was pending,
and successful window acquisition changed export pixels without updating the
preview. Copy/Save still displayed text, and the recognition integration guide
still documented the removed boolean callback.

Native close and explicit cancellation now share capture completion, mouse
release and peer-window cleanup. Completion releases the snapshot and emits
`CaptureEnded` exactly once. Silent fullscreen Copy/Save suppress the menu
throughout feedback and output; ordinary region actions remain available.
An acquired window image is drawn at its physical bounds above the frozen
desktop, clipped by each monitor overlay. A weak buffer identity caches the
converted preview without retaining the source pixels; replacing the frame
invalidates it, and starting a new region restores the frozen desktop.

Copy/Save use icons with localized tooltips and accessibility names. The Save
icon is selected from the existing asset catalog and bundled alongside the
default component assets. The integration guide now forwards `RecognitionMode`
and the original request directly.

Three permanent GPUI regressions were added before the repair and failed on
the original code: native close retained the active session, pending silent
Save showed its menu, and the displayed selection had no acquired-window
preview. The final tests also cover peer-window close, exactly-once completion,
Copy/Menu preference boundaries, new-region fallback, distinct preview/export
color channels, cache reuse and replacement. The pinned-mode recognition
regression now performs an actual QR-to-Text transition before delivering the
other window's export.

The native capture smoke sends a real Windows `WM_CLOSE`, verifies all capture
overlays close and Settings becomes visible, then requests another capture.
Final verification uses the committed repair source: formatting, locked
workspace/all-target checks, Clippy with warnings denied, SPDX guard, complete
serial tests and doctests, followed by editor/capture/OCR/result-window native
smokes. Exact commands and results are recorded in the PR description and the
ignored `target/implementation-evidence/pr13-followup-repair` directory.

Mixed-DPI/multi-monitor and live IME behavior, real third-party occlusion and
fallback, external clipboard/save/browser consumers, missing OCR language
installations, actual OS hotkey conflicts and dynamic OS theme changes retain
their manual acceptance boundaries. Native `WM_CLOSE` validates the lifecycle;
a manual Alt+F4 key sequence is a separate input-path check.

## Editor acquisition follow-up to the review at `8950a8c`

The later review closed shortcut compatibility but identified an earlier
acquisition boundary still missing identity: editor rendering began before
the hook assigned its request. Its controlled probe reproduced newer source
200 being replaced by older editor source 255.

Editor Recognize now reserves identity at export start, before asynchronous
rendering. The completion checks it before handling pixels, render/receiver
errors or hook availability, and the awaited hook error checks it again.
The hook carries the original request into `recognize_input` instead of
allocating a new one. Stale completion releases the editor's busy state and
discards the result. Recognition needs no native owner handle; Copy/Save still
resolve their actual owner and do not advance recognition identity.

Five permanent GPUI regressions use the real raster renderer and a test-only
delivery gate: newer input retains its source, close does not reopen a result,
mode rerun invalidates an export, stale errors are ignored, and a current
export still submits. The supplied failing probe remains in
`target/review-pr13-8950a8c`; the first permanent-test attempt stopped at an
unavailable simulated native handle, before reaching the race, and is retained
as fixture failure rather than red regression evidence.

Final validation on December 30, 2026 passed formatting, locked workspace and
all-target checking, Clippy with warnings denied, the 559-package Windows SPDX
guard, 116 tests (54 application, 61 core, 1 license guard; zero failed or
ignored), and doctests. Compilation and serial execution were separate, with
a 60-second limit per executable. All four native smokes passed: editor,
Settings/capture, Windows OCR and independent result window. Logs are retained
in `target/implementation-evidence`. Verification preceded the commit on the
same application/test sources; final documentation-only updates followed.
Raw revision logs therefore name the preceding HEAD `8950a8c`.

A fresh independent static recheck closed the remaining editor acquisition P2
and confirmed the shortcut compatibility repair remains closed. No new
production defect was confirmed in this focused repair. The reviewer inspected
the current dirty source and all editor Recognize entry points, original-request
propagation, stale success/error guards, close/rerun and Copy/Save consumers;
runtime verification belongs to the parent. Its report is retained as
`target/implementation-evidence/editor-acquisition-independent-recheck.md`.

Coverage limits: the mode regression tests rerun invalidation, not a Text-to-QR
transition; the current export asserts pixels, not allocation counts; stale
delivery error is injected after a real successful render. Receiver closure
and delayed hook errors were inspected statically. Obsolete renderer work may
finish, but its delivery is discarded. The hardware and interactive acceptance
gates below remain outstanding; this is not exhaustive whole-PR acceptance.

## Follow-up to the review at `b67037a`

The later independent review closed six of the original seven findings and
reopened the decode race for cross-entry inputs. It also identified an upgrade
conflict between new defaults and existing explicit bindings. The earlier
focused rechecks below did not cover those two sequences.

| Finding | Repair | Regression evidence |
| --- | --- | --- |
| Cross-entry decode race | Recognition owns global input identity. Shell reserves it before acquisition and preserves it when submitting pixels; capture/editor submission, result close and mode rerun invalidate older inputs. Window-open callbacks and queued replacements also check identity. | Real Shell receiver completion after newer submission retains B; obsolete decode errors are ignored. Acquisition begun after B is invalidated by actual close and mode-action callbacks. Window creation tests cover supersession and multiple queued replacements. |
| Defaults shadow saved keys | Effective binding lookup preserves explicit custom/disabled bindings and suppresses a fallback occupied by an explicit key in the same global/local scope. Saved settings are not rewritten. | Real SQLite close/reopen with Cancel/Edit=Enter and Recognize disabled, and Copy=Ctrl+R, gives exactly one matching local action in overlay dispatch order. Clearing the explicit binding releases the fallback; global keys do not suppress local defaults. |

Both reported sequences failed permanent regressions on `b67037a` before the
repair. Raw failures are retained as `cross-entry-red.stdout.log` and
`compatibility-red.log` in `target/implementation-evidence`.

Final follow-up validation passed on December 30, 2026: `scripts/verify.ps1`
completed formatting, locked workspace/all-target checking, Clippy with warnings
denied, the 559-package SPDX guard, 111 tests (49 application, 61 core, 1 license
guard; zero ignored), and doctests. All four native smokes passed on the same
source: editor, Settings/capture, Windows OCR and independent result window.
Documentation-only updates followed those checks. Commands, complete logs and
parent source review are retained in `target/implementation-evidence`.

Two fresh focused independent recheck attempts failed before producing any
review because the inherited provider returned `429 Too Many Requests` and
exhausted retries. They are incomplete, not approval. Parent-run regressions,
full checks, native smokes and caller inspection provide the current validation;
independent post-fix confirmation remains outstanding. Hardware and interactive
acceptance gates below also remain outstanding.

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

## Acquisition and cross-window races after c9caf3c

The review against `main@69ebe96..c9caf3c` identified two recognition races.
New image acquisition advanced the global sequence but left the reusable result
window's OCR request active until decoding completed. An old success or error
could therefore fill that window while the new image decoded, including when
decoding ultimately failed. Separately, closing or rerunning pinned A advanced
the same global sequence and discarded an editor export destined for reusable B.

Acquisition now records its target window and immediately cancels that window's
OCR request, clears its output/error state, and retains its source for mode
reruns. Every worker delivery carries both the input identity and OCR request
identity; both must match the receiving window. Closing or changing modes only
invalidates acquisition targeting that window. Pinned windows keep their own
recognition and source. The shared sequence still rejects superseded acquisition
and export delivery, including close/rerun of the actual target window.

All four reported Standards items were addressed: the six tool controls display
icons with localized name/shortcut tooltips; one tool table owns icons, labels
and shortcuts; editor recognition uses `RecognitionMode` throughout the hook;
and recognition-menu/toolbar builders were extracted from `render`.

Seven GPUI regressions exercise immediate cancellation with retained source,
stale success/error delivery, per-window input identity, preservation of pinned
recognition, and pinned close/mode change during another window's real raster
export. The original five symptom checks failed twice before the repair, each
run taking about one second. Cancelling at acquisition made only the three OCR
checks pass; restricting invalidation made the two export checks pass. The added
input-identity check failed without that guard and passed after it was added.
The final focused run passed all seven in 1.45 seconds. The export checks drive
the real raster worker and deliver C only after acting on pinned A: B changes
from pixel value 200 to C's 255. The OCR checks control delivery at the real
result acceptance boundary instead of relying on OCR/decode timing.

On the final application/test source, formatting, locked workspace/all-target
checks, Clippy with warnings denied, the 559-package Windows SPDX guard, all
123 tests (61 application, 61 core, one license guard; zero failed/ignored), and
doctests passed. Compilation and serial execution were separate with a
60-second limit per executable. The initial full check caught an unused menu
import introduced by extraction; it was removed before the successful rerun.
Native editor, capture, Windows OCR, and result-window smokes all passed; OCR
returned `VANE 123`, and result copy/mode rerun succeeded. Native artifacts were
written to an isolated working directory to preserve earlier smoke evidence.

The final source is based on `c9caf3c`; verification preceded the commit and
this documentation-only addition. Repro commands and raw red/probe/green logs
are retained under ignored `target/implementation-evidence/pr13-*`. No temporary
debug logging was added. These deterministic Windows GPUI regressions establish
the races and their fixes; manual clicking with a large clipboard image and a
real in-flight Windows OCR task was not performed. Earlier whole-PR/manual
acceptance boundaries remain unchanged. This follow-up does not merge the PR
or close its linked issues.

## Pinning during export and cancelling file selection after 33af442

Two additional acquisition regressions were confirmed with three permanent
GPUI tests before changing production behavior. Both real editor raster-export
tests gate delivery until after clicking Pin on the old result, then close it
or switch QR to Text. The original implementation lost the exported image in
both cases. The actual Shell Open-button test supplies a cancelled chooser and
checks retained text, pending OCR and request identity; the old implementation
cleared the text before a file was selected.

Pinning now detaches the result's acquisition ownership without advancing the
global input identity. Closing or changing that pinned result cannot discard
the pending export, whose image is routed to another unpinned or new result.
File opening reserves input identity only after a path is selected, immediately
before decoding. Chooser cancellation and chooser errors preserve recognition.

The same three regressions passed after repair. Existing pin-before-export,
target-close/rerun and stale OCR delivery regressions remain in the full suite.
Logs and exact-revision validation evidence are retained in ignored
`target/implementation-evidence/pr13-pin-input-repair`. These tests drive GPUI
handlers with controlled worker delivery and chooser responses; they do not
claim manual large-image or live-dialog race reproduction. The overlay render
extraction suggestion remains nonblocking maintenance work.

## Unpinning during export after 678fe8e

Two further regressions drive export → Pin → Unpin → close or QR-to-Text rerun.
They failed before the repair: delayed export reopened the closed result or
replaced the newer mode's source with the exported raster. A third regression
confirms Pin → Unpin alone still permits delivery. Two multi-window regressions
confirm unpinning, closing or rerunning an older result cannot discard export
to a newer unpinned result.

Acquisition, pin-state changes and delayed delivery now share one selector for
the newest live unpinned result. Pin and Unpin update input ownership without
advancing the request; close and rerun can then supersede an export targeting
the window that became reusable again. The selector uses the updated pin state
directly while a pin callback mutably borrows its result entity. The file chooser
also shares its native path between production and test builds; the controlled
test response returns before native selection.

Evidence and final validation are retained under ignored
`target/implementation-evidence/pr13-unpin-input-repair`. New races are verified
through actual GPUI controls and gated editor worker delivery, not manual native
large-image timing. The existing overlay render extraction remains a nonblocking
maintenance suggestion.

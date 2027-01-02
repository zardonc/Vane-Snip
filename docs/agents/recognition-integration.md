# Recognition and translation integration

For an already-acquired raster, call `crate::recognition::recognize(raster, mode, background, locale, cx)` and
await its `gpui::Task<anyhow::Result<()>>`. `mode` is
`vane_core::recognition::RecognitionMode::{Text, Qr, Auto, Preset, Custom}`. `raster` is
`vane_core::ports::Raster` at original physical resolution. Editor callers must
provide the irreversibly sanitized output, not an unsanitized source image.

Set `RecognitionDataDirectory` and `translation::TranslationDirectory` to the
application data directory before opening these workspaces. Database handles for
that canonical directory share one synchronized connection and application
snapshot. `SettingsService` owns section updates; transactions preserve edits
from other windows, and SQLite data-version changes invalidate externally
modified snapshots. Pixels and recognition results never enter this store.

`Text` is Windows offline OCR; `Qr` is local dual-channel decoding. `Auto` tries
QR first, then the recognition model, falling back to offline OCR only when no
model is configured. `Preset` and `Custom` are explicit AI requests. Question
and custom modes use slot three (which follows slot two when unset); questions
are entered in the result window and remain transient. Selecting a temporary
model deliberately bypasses the QR shortcut without changing saved routes.
`RecognitionOutput.produced_by_model` records provenance independently of its
actual request `mode`. Local model badges and remote upload badges are distinct.

Slot one selects Google, Microsoft, DeepL Free/Pro, or a saved model profile.
Its channel and model binding are committed together. Text and OCR translation
use slot one; direct image translation uses visual slot two and its saved image
encoding limits. Both visual paths upload a bounded white-matted JPEG.
`ScreenshotTranslation::run_with` owns the shared OCR/translation workflow:
source text is emitted before provider resolution, and cancellation and native
OCR errors retain their types. Retranslating a visual result retains its image.

Core `SecretStore` is the credential port. Windows DPAPI, capability filesystem
checks and the separate DeepL namespace are composed in the application layer.
`ModelService` and the core translation policies do not depend on Windows APIs.

The result registry initializes lazily. It refreshes the newest unpinned result
window; pinned windows retain their own image until close. A queued startup
request retains only the latest replacement. Window creation failures return
an error and drop queued images. The main image hub displays input failures;
capture handoff releases frozen overlays and logs a failed native window open.
`recognition::begin_input` reserves a global input request after Shell selects
a file, immediately before decoding, or before reading the clipboard. Cancelling
the chooser preserves existing results and in-flight recognition. Shell checks that identity before
displaying acquisition errors and submits pixels using `recognize_input` with
the original identity. It must not call `recognize` after delayed acquisition,
which would give obsolete pixels a new request number.
The public `recognize` entry reserves a new identity for already-acquired inputs.
Editor recognition reserves identity when export starts, before asynchronous
sanitized rendering. Its completion checks identity for both pixels and errors;
the hook receives the original request and calls `recognize_input` with it.
Copy/Save exports do not advance recognition identity.
Result close and mode rerun invalidate only acquisition targeting that result.
Pinning detaches its pending acquisition target without advancing the input
identity, even when export started before pinning. Delivery reuses another
unpinned result or opens a new window. Pin changes recompute the target using
the same newest-unpinned-window rule as acquisition and delivery. If unpinning
makes a window the target again, its close or mode rerun invalidates the pending
input. Unpinning an older window cannot take ownership from a newer unpinned
window. Pin changes alone preserve the input identity. Clipboard,
decode and asynchronous window-open completions reject obsolete identities;
the startup queue retains only the newest current replacement.
Recognition failures are displayed in the result window. Mode changes cancel
the previous request and rerun against the same image.

Keep `anyhow::Error` intact until displaying recognition failures. Identify
`windows_ocr::MissingOcrLanguages` by type, including through context wrappers,
to select the localized language-pack help before formatting other errors.

For the editor's `RecognitionHook` adapter, accept the request as the first
argument and accept `RecognitionMode` directly, then invoke `recognize_input`
with that original request and mode. Register the callback once
after `gpui_kit::init`. The editor worker owns the callback's global type.

The integrated Shell calls issue #3's
`settings_center::render_with_actions(view, window, cx, actions)` with the
`open-translation` and Open/Paste action elements. The Settings center appends its pin action within the shared
four-action header limit and retains its capture capsule and settings pages.
`ShellServices.settings: SettingsService` owns the settings database; the region
`request_capture` entry point and all fullscreen/window/tray events are retained.
Capture Text/QR actions read `session.crop()`, including an acquired window
buffer, release the capture and send `CaptureEnded` while handing the image to an
independent result. Both recognition modes wait while capture acquisition/output is
busy. The editor callback remains issue #4's integration responsibility.

`vane_core::recognition::OcrManager` owns a single in-memory source. Its tickets
hold weak cache references and cancellation tokens. `close` clears the cache
and cancels current work. Already executing CPU preprocessing may finish its
bounded operation; checks discard its output. Native OCR explicitly cancels
the WinRT operation on cancellation. No image or result history is written.

The native adapter uses installed Windows OCR languages, preferring the user
profile and falling back to an installed language. No bundled models are used.
QR decoding scans normal and inverted grayscale channels, keeps all spatially
distinct results, and exposes browser opening only for validated HTTP(S) URLs.
Decoded text and OCR output are untrusted text; no automatic URI execution.

Run `scripts/verify.ps1` with the documented MSVC environment. Native OCR smoke:
`cargo run --locked -p vane-snip -- --recognition-smoke <known-VANE-123-image>`.
The smoke reads the supplied image in memory, reports installed languages and
requires actual `VANE` and `123` text from Windows.Media.Ocr. An unavailable
language pack is a native acceptance gap, not a successful mock OCR result.

`--recognition-window-smoke <known-image>` additionally opens a real independent
window, verifies native OCR, performs a text clipboard round trip, reruns QR
mode on the same source and releases the result. Test-only GPUI windows wait
for the external Tokio executor before observing results because GPUI's
deterministic scheduler rejects cross-thread wakeups. Production stays fully
asynchronous; core race tests run the real asynchronous dispatcher boundary.

Manual acceptance: open/paste a local text or QR image; switch modes without
recapturing; copy result; explicitly open a safe web link; pin two independent
results; close a busy result; verify the missing-language help on a system
without OCR packs. Verify native theme, resize and bilingual controls visually.

Implementation verification on Windows: project format/check/Clippy/license
guard, all workspace tests and doctests pass. Real Windows.Media.Ocr enumerated
ten installed languages and extracted the known `VANE 123` fixture (82 ms in
the last standalone run). Real native result-window smoke passed OCR,
clipboard text round-trip and mode rerun. GPUI tests cover primary capture
handoff, result reuse, pin click, independent cache close and mode actions.
Missing-language hardware, image clipboard formats from third-party apps,
manual browser clicks and full visual acceptance remain manual gates.

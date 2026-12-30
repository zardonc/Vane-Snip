# Offline recognition entry point (issue #5)

Call `crate::recognition::recognize(raster, mode, background, locale, cx)` and
await its `gpui::Task<anyhow::Result<()>>`. `mode` is
`vane_core::recognition::RecognitionMode::{Text, Qr}`. `raster` is
`vane_core::ports::Raster` at original physical resolution. Editor callers must
provide the irreversibly sanitized output, not an unsanitized source image.

The result registry initializes lazily. It refreshes the newest unpinned result
window; pinned windows retain their own image until close. A queued startup
request retains only the latest replacement. Window creation failures return
an error and drop queued images. The main image hub displays input failures;
capture handoff releases frozen overlays and logs a failed native window open.
Recognition failures are displayed in the result window. Mode changes cancel
the previous request and rerun against the same image.

For the editor's `RecognitionHook` boolean adapter, map `false` to `Text` and
`true` to `Qr`, then invoke the same entry point. Register the callback once
after `gpui_kit::init`. The editor worker owns the callback's global type.

Issue #3's `settings_center::render_with_actions(view, window, cx, actions)`
accepts the main-window Open/Paste action elements; use it when integrating the
settings center. Keep `ShellServices.settings: SettingsService` and the region
`request_capture` entry point from that worker. The current standalone Shell
adds image actions beside the capture entry point.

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

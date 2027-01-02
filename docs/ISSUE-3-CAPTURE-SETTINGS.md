# Capture and Settings integration (#3)

The settings center uses GPUI Kit `Settings` pages with a fixed 220px navigation
rail, one green capture capsule and one header. Its capture capsule dropdown
starts region, fullscreen or window capture. General controls persist language
and theme through the existing preferences facade. Capture and shortcut
settings use `application_settings`; schema 4 also includes model profiles and
task routes, retaining schema-1 preferences and schema-2 application settings.
Application settings now contain translation, recognition and image-upload
preferences. No screenshot bytes or recognition history enter SQLite.

## Public hooks

- `CaptureService::fullscreen` selects the cursor monitor or complete virtual
  desktop in physical coordinates. The trigger snapshots the cursor before the
  asynchronous desktop freeze. Both routes retain the existing quick menu.
- `CaptureService::hover` consumes native top-to-bottom Z-order candidates and
  rejects invisible, minimized, cloaked and excluded windows. The native adapter
  uses DWM extended frame bounds and excludes this process, desktop hosts and
  shell/taskbar windows.
- `CaptureService::window` accepts `WindowAcquirer` and returns original-size
  pixels and acquisition provenance. The native adapter renders the entire
  window with `PrintWindow(PW_RENDERFULLCONTENT)` and trims its invisible outer
  margins to the DWM frame. A 350ms timeout and one-helper limit keep a hung
  foreign application off the UI thread. Failed, dimensionally invalid,
  transparent or fully black buffers fall back to the frozen desktop crop.
  A legitimate entirely black window can also take this conservative fallback.
- `CaptureSession::select_window_frame` installs window pixels for the same
  `crop()` used by Copy/Save/Edit/Recognize. A new region returns to the frozen
  desktop; completion drops both buffers. Window selection adjustments stay
  within the acquired pixel buffer, even if its bounds extend beyond the desktop.
  The complete window selection stays fixed; a resized subset can move within it.
- `SettingsService` owns the settings facade. Handles to `SettingsDatabase` for
  one canonical directory share a synchronized connection and cached snapshot;
  section updates are atomic and external SQLite commits invalidate the cache.
  Construct it with
  `SettingsService::new(database)?`, then pass `settings` in `ShellServices`.
  `HotkeyRegistry` owns the native registration port. A replacement registers
  before persistence and releases the old key only after success; persistence
  or OS conflicts retain the original binding. Local shortcuts stay separate
  from the global registration layer.
- `Shell::request_capture` remains the region entry point. `DesktopEvent` adds
  `Fullscreen`, `WindowCapture`, `CaptureRecognize`, `TranslateCapture`,
  `CaptureEnded`, and `Notice(String)` alongside Capture/Open/Quit.
  `CaptureEnded` restores Settings only if this capture hid a previously visible,
  unpinned Settings window.
- `overlay::launch_with_options` takes `CaptureOptions { mode, auto_recognize,
  cursor, preferences, events, translate }`. `auto_recognize` starts the saved
  recognition default; `translate` starts screenshot translation after selection.
  Window-buffer captures still feed `session.crop()`;
  the editor and recognition workers should preserve their own action branches.
- `settings_center::render_with_actions` accepts extra header elements for the
  Shell's `open-translation` action and the recognition worker's Open/Paste entry
  points. The pin action is appended; the shared header enforces the four-action
  limit. Pass an empty action vector when no additional input actions are needed.

Fullscreen shows a 250ms selection border before quick actions or silent
output. Silent copy writes the Windows image clipboard. Silent save writes a
uniquely named PNG to the configured absolute folder (default:
`%USERPROFILE%/Pictures/Vane-Snip`) without an output dialog. Both request a tray
balloon; Windows notification policy can suppress its display.

## Validation and manual acceptance

Public behavior tests cover both fullscreen ranges, negative monitor origins
and transparent desktop gaps; window eligibility and direct/failed/blank
acquisition; captured-window menu pixels and release; key recording validity,
same-layer conflicts, OS-port conflicts, clear/default recovery, real SQLite
reopening and schema-1 migration. A real competing SQLite write lock verifies
that persistence failure retains the live old key and removes the replacement.
A GPUI test clicks Dark in Settings and reads the resulting persisted choice
through a reopened configuration facade.

The native startup smoke opens the real GPUI Settings window, tray, and capture
overlay. This does not validate mixed-DPI alignment or third-party buffers.

Manual checks still required:

1. On two monitors with different DPI and negative origins, trigger fullscreen
   while the cursor is on each monitor, then choose merged scope. Confirm pixel
   bounds, border duration, menu placement, silent clipboard/save and tray notice.
2. Hover overlapping third-party applications, including minimized windows and
   a window on another virtual desktop. Confirm Z-order and exact DWM outlines.
   Click an exposed part of a partially obscured window and verify its exported
   buffer has no occluder. Check unsupported/black-buffer fallback separately.
3. Trigger capture from visible/hidden/pinned Settings and finish/cancel it.
   Confirm the visible unpinned window restores and tray-origin capture does not
   open a previously hidden window.
4. Record PrintScreen, F1–F12 and Ctrl/Alt/Win combinations, then clear/restore.
   Exercise Windows/third-party occupied bindings, inspect the red detail and
   confirm the old shortcut still triggers. Reopen the application and repeat.

Primary API sources consulted: GPUI Kit's Settings documentation and its
installed 1.2.0 source, `tauri-apps/global-hotkey` 0.11.0 documentation and source,
and Microsoft's Win32 Rust bindings for DWM attributes, PrintWindow and hotkeys.
The receipt outside the checkout contains exact logs, revisions and check states.

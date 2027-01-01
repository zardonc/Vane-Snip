# Capture slice acceptance (#2)

Start `cargo run --locked -p vane-snip`. Closing the main window hides it;
the tray keeps the process alive. Use its localized Capture / Open / Quit
menu, or `Ctrl + Shift + A` to begin capture. A shortcut registration conflict
appears in the main window; the tray and Capture button remain usable.

If an existing writable `portable` directory sits beside the executable,
settings use that directory. Otherwise they use `%LOCALAPPDATA%/Vane-Snip`.
The versioned `settings.sqlite3` contains only preferences. Theme and language
choices survive restart. A named mutex prevents concurrent app instances;
starting again restores the existing main window.

The desktop is frozen before overlays are created. Each physical monitor gets
one borderless, topmost GPUI window. Selection, movement and eight resize
handles operate in physical desktop coordinates; displays may have negative
origins. The magnifier samples the frozen physical pixels and is shown outside
the selection only when an unobstructed location fits. The single capsule menu
contains Recognize, Annotate, Copy, Save and ×. Recognition and annotation are
explicit placeholders for later tickets. If a full-screen selection leaves no
room outside it, the menu uses an inset edge position; exported pixels still
come exclusively from the frozen snapshot.

Enter, double-clicking a selection and Copy publish both an alpha-aware DIBV5
and a 24-bit legacy DIB. The default recognition shortcut is Ctrl+R; custom
persisted shortcut bindings remain unchanged. Explicit bindings take precedence
over fallback defaults within the same global/local scope: a new default that
collides with a saved binding is inactive until the saved key is cleared or
changed. Save offers PNG / JPEG / WebP. PNG and WebP preserve
RGBA; JPEG composites transparent pixels against white. Saving first writes
a temporary encoded file beside the selected destination, then replaces it
atomically. Escape, right-click and × cancel; successful copy/save also close
every overlay and release the full-screen buffers. No screenshot history is
created automatically.

Automated checks cover directory fallback, SQLite persistence and forward
schema rejection, reverse drag, all eight handles, cross-monitor negative
coordinates, crop boundaries, menu routing, cancellation and snapshot release,
codec round trips, DIB layouts, and GPUI input/action routing. The native
`--smoke-test` uses an isolated settings directory, opens actual monitor
overlays and cancels them. It does not alter the clipboard or save the desktop.

Manual acceptance still requires two real displays with different scaling:

1. Use 100% and 150% scaling and place the secondary display left of the primary.
   Drag across their boundary in both directions. Check dimensions, sampled
   colors, all eight handles and absence of flashing or pixel offsets.
2. Copy using the menu, Enter and double-click; paste into a modern image editor
   and a traditional bitmap consumer. Check the original physical resolution.
3. Save each format, test overwriting an existing file, cancel the file dialog,
   and retry. Check that menu/selection pixels are not baked into the output.
4. Repeat capture/cancel and copy/save sessions. Confirm no screenshot files
   appear in the data directory and full-screen memory is reclaimed.
5. Verify tray actions, close-to-tray, second-instance restoration, language and
   theme choices, and an occupied global shortcut on a real Windows desktop.

The current native smoke ran on one physical monitor. Mixed-DPI hardware,
real clipboard consumers and interactive file-dialog acceptance are separate
from the automated evidence and are not claimed as passed.

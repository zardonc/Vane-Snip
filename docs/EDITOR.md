# Independent image editor

The screenshot menu's Edit action crops the selected original pixels, closes all
capture overlays and releases their frozen desktop frames, then opens the editor.
An unpinned editor receives the next image and a fresh undo history. Pin keeps the
current document in a native topmost window; the next image opens another editor.
Closing a window releases its source raster, scene and preview. Images are never
automatically saved. Tool styles are remembered across editor windows during the
application session.

The 52 logical pixel themed header contains exactly four controls: Pin, Copy,
Save and the green Sanitize and recognize dropdown. The annotation-ignore option
is inside that menu, alongside local OCR/QR, Auto, AI presets, custom prompts
and screenshot translation. It has no additional header toggle. The centered image sits on an oatmeal diamond
grid, above the floating six-tool dock, contextual styles and history/zoom controls.
Both Chinese and English strings live in the core catalogs.

## Editing

Choose Rectangle (R), Arrow (A), Pen (P), Highlighter (H), Text (T) or Redact (M)
and draw on the image. Click an existing object to select it, drag to move it, or
drag its corner handles to resize; arrows expose endpoint handles. Contextual
controls change color, width, opacity, font, font size, mosaic blocks or blur radius.
Delete removes the selection, and Clear removes the scene. Ctrl+Z undoes and
Ctrl+Shift+Z / Ctrl+Y redoes complete drawing, movement, resize, style, deletion
and clear transactions using GPUI Kit UndoHistory.

Text starts with a click and can be edited again with a double-click. Escape
finishes the edit. Text input implements GPUI EntityInputHandler, UTF-16 range
conversion, marked text replacement, selection, cursor movement, clipboard and
caret bounds. GPUI's Windows backend provides IMM32 candidate positioning.
Single-letter tool shortcuts are suppressed while text is being edited, including
composition; all editor shortcuts use the local ImageEditor/TextEditing KeyContext.
System font discovery and cosmic-text shaping provide multilingual fallback and
color emoji in the same raster used for preview and export.

Arrow keys visit grapheme boundaries in visual order, including positions inside
ligatures. Shift navigation and mouse dragging retain the selected logical
fragments across mixed left-to-right/right-to-left runs. Highlighting, text copy,
typing, paste and deletion consume those same fragments. The Windows input API
accepts a single UTF-16 range, so the adapter projects the selection's enclosing
range and preserves its fragments when Windows echoes that range back for input
or composition; an explicit different range starts a new logical selection.

## Public integration boundaries

- `editor::launch(Raster, Rc<Background>, Locale, &mut App)` returns a GPUI task.
  It coalesces simultaneous launches, reuses the unpinned editor and creates a new
  editor when all existing editors are pinned. The caller must detach or await it.
- `editor::RecognitionHook` registers a callback receiving the original request
  identity, sanitized raster, `RecognitionMode`, background service and locale. The
  editor reserves that identity before asynchronous export; the application passes
  it to `recognition::recognize_input` with `RecognitionMode::Auto`, `Text`, `Qr`,
  `Preset(...)`, or `Custom(...)`. Calling `recognition::recognize` after export would assign
  a fresh identity to an obsolete result.
  Recognition is owned by issue #5. The editor's dropdown chooses mode and a visible
  toggle beneath the floating dock may ignore visible annotations; redaction
  (mosaic and blur) remains baked into the raster in either case.
- `vane_core::editor::{EditorScene, RasterExport, EditorLifecycle, TextBuffer}`
  are the scene/export/lifecycle/native-text behavior boundaries.
- `preview::render_image` converts straight RGBA to GPUI RenderImage's BGRA byte
  contract for both editor and capture previews. It leaves source, clipboard and
  encoded output semantics unchanged. The input canvas is explicitly anchored to
  the displayed image's origin, so pointer and IME bounds use the same transform.

All scene geometry uses original physical image pixels. Zoom maps logical window
coordinates to this geometry once. Background preview work is coalesced and stale
revisions cannot replace newer frames. Copy, Save and recognition share the
original-size ordered `image` + `tiny-skia` + `cosmic-text` exporter. It correctly
premultiplies source colors and demultiplies output. Highlighter strokes render
opaque on an isolated temporary layer and composite opacity once. Mosaic and
blur replace output pixels, including when visible annotations are omitted.
PNG, JPEG and WebP encoders operate on the original-size raster.

## Verification and manual acceptance

Run `scripts/verify.ps1` with the documented MSVC/Cargo setup. The core editor
tests cover vector pixels, layer order, smooth-pen hits, non-darkening highlighter
self-intersections, mosaic, blur, dimensions/alpha, system fonts/emoji, composition
and reuse/pin/close. Application tests exercise UndoHistory operations for all six
tools, keyboard suppression, text clicks and the display conversion boundary.

The opt-in `--editor-smoke-test` uses synthetic images and writes only ignored
evidence under `target/implementation-evidence`. It checks concurrent reuse,
topmost pinning before and after another window opens, remembered styles, all six
tool exports, actual native editor/capture pixels, original-size output and release
of source memory after closing. It explicitly keeps the process alive until all
post-close assertions finish. Native screenshots establish the tested machine's
painted layout; they do not replace the following manual acceptance:

1. Use the actual screenshot menu's Edit button and confirm overlays disappear
   immediately. Select/move/resize every tool, change styles, Delete/Clear, and
   undo/redo several consecutive operations.
2. Use a Chinese Windows IME, including replacement of preedit text, commit,
   cancellation, emoji and multiline input. Verify candidates track the caret
   after moving/resizing/zooming the annotation and moving the window between monitors.
3. Compare preview and exported edges on 100%, 125%, 150% and mixed-DPI monitors;
   measure the acceptance limit of at most 2 physical pixels. Automated geometry
   and native color checks alone do not establish that full hardware matrix.
4. Use actual clipboard paste and save dialogs for PNG/JPEG/WebP; inspect the
   original dimensions and baked mosaic/blur. Run real Text and QR recognition
   after redaction, then repeat with Ignore visible annotations enabled.
5. Pin, take another capture, unpin/close and repeat; confirm the pinned image is
   unchanged and remains topmost and no capture history appears on disk.

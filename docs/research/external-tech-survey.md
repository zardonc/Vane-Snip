# External Technology & Crate Survey for Vane-Snip

> **Verification Date:** 2026-12-28  
> **Methodology:** Every version, license, feature flag, platform backend, and protocol identifier in this report was verified directly against primary sources (crates.io registry API metadata, official GitHub repositories, `Cargo.toml` manifests, `LICENSE` files, platform source modules, and official Model Context Protocol specification schemas/changelogs). No secondary blog posts or unverified claims are treated as fact; any caveats or platform edge cases requiring prototype validation are explicitly flagged.

---

## Table of Contents

1. [GPUI & "GPUI Kit" Verification](#1-gpui--gpui-kit-verification)
   - [1.1 Project Disambiguation: `gpui`, `gpui-kit`, `gpui-component`, `gpui-base`, and `gpui-fast`](#11-project-disambiguation-gpui-gpui-kit-gpui-component-gpui-base-and-gpui-fast)
   - [1.2 Core `gpui`: License, Crates.io Status, Platform Maturity & Primitives](#12-core-gpui-license-cratesio-status-platform-maturity--primitives)
   - [1.3 `gpui-kit` & `gpui-component`: License, Maturity, Windows Compatibility & Component Catalog](#13-gpui-kit--gpui-component-license-maturity-windows-compatibility--component-catalog)
2. [Model Context Protocol ("MCP 2.0") & Official Rust MCP SDK](#2-model-context-protocol-mcp-20--official-rust-mcp-sdk)
   - [2.1 Official MCP Specification Versions & Disambiguating "MCP 2.0"](#21-official-mcp-specification-versions--disambiguating-mcp-20)
   - [2.2 Official Rust MCP SDK (`rmcp`): Version, License, Transports & GUI Coexistence](#22-official-rust-mcp-sdk-rmcp-version-license-transports--gui-coexistence)
3. [Candidate Rust Crates & Open-Source References](#3-candidate-rust-crates--open-source-references)
   - [3.0 Master Crate Verification Matrix](#30-master-crate-verification-matrix)
   - [3.1 Screen & Window Capture](#31-screen--window-capture)
   - [3.2 Scrolling Screenshot (Long Screenshot) & Open-Source References](#32-scrolling-screenshot-long-screenshot--open-source-references)
   - [3.3 2D Image Annotation & Offscreen Native-Resolution Export](#33-2d-image-annotation--offscreen-native-resolution-export)
   - [3.4 Local OCR Without Bundled Weights](#34-local-ocr-without-bundled-weights)
   - [3.5 QR Code Recognition](#35-qr-code-recognition)
   - [3.6 Global Hotkeys, Clipboard & Secure Credential Storage](#36-global-hotkeys-clipboard--secure-credential-storage)

---

## 1. GPUI & "GPUI Kit" Verification

### 1.1 Project Disambiguation: `gpui`, `gpui-kit`, `gpui-component`, `gpui-base`, and `gpui-fast`

Historically, "GPUI Kit" was an informal community phrase referring to pairing Zed's `gpui` with Longbridge's `gpui-component`. **As of late 2026, `gpui-kit` ("GPUI Kit") is an official, first-class crate and GitHub repository maintained by Longbridge**, created by rebranding and expanding `longbridge/gpui-component` into a layered desktop application framework ([longbridge/gpui-kit](https://github.com/longbridge/gpui-kit), [crates.io/crates/gpui-kit](https://crates.io/crates/gpui-kit), [gpui-kit.com](https://gpui-kit.com)). Accessing `https://github.com/longbridge/gpui-component` via GitHub's API or web redirects directly to `https://github.com/longbridge/gpui-kit`.

Simultaneously, Zed Industries extracted `gpui` out of the `zed-industries/zed` monorepo into its own standalone repository at **[zed-industries/gpui](https://github.com/zed-industries/gpui)** (note: `zed-industries/zed/crates/gpui` no longer exists and returns HTTP 404; `zed-industries/zed/Cargo.toml` now consumes `gpui` from `https://github.com/zed-industries/gpui` at a pinned git revision) ([zed-industries/zed Cargo.toml](https://github.com/zed-industries/zed/blob/main/Cargo.toml), [zed-industries/gpui Cargo.toml](https://github.com/zed-industries/gpui/blob/main/Cargo.toml)).

| Crate / Project | Canonical Repository & Docs | Latest Crates.io Version | Release Date | License | Role in Ecosystem |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **`gpui`** | [zed-industries/gpui](https://github.com/zed-industries/gpui) ([gpui.rs](https://gpui.rs)) | **`0.3.0`** | 2026-12-09 | `Apache-2.0` | Zed's official GPU-accelerated UI engine (layout, text, elements, windowing, shaders). |
| **`gpui-kit`** | [longbridge/gpui-kit](https://github.com/longbridge/gpui-kit) ([gpui-kit.com](https://gpui-kit.com)) | **`1.2.0`** | 2026-12-28 | `Apache-2.0` | Umbrella entry-point crate bundling `gpui` (`=0.3.0`), `gpui-base`, `gpui-component`, and Lucide `gpui-kit-assets`. |
| **`gpui-component`** | [longbridge/gpui-kit (`crates/component`)](https://github.com/longbridge/gpui-kit/tree/main/crates/component) | **`1.2.0`** | 2026-12-28 | `Apache-2.0` | Styled shadcn/ui-inspired desktop widget library (60+ components) built atop `gpui-base`. |
| **`gpui-base`** | [longbridge/gpui-kit (`crates/base`)](https://github.com/longbridge/gpui-kit/tree/main/crates/base) | **`1.2.0`** | 2026-12-28 | `Apache-2.0` | Unstyled behavior, state, focus-trap, positioning, motion, and undo-history foundation (analogous to Base UI). |
| **`gpui-fast`** | [longbridge/gpui-fast](https://github.com/longbridge/gpui-fast) | **`0.1.25`** | 2026-12 | `Apache-2.0` | Optional drop-in GPUI engine fork by Longbridge (`gpui-kit` feature `gpui-fast`) with incremental cross-frame layout caching. |

Third-party community crates built on `gpui-kit` also exist on crates.io (e.g., `gpui-kit-grid` `3.0.0`, `gpui-kit-markdown-editor` `0.7.0`, `gpui_kit_dockspace` `0.11.2`, `gpui-kit-phosphor` `0.2.0`), confirming `gpui-kit` as the established ecosystem standard ([crates.io search `gpui-kit`](https://crates.io/search?q=gpui-kit)).

---

### 1.2 Core `gpui`: License, Crates.io Status, Platform Maturity & Primitives

#### License Verification (Critical GPL Boundary Warning)
- **`gpui` and all workspace sub-crates are `Apache-2.0`**: Verified in [zed-industries/gpui `LICENSE-APACHE`](https://github.com/zed-industries/gpui/blob/main/LICENSE-APACHE), [zed-industries/gpui `crates/gpui/Cargo.toml`](https://github.com/zed-industries/gpui/blob/main/crates/gpui/Cargo.toml), [`crates/gpui_platform_windows/Cargo.toml`](https://github.com/zed-industries/gpui/blob/main/crates/gpui_platform_windows/Cargo.toml), [`crates/gpui_renderer_d3d11/Cargo.toml`](https://github.com/zed-industries/gpui/blob/main/crates/gpui_renderer_d3d11/Cargo.toml), and [`crates/gpui_platform_linux/Cargo.toml`](https://github.com/zed-industries/gpui/blob/main/crates/gpui_platform_linux/Cargo.toml).
- **Do NOT copy from `zed-industries/zed/crates/ui`**: Zed Editor's own higher-level UI widget crate inside the `zed-industries/zed` monorepo remains **`GPL-3.0-or-later`** ([zed-industries/zed `crates/ui/Cargo.toml`](https://github.com/zed-industries/zed/blob/main/crates/ui/Cargo.toml)). Permissively licensed applications must use standalone `gpui` (`Apache-2.0`) paired with `gpui-kit` / `gpui-component` (`Apache-2.0`).

#### Publishing Status: Crates.io vs. Git Dependency
- `gpui` is **officially published on crates.io** ([crates.io/crates/gpui](https://crates.io/crates/gpui), 1,305,103+ downloads). Published releases include `0.2.0`–`0.2.2` (October 2025) and **`0.3.0`** (2026-12-09, Rust Edition 2024).
- Its companion platform/renderer crates (`gpui_platform`, `gpui_platform_windows`, `gpui_renderer_d3d11`, `gpui_platform_macos`, `gpui_renderer_metal`, `gpui_platform_linux`, `gpui_renderer_wgpu`, `gpui_platform_web`, `gpui-macros`) are published in lockstep at `=0.3.0` ([zed-industries/gpui `Cargo.toml`](https://github.com/zed-industries/gpui/blob/main/Cargo.toml)).
- **Recommendation**: Depend on crates.io `gpui = "=0.3.0"` (or transitively via `gpui-kit = "1.2"`), rather than tracking `zed-industries/gpui` git `main`, because `gpui-kit 1.2.0` pins `gpui = "=0.3.0"` explicitly so application code and kit components share a single runtime ([longbridge/gpui-kit `Cargo.toml`](https://github.com/longbridge/gpui-kit/blob/main/Cargo.toml)).

#### Platform Support Maturity

1. **Windows (`gpui_platform_windows` + `gpui_renderer_d3d11`) — Production Mature**:
   - **Graphics & Text**: Uses a native **Direct3D 11** renderer (`Win32_Graphics_Direct3D11`), **DirectComposition** (`Win32_Graphics_DirectComposition`, `WS_EX_NOREDIRECTIONBITMAP`) for composited alpha transparency, **DirectWrite** (`direct_write.rs`, `Win32_Graphics_DirectWrite`) for text shaping/rasterization, **WIC** (`wic.rs`, `Win32_Graphics_Imaging`), **DirectManipulation** (`window/direct_manipulation.rs`) for precision trackpad gestures, and a dedicated VSync worker (`vsync_worker.rs`) ([`gpui_platform_windows/Cargo.toml`](https://github.com/zed-industries/gpui/blob/main/crates/gpui_platform_windows/Cargo.toml), [`gpui_renderer_d3d11/Cargo.toml`](https://github.com/zed-industries/gpui/blob/main/crates/gpui_renderer_d3d11/Cargo.toml)).
   - **Multi-Monitor High-DPI**: Per-window scale factor via `GetDpiForWindow(hwnd) / USER_DEFAULT_SCREEN_DPI`, live `WM_DPICHANGED` and `WM_DISPLAYCHANGE` handling (including maximized overhang and invisible frame border adjustments via `pending_dpi_change_frame`), per-monitor enumeration (`available_monitors`, `get_scale_factor_for_monitor` in `display.rs`), and automatic DPI-aware manifest embedding via the default `windows-manifest` feature (`embed-resource`) ([`gpui_platform_windows/src/window.rs`](https://github.com/zed-industries/gpui/blob/main/crates/gpui_platform_windows/src/window.rs), [`window/events.rs`](https://github.com/zed-industries/gpui/blob/main/crates/gpui_platform_windows/src/window/events.rs)).
   - **Transparent / Borderless Fullscreen Overlay Windows**:
     - `WindowBackgroundAppearance` supports `Opaque`, `Transparent` (alpha composited via DirectComposition), `Blurred`, `MicaBackdrop` (Win11 build >= 22621), and `MicaAltBackdrop` ([`crates/gpui/src/platform.rs`](https://github.com/zed-industries/gpui/blob/main/crates/gpui/src/platform.rs), [`gpui_platform_windows/src/window.rs`](https://github.com/zed-industries/gpui/blob/main/crates/gpui_platform_windows/src/window.rs)).
     - `WindowKind::PopUp` creates an unowned top-most tool window (`WS_EX_TOOLWINDOW | WS_EX_TOPMOST`) and hides the DWM window border (`hide_dwm_border`). `WindowBounds::Fullscreen` strips `FRAME_STYLE` and applies `WS_POPUP` sized to `target.physical_bounds()` on the selected `DisplayId` ([`gpui_platform_windows/src/window.rs`](https://github.com/zed-industries/gpui/blob/main/crates/gpui_platform_windows/src/window.rs)).
     - **Verified Caveats for Screenshot Overlays**:
       1. `WindowKind::AnchoredPopup` is **not** implemented on Windows (explicitly returns `PopupNotSupportedError` in `window.rs`). In-window anchored overlays (`gpui::anchored`) or `WindowKind::PopUp` must be used instead.
       2. `WindowBounds::Fullscreen` targets a single `DisplayId` (`target.physical_bounds()`). Spanning a single overlay window across a multi-monitor virtual desktop with mixed DPI scales—or opening one borderless `WindowKind::PopUp` per monitor—should be prototyped early; per-monitor overlay windows avoid Windows mixed-DPI single-HWND scaling artifacts.
       3. GPUI does not expose cross-platform APIs for whole-window mouse click-through (`WS_EX_TRANSPARENT | WS_EX_LAYERED`) or capture self-exclusion (`SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)`), which are required during live scrolling-screenshot capture. However, GPUI windows implement `raw-window-handle = "0.6"`, allowing safe extraction of the underlying `HWND` on Windows to apply those Win32 attributes directly ([`crates/gpui/Cargo.toml`](https://github.com/zed-industries/gpui/blob/main/crates/gpui/Cargo.toml)).
   - **IME Input**: Fully implemented via Win32 IMM32 (`WM_IME_STARTCOMPOSITION`, `WM_IME_COMPOSITION`, `ImmGetContext`, `ImmGetCompositionStringW`, `ImmSetCompositionWindow`, `ImmSetCandidateWindow`, `ImmAssociateContextEx`) wired to GPUI's `PlatformInputHandler` trait for accurate CJK candidate window placement at the active text caret ([`gpui_platform_windows/src/window/events.rs`](https://github.com/zed-industries/gpui/blob/main/crates/gpui_platform_windows/src/window/events.rs)).

2. **macOS (`gpui_platform_macos` + `gpui_renderer_metal`) — Flagship Mature**:
   - Native **Metal** renderer (`objc2-metal`, `CVMetalTextureCache`), CoreText/AppKit windowing, multi-display Retina scaling, vibrancy/blurred backgrounds, native menus, and full NSTextInputClient IME ([`gpui_renderer_metal/Cargo.toml`](https://github.com/zed-industries/gpui/blob/main/crates/gpui_renderer_metal/Cargo.toml)).

3. **Linux & FreeBSD (`gpui_platform_linux` + `gpui_renderer_wgpu`) — Mature with Wayland Protocol Constraints**:
   - Supports both **Wayland** (`wayland-client 0.31`, `wayland-protocols 0.32`, `wayland-protocols-wlr`, `wayland-protocols-plasma`, `ashpd` XDG portals, plus `WindowKind::LayerShell` via `wlr-layer-shell` for overlay surfaces on wlroots/KDE compositors) and **X11** (`x11rb 0.13`, `xkbcommon`, `zed-xim` IME) ([`gpui_platform_linux/Cargo.toml`](https://github.com/zed-industries/gpui/blob/main/crates/gpui_platform_linux/Cargo.toml), [`crates/gpui/src/platform.rs`](https://github.com/zed-industries/gpui/blob/main/crates/gpui/src/platform.rs)).
   - Uses **`wgpu` (`31.0.1`)** for GPU rendering and `cosmic-text` / `skrifa` / `swash` for text shaping ([`zed-industries/gpui Cargo.toml`](https://github.com/zed-industries/gpui/blob/main/Cargo.toml)). Note: GNOME Mutter does not implement `wlr-layer-shell`, limiting arbitrary fullscreen overlay positioning on GNOME Wayland.

#### Available UI Primitives vs. What Is Missing for a Screenshot Editor
- **Included in `gpui` Core** ([`crates/gpui/src/elements/`](https://github.com/zed-industries/gpui/tree/main/crates/gpui/src/elements)):
  - CSS Flexbox, Grid, and Block layout via `taffy = "=0.16.1"`.
  - Retained/immediate hybrid `Entity<T>` state model, `FocusHandle`, declarative `actions!`, hierarchical keymap dispatch, and `AccessKit` (`0.25.2`) accessibility trees.
  - Built-in elements: `div`, `img` (backed by `image 0.25`), `svg` (`usvg`/`resvg 0.51`), `text`, `canvas` (custom prepaint/paint closures with `window.paint_path(...)`, `window.paint_quad(...)`, `window.paint_shadows(...)`), `PathBuilder` (backed by `lyon_path 1.0.19` and `tiny-skia-path 0.12`), `anchored`, `deferred`, `surface`, `list`, and `uniform_list`.
- **Missing in Raw `gpui` for a Screenshot Editor**:
  1. **Standard UI Controls**: No built-in buttons, sliders, numeric inputs, color pickers, popovers, dialogs, or shortcut badges (addressed completely by `gpui-kit` / `gpui-component`).
  2. **Offscreen Native-Resolution Raster Export & Pixel Filters**: `gpui` paints vector paths and quads to a display window swapchain at screen DPI, and its `headless-renderer` feature is intended for visual tests/benchmarks rather than high-resolution image export. Exporting an annotated screenshot at **native capture pixel resolution** (independent of UI zoom/DPI) with **Gaussian blur**, **pixelated mosaic**, and **isolated-layer highlighter alpha blending** (where self-overlapping strokes within one drag do not darken) requires an offscreen CPU/GPU raster pipeline (`tiny-skia` + `cosmic-text` + `image`/`imageproc`).
  3. **OS Screen/Window Capture, Scrolling Stitch, OCR, QR Decoding, and Unfocused Global Hotkeys**: Must be supplied by specialized crates (surveyed in Section 3).

---

### 1.3 `gpui-kit` & `gpui-component`: License, Maturity, Windows Compatibility & Component Catalog

- **License**: **`Apache-2.0`** for all software source and code examples ([longbridge/gpui-kit `LICENSE-APACHE`](https://github.com/longbridge/gpui-kit/blob/main/LICENSE-APACHE), [`crates/kit/Cargo.toml`](https://github.com/longbridge/gpui-kit/blob/main/crates/kit/Cargo.toml)); documentation prose is additionally offered under `CC BY 4.0` ([`LICENSE-DOCS.md`](https://github.com/longbridge/gpui-kit/blob/main/LICENSE-DOCS.md)).
- **Latest Version & Maintenance**: **`1.2.0`** (published 2026-12-28; weekly minor releases `1.0.0` on 2026-12-14 -> `1.1.0` on 2026-12-21 -> `1.2.0` on 2026-12-28; **24,085 GitHub stars**; 1,777,574+ crates.io downloads on `gpui-component`). Actively maintained by Longbridge and battle-tested in production powering Longbridge Pro desktop ([longbridge/gpui-kit](https://github.com/longbridge/gpui-kit), [crates.io/crates/gpui-component](https://crates.io/crates/gpui-component)).
- **Windows Compatibility**: First-class cross-platform target (macOS, Windows, Linux, plus experimental WASM). Includes Windows client-side window borders (`window_border.rs`), custom title bars (`title_bar.rs`), Common Controls v6 + DPI manifest coordination, and Windows named-pipe support for its UI test driver ([`crates/kit/Cargo.toml`](https://github.com/longbridge/gpui-kit/blob/main/crates/kit/Cargo.toml)).
- **Verified Component Catalog (`60+` components across `gpui-component` and `gpui-base`)** ([`crates/component/src/`](https://github.com/longbridge/gpui-kit/tree/main/crates/component/src), [`crates/base/src/`](https://github.com/longbridge/gpui-kit/tree/main/crates/base/src)):
  - **Annotation & Toolbar Controls**: `toolbar`, `button` (with active/toggle variants), `toggle` / `toggle_group`, `color_picker`, `slider`, `number_input`, `select`, `Segmented` / `tab`, `separator`, `icon` (bundled Lucide icons via `gpui-kit-assets`), and [`examples/brush`](https://github.com/longbridge/gpui-kit/blob/main/examples/brush/src/main.rs) demonstrating interactive freehand stroke painting on a GPUI `canvas`.
  - **Forms, Inputs & Shortcuts**: `input` (single/multi-line text editor with IME & selection), `otp_input`, `form`, `checkbox`, `switch`, `radio` / `radio_group`, `combobox`, `kbd` (keyboard shortcut rendering), `setting` (preferences panels).
  - **Modals, Overlays & Feedback**: `dialog`, `alert_dialog`, `sheet` (slide-over drawers), `popover`, `tooltip`, `hover_card`, `menu` / `native_menu`, `command` (command palette), `notification` / `toast`, `alert`, `progress`, `spinner`, `skeleton`.
  - **Layout & State Infrastructure**: `dock` (serializable split panels/tabs), `resizable`, `sidebar`, `scroll` / `virtual_list` / `table`, `theme` (light/dark/custom shadcn-style design tokens), and **`undo_history.rs`** in `gpui-base` (directly reusable for annotation undo/redo stacks).

---

## 2. Model Context Protocol ("MCP 2.0") & Official Rust MCP SDK

### 2.1 Official MCP Specification Versions & Disambiguating "MCP 2.0"

Inspection of the official specification repository ([github.com/modelcontextprotocol/modelcontextprotocol](https://github.com/modelcontextprotocol/modelcontextprotocol), [`schema/`](https://github.com/modelcontextprotocol/modelcontextprotocol/tree/main/schema), [`docs/specification/`](https://github.com/modelcontextprotocol/modelcontextprotocol/tree/main/docs/specification), and git tags) confirms that **MCP uses `YYYY-MM-DD` date-based protocol revision identifiers exclusively—there is NO official protocol version identifier named `"MCP 2.0"`**.

#### All Official MCP Protocol Version Identifiers (Through December 2026)

| `protocolVersion` | Status / Tag | Key Architectural Changes (Verified from Official Specification Changelogs) | Primary Spec Source |
| :--- | :--- | :--- | :--- |
| **`2024-11-05`** | Final | Initial formal specification: stateful `initialize` / `notifications/initialized` handshake, `stdio` and legacy dual-endpoint `HTTP+SSE` transports, `tools`, `resources`, `prompts`, `sampling`, `roots`. | [`schema/2024-11-05`](https://github.com/modelcontextprotocol/modelcontextprotocol/tree/main/schema/2024-11-05) |
| **`2025-03-26`** | Final | Replaced legacy `HTTP+SSE` with single-endpoint **Streamable HTTP** (`Mcp-Session-Id`); added **OAuth 2.1** authorization framework; added tool annotations (`readOnlyHint`, `destructiveHint`), audio content, and `completions`; added JSON-RPC batching. | [`2025-03-26/changelog.mdx`](https://github.com/modelcontextprotocol/modelcontextprotocol/blob/main/docs/specification/2025-03-26/changelog.mdx) |
| **`2025-06-18`** | Final | Removed JSON-RPC batching; added **structured tool output** (`outputSchema`, `structuredContent`); added user **elicitation** and tool **resource links**; classified MCP servers as OAuth Resource Servers requiring RFC 8707 Resource Indicators and `MCP-Protocol-Version` HTTP header. | [`2025-06-18/changelog.mdx`](https://github.com/modelcontextprotocol/modelcontextprotocol/blob/main/docs/specification/2025-06-18/changelog.mdx) |
| **`2025-11-25`** | Final | Added experimental durable **tasks** (SEP-1686), URL-mode elicitation (SEP-1036), tool-calling within `sampling` (`tools`/`toolChoice`, SEP-1577), metadata `icons` (SEP-973), OpenID Connect Discovery + RFC 9728 Protected Resource Metadata alignment, OAuth Client ID Metadata Documents, and **JSON Schema 2020-12** as default dialect. | [`2025-11-25/changelog.mdx`](https://github.com/modelcontextprotocol/modelcontextprotocol/blob/main/docs/specification/2025-11-25/changelog.mdx) |
| **`2026-07-28`** | **Latest Stable** | **Stateless MCP overhaul**: Removed `initialize` handshake and `Mcp-Session-Id` sessions—every request carries protocol version & capabilities in `_meta` (`io.modelcontextprotocol/protocolVersion`, `clientCapabilities`, SEP-2567/SEP-2575); added **`server/discover`** RPC; replaced server-initiated requests (`sampling`/`elicitation`/`roots`) with **Multi Round-Trip Requests (MRTR)** using required `resultType: "complete" \| "input_required"` (`InputRequiredResult`, SEP-2322); replaced HTTP GET SSE & `resources/subscribe` with **`subscriptions/listen`**; moved durable tasks to optional `io.modelcontextprotocol/tasks` extension (SEP-2663); added `CacheableResult` (`ttlMs`, `cacheScope`, SEP-2549) and required `Mcp-Method`/`Mcp-Name` HTTP headers (SEP-2243). | [`2026-07-28/changelog.mdx`](https://github.com/modelcontextprotocol/modelcontextprotocol/blob/main/docs/specification/2026-07-28/changelog.mdx), [modelcontextprotocol.io/specification/2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28) |
| **`draft`** | Working Draft | Post-`2026-07-28` in-progress specification branch. | [`schema/draft`](https://github.com/modelcontextprotocol/modelcontextprotocol/tree/main/schema/draft) |

#### Why "MCP 2.0" Appears in Discussions (Four Sources of Ambiguity)
1. **Official v2 SDKs & MCP Inspector v2 (Mid-2026)**: The official TypeScript/Python SDKs and MCP Inspector released major **v2** package versions in mid-2026 (tracked across official docs issues/PRs [#3046](https://github.com/modelcontextprotocol/modelcontextprotocol/issues/3046), [#3047](https://github.com/modelcontextprotocol/modelcontextprotocol/issues/3047), [#3066](https://github.com/modelcontextprotocol/modelcontextprotocol/pull/3066), [#3143](https://github.com/modelcontextprotocol/modelcontextprotocol/pull/3143), and [#3699](https://github.com/modelcontextprotocol/modelcontextprotocol/pull/3699)). Community articles routinely conflate "MCP SDK v2" with "MCP 2.0".
2. **Stateless `2026-07-28` Protocol Overhaul**: Because `2026-07-28` eliminated stateful sessions (`initialize` and `Mcp-Session-Id`) and bidirectional server-initiated RPCs in favor of stateless `_meta` + MRTR, commentators frequently refer to the `2026-07-28` revision informally as "MCP 2.0" (just as some earlier posts called `2025-03-26` Streamable HTTP "MCP 2.0").
3. **JSON-RPC 2.0 Wire Framing**: Every MCP message carries `"jsonrpc": "2.0"` per the underlying JSON-RPC 2.0 transport framing.
4. **OAuth 2.0 / OAuth 2.1 Authorization Specs**: MCP's authorization layer references RFC 9728 (OAuth 2.0 Protected Resource Metadata) and OAuth 2.1 grant flows.

**Practical Implication for Vane-Snip**: Any "MCP 2.0" requirement in product specs should be mapped concretely to **MCP `2026-07-28` with backward compatibility for `2025-11-25` / `2025-06-18` `initialize` clients**—which `rmcp 3.17.1` handles out of the box.

---

### 2.2 Official Rust MCP SDK (`rmcp`): Version, License, Transports & GUI Coexistence

- **Repository & Crates**: [github.com/modelcontextprotocol/rust-sdk](https://github.com/modelcontextprotocol/rust-sdk) (`4,292` stars), publishing `rmcp` ([crates.io/crates/rmcp](https://crates.io/crates/rmcp)) and procedural macro crate `rmcp-macros`.
- **Latest Version & Maintenance**: **`3.17.1`** (published **2026-12-28**, MSRV **`1.88`**, Rust Edition 2024, **73,128,153+ downloads**). Actively maintained with multiple releases per month ([crates.io/crates/rmcp](https://crates.io/crates/rmcp), [`rust-sdk/Cargo.toml`](https://github.com/modelcontextprotocol/rust-sdk/blob/main/Cargo.toml)).
- **License**: **`Apache-2.0`** ([`rust-sdk/Cargo.toml`](https://github.com/modelcontextprotocol/rust-sdk/blob/main/Cargo.toml)).
- **Protocol Revisions Supported**: `ProtocolVersion::LATEST` is **`2026-07-28`** (`V_2026_07_28`), while retaining full negotiation and `initialize`-handshake backward compatibility with `V_2025_11_25`, `V_2025_06_18`, `V_2025_03_26`, and `V_2024_11_05` ([`crates/rmcp/src/model.rs`](https://github.com/modelcontextprotocol/rust-sdk/blob/main/crates/rmcp/src/model.rs), [`rust-sdk/README.md`](https://github.com/modelcontextprotocol/rust-sdk/blob/main/README.md)).
- **Supported Server Transports** ([`crates/rmcp/Cargo.toml`](https://github.com/modelcontextprotocol/rust-sdk/blob/main/crates/rmcp/Cargo.toml), [`crates/rmcp/src/transport/`](https://github.com/modelcontextprotocol/rust-sdk/tree/main/crates/rmcp/src/transport)):
  1. **`stdio` (`transport-io` feature)**: `rmcp::transport::stdio()` over `tokio::io::stdin()` / `stdout()`.
  2. **Streamable HTTP (`transport-streamable-http-server` feature)**: `StreamableHttpService`, a standard `tower_service::Service` mountable on `axum` or `hyper`, implementing both stateless `2026-07-28` and session-aware `2025-11-25` HTTP POST + SSE response streaming. *(Note: standalone pre-`2025-03-26` legacy `SseServer` was removed in `rmcp 3.x` in favor of `StreamableHttpService`, which uses `sse-stream` internally when streaming responses.)*
  3. **Custom Async Streams (`transport-async-rw`) & In-Process Worker (`transport-worker`)**: Supports arbitrary `AsyncRead + AsyncWrite` streams (e.g., Windows Named Pipes or Unix Domain Sockets) and in-process channels.
- **Tokio Runtime Requirement**: `rmcp` has a **mandatory dependency on `tokio = "1"`** (`features = ["sync", "macros", "rt", "time"]`) and `tokio-util = "0.7.12"` ([`crates/rmcp/Cargo.toml`](https://github.com/modelcontextprotocol/rust-sdk/blob/main/crates/rmcp/Cargo.toml)).

#### How `rmcp` (Tokio) Coexists with a GPUI Desktop Process
1. **Separate Thread-Pool Runtime + Channel Bridge**:
   - GPUI drives the OS main-thread message loop (`Win32` / `AppKit` / `calloop`) using its own `gpui_scheduler` and `async-channel` executor—it does not run a Tokio runtime on the UI thread ([`zed-industries/gpui crates/gpui/Cargo.toml`](https://github.com/zed-industries/gpui/blob/main/crates/gpui/Cargo.toml)).
   - Both executors coexist cleanly in the same process by initializing a small multi-threaded `tokio::runtime::Runtime` (e.g., `Builder::new_multi_thread().worker_threads(2).enable_all().build()`) on background threads and storing its `tokio::runtime::Handle` in a GPUI `Global`. *(Zed uses this exact pattern in [`zed-industries/zed/crates/gpui_tokio/src/gpui_tokio.rs`](https://github.com/zed-industries/zed/blob/main/crates/gpui_tokio/src/gpui_tokio.rs); note that Zed's crate should not be copied verbatim if under Zed's monorepo license, as writing a clean 25-line wrapper around `tokio::runtime::Runtime` and `async_channel` is trivial.)*
   - When an `rmcp` tool handler needs UI interaction (e.g., opening an interactive region-selection overlay or reading active editor state), the Tokio task sends a command with a `futures::channel::oneshot::Sender` over an `async_channel::Sender` watched by a GPUI `cx.spawn(...)` task on the main thread, and `.await`s the reply without blocking either runtime.
2. **Windows `#![windows_subsystem = "windows"]` & `stdio` Transport Caveat**:
   - On Windows, a binary compiled with `#![windows_subsystem = "windows"]` suppresses the console window on normal desktop launch. When spawned by an MCP host (Claude Desktop, Cursor, Zed, T3 Code) with redirected `StdIn`/`StdOut` pipes, Windows still passes the pipe handles to the GUI process, **provided**:
     - Every log statement (`tracing`, `log`, `eprintln!`) goes strictly to **`stderr` or rolling log files**, never `stdout` (any stray byte on `stdout` corrupts `stdio` JSON-RPC framing).
     - If Vane-Snip runs as a single long-lived system-tray GUI instance while multiple MCP hosts spawn short-lived `stdio` subprocesses, running `vane-snip.exe --mcp-stdio` as a lightweight stdio proxy (forwarding over a local Windows Named Pipe via `transport-async-rw` or localhost `StreamableHttpService` to the resident GUI process)—or exposing localhost `StreamableHttpService` directly (`http://127.0.0.1:<port>/mcp`)—avoids spawning duplicate tray GUI instances per MCP client.

---

## 3. Candidate Rust Crates & Open-Source References

### 3.0 Master Crate Verification Matrix

All data queried live from `https://crates.io/api/v1/crates/<name>` on 2026-12-28:

| Category | Crate | Latest Stable (`MaxVer`) | Published | SPDX License | MSRV | Downloads | Repository | Maintenance Status |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **UI Core** | [`gpui`](https://crates.io/crates/gpui) | `0.3.0` | 2026-12-09 | `Apache-2.0` | Ed. 2024 | 1.31M | [zed-industries/gpui](https://github.com/zed-industries/gpui) | Active (daily commits) |
| **UI Kit** | [`gpui-kit`](https://crates.io/crates/gpui-kit) | `1.2.0` | 2026-12-28 | `Apache-2.0` | Ed. 2024 | 1.78M* | [longbridge/gpui-kit](https://github.com/longbridge/gpui-kit) | Active (weekly releases) |
| **MCP SDK** | [`rmcp`](https://crates.io/crates/rmcp) | `3.17.1` | 2026-12-28 | `Apache-2.0` | `1.88` | 73.13M | [modelcontextprotocol/rust-sdk](https://github.com/modelcontextprotocol/rust-sdk) | Active (official SDK) |
| **Capture** | [`xcap`](https://crates.io/crates/xcap) | `0.11.0` | 2026-12-22 | `Apache-2.0` | Ed. 2024 | 4.03M | [nashaofu/xcap](https://github.com/nashaofu/xcap) | Active |
| **Capture** | [`windows-capture`](https://crates.io/crates/windows-capture) | `2.0.1` | 2026-08-08 | `MIT` | Ed. 2024 | 4.63M | [NiiightmareXD/windows-capture](https://github.com/NiiightmareXD/windows-capture) | Active |
| **Capture / OS** | [`windows`](https://crates.io/crates/windows) | `0.101.0` | 2026-11-30 | `MIT OR Apache-2.0` | `1.85` | 493.01M | [microsoft/windows-rs](https://github.com/microsoft/windows-rs) | Active (official MS) |
| **Scroll Stitch** | [`screenshot-stitch`](https://crates.io/crates/screenshot-stitch) | `0.1.0` | 2026-12-01 | `MIT OR Apache-2.0` | Ed. 2024 | 23 | [moorbrook/screenshot-stitch](https://github.com/moorbrook/screenshot-stitch) | New / experimental |
| **Scroll Stitch** | [`long-screen`](https://crates.io/crates/long-screen) | `0.1.1` | 2026-10-19 | `MIT` | `1.94` | 33 | [t41372/long-screen](https://github.com/t41372/long-screen) | New / experimental |
| **2D Render** | [`tiny-skia`](https://crates.io/crates/tiny-skia) | `0.12.0` | 2026-02-02 | `BSD-3-Clause` | Ed. 2021 | 103.10M | [linebender/tiny-skia](https://github.com/linebender/tiny-skia) | Mature (Linebender) |
| **2D Text** | [`cosmic-text`](https://crates.io/crates/cosmic-text) | `0.19.0` | 2026-04-22 | `MIT OR Apache-2.0` | `1.89` | 18.08M | [pop-os/cosmic-text](https://github.com/pop-os/cosmic-text) | Active (System76) |
| **2D Text** | [`ab_glyph`](https://crates.io/crates/ab_glyph) | `0.2.33` | 2026-12-11 | `Apache-2.0` | Ed. 2024 | 67.11M | [alexheretic/ab-glyph](https://github.com/alexheretic/ab-glyph) | Maintained |
| **Image Core** | [`image`](https://crates.io/crates/image) | `0.25.10` | 2026-03-10 | `MIT OR Apache-2.0` | `1.88.0` | 317.93M | [image-rs/image](https://github.com/image-rs/image) | Mature / standard |
| **Image Proc** | [`imageproc`](https://crates.io/crates/imageproc) | `0.27.0` | 2026-06-02 | `MIT` | `1.87.0` | 17.03M | [image-rs/imageproc](https://github.com/image-rs/imageproc) | Maintained |
| **ONNX Runtime** | [`ort`](https://crates.io/crates/ort) | None (`2.0.0-rc.15`) | 2026-10-19 | `MIT OR Apache-2.0` | `1.92` | 33.62M | [pykeio/ort](https://github.com/pykeio/ort) | Active (long RC cycle) |
| **Pure-Rust OCR** | [`ocrs`](https://crates.io/crates/ocrs) | `0.14.0` | 2026-11-08 | `MIT OR Apache-2.0` | `1.94`* | 1.03M | [robertknight/ocrs](https://github.com/robertknight/ocrs) | Active preview |
| **ONNX OCR** | [`oar-ocr`](https://crates.io/crates/oar-ocr) | `0.12.0` | 2026-12-17 | `Apache-2.0` | `1.95` | 471.6K | [greatv/oar-ocr](https://github.com/greatv/oar-ocr) | Active |
| **ONNX OCR** | [`rapidocr-core`](https://crates.io/crates/rapidocr-core) | `0.3.1` | 2026-11-19 | `Apache-2.0` | `1.92` | 7.3K | [White-NX/rapidocr-rs](https://github.com/White-NX/rapidocr-rs) | Active |
| **ONNX OCR** | [`paddle-ocr-rs`](https://crates.io/crates/paddle-ocr-rs) | `0.6.1` | 2025-08-31 | `Apache-2.0` | Ed. 2024 | 29.1K | [mg-chao/rapid-ocr-rs](https://github.com/mg-chao/rapid-ocr-rs) | Stale on crates.io |
| **QR Decode** | [`rqrr`](https://crates.io/crates/rqrr) | `0.11.0` | 2026-09-02 | `(MIT OR Apache-2.0) AND ISC` | `1.85.1` | 6.87M | [WanzenBug/rqrr](https://github.com/WanzenBug/rqrr) | Maintained |
| **QR / Barcode** | [`rxing`](https://crates.io/crates/rxing) | `0.9.4` | 2026-11-08 | `Apache-2.0` | `1.85` | 1.25M | [rxing-core/rxing](https://github.com/rxing-core/rxing) | Active (`0.10.0` on `main`) |
| **QR Decode** | [`bardecoder`](https://crates.io/crates/bardecoder) | `0.5.0` | 2023-07-29 | `MIT` | Ed. 2018 | 169.6K | [piderman314/bardecoder](https://github.com/piderman314/bardecoder) | **Unmaintained (2023)** |
| **Hotkeys** | [`global-hotkey`](https://crates.io/crates/global-hotkey) | `0.11.0` | 2026-12-03 | `Apache-2.0 OR MIT` | `1.77` | 10.97M | [tauri-apps/global-hotkey](https://github.com/tauri-apps/global-hotkey) | Active (Tauri team) |
| **Clipboard** | [`arboard`](https://crates.io/crates/arboard) | `3.7.0` | 2026-10-15 | `MIT OR Apache-2.0` | `1.71.0` | 90.12M | [1Password/arboard](https://github.com/1Password/arboard) | Active (1Password) |
| **Credentials** | [`keyring`](https://crates.io/crates/keyring) | `4.2.0` (`5.0.0-alpha.2`) | 2026-08-29 | `MIT OR Apache-2.0` | `1.88.0` | 54.10M | [open-source-cooperative/keyring-rs](https://github.com/open-source-cooperative/keyring-rs) | Active |

*\*Note: `gpui-component` has 1.78M downloads across the `gpui-kit` workspace family; `ocrs` depends on `rten 0.28.0` which sets `rust-version = "1.94.0"`.*

---

### 3.1 Screen & Window Capture

1. **`xcap` (`0.11.0`, `Apache-2.0`)** — [crates.io/crates/xcap](https://crates.io/crates/xcap) | [github.com/nashaofu/xcap](https://github.com/nashaofu/xcap)
   - **OS Support**: Windows, macOS (`objc2-screen-capture-kit` + CoreGraphics), Linux (X11 via `xcb` + `randr`, Wayland via `ashpd` XDG Desktop Portal `Screencast` + `pipewire 0.10.1` + `wlr` protocols), and OpenHarmony ([`xcap/Cargo.toml`](https://github.com/nashaofu/xcap/blob/master/Cargo.toml)).
   - **Windows Implementation & Limitations**:
     - Uses `windows = "0.101.0"`. By default (without the `wgc` feature), `capture_monitor` uses GDI `BitBlt` ([`src/windows/capture.rs`](https://github.com/nashaofu/xcap/blob/master/src/windows/capture.rs)), and window enumeration/capture queries `DwmGetWindowAttribute` with `DWMWA_CLOAKED` (filtering hidden UWP/virtual-desktop windows) and `DWMWA_EXTENDED_FRAME_BOUNDS` (excluding invisible Win10/11 resize borders), plus `PrintWindow` / GDI ([`src/windows/impl_window.rs`](https://github.com/nashaofu/xcap/blob/master/src/windows/impl_window.rs), [`src/windows/utils.rs`](https://github.com/nashaofu/xcap/blob/master/src/windows/utils.rs)).
     - Enabling feature `wgc` switches monitor/window capture to `Windows.Graphics.Capture`.
     - **Limitations**: Returns an allocated `image::RgbaImage` per call (CPU copy from BGRA to RGBA), making it ideal for **single-shot full-screen, region, and window snapshots** across OSes, but higher overhead than zero-copy D3D11 frame-pool streaming for 60 FPS scrolling capture. On Wayland, XDG Screencast portal prompts the user via a system permission dialog rather than allowing silent immediate capture.

2. **`windows-capture` (`2.0.1`, `MIT`)** — [crates.io/crates/windows-capture](https://crates.io/crates/windows-capture) | [github.com/NiiightmareXD/windows-capture](https://github.com/NiiightmareXD/windows-capture)
   - **OS Support**: Windows only (Windows 10 1903+ for WGC; Windows 8+ for DXGI Desktop Duplication).
   - **Capabilities**: Callback-driven streaming capture built on `Windows.Graphics.Capture` **and** (new in `2.0.x`) the **DXGI Desktop Duplication API** (`dxgi_duplication_api.rs`), with explicit configuration for `DrawBorderSettings` (disabling the yellow WGC capture border on Windows 11), `CursorCaptureSettings`, `DirtyRegionSettings`, `MinimumUpdateIntervalSettings`, and `SecondaryWindowSettings` ([`windows-capture/README.md`](https://github.com/NiiightmareXD/windows-capture/blob/main/README.md), [`windows-capture/src/`](https://github.com/NiiightmareXD/windows-capture/tree/main/src)).
   - **Limitations**: Windows-only; streaming callback architecture requires setting up a capture session rather than a synchronous one-liner (though ideal for continuous frame feeding during **scrolling screenshots**). Suppressing the yellow WGC border (`IsBorderRequired = false`) requires Windows 11 (build 22000+) or Windows Server 2022; on older Windows 10 builds WGC still draws a yellow border.

3. **`windows` crate (`0.101.0`, `MIT OR Apache-2.0`)** — [crates.io/crates/windows](https://crates.io/crates/windows) | [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs)
   - **Verified Feature Flags** ([`crates/libs/windows/Cargo.toml`](https://github.com/microsoft/windows-rs/blob/master/crates/libs/windows/Cargo.toml)):
     - `Win32_Graphics_Gdi`: `BitBlt(..., SRCCOPY | CAPTUREBLT)` against the desktop/monitor DC is the fastest (~2–8 ms, zero yellow border, zero permission prompt) mechanism for **freezing the desktop for an instant interactive snipping overlay** on Windows, because DWM composites hardware-accelerated apps into the desktop surface read by screen-DC `BitBlt`. *(Limitation: `BitBlt` against an individual occluded **window** DC often renders black/blank for DirectComposition/Chromium/WinUI windows; `PrintWindow(..., PW_RENDERFULLCONTENT)` or `Windows.Graphics.Capture` is needed for isolated occluded window capture, and `BitBlt` cannot capture HDCP/DRM-protected surfaces or `WDA_EXCLUDEFROMCAPTURE` windows.)*
     - `Win32_Graphics_Dwm`: `DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, ...)` is **mandatory** for accurate window-snap bounding boxes on Windows 10/11, because `GetWindowRect` includes ~7 px (scaled by DPI) of invisible resize/drop-shadow margin around top-level windows, whereas `DWMWA_EXTENDED_FRAME_BOUNDS` returns exact visible physical pixel bounds (and `DWMWA_CLOAKED` filters out background virtual-desktop windows).
     - `Graphics_Capture` (`+ Win32_System_WinRT_Graphics_Capture` + `Win32_System_WinRT_Direct3D11`): Direct WinRT `GraphicsCaptureItem` / `Direct3D11CaptureFramePool` access when custom GPU texture sharing with GPUI's D3D11 device is desired.

---

### 3.2 Scrolling Screenshot (Long Screenshot) & Open-Source References

#### Standalone Rust Crate Availability
Queries across crates.io and GitHub confirm that **no mature, battle-tested standalone Rust library crate exists for end-to-end scrolling screenshot capture and stitching**:
- [`screenshot-stitch`](https://crates.io/crates/screenshot-stitch) (`0.1.0`, published 2026-12-01, `MIT OR Apache-2.0`, 23 total downloads, [moorbrook/screenshot-stitch](https://github.com/moorbrook/screenshot-stitch)) is a brand-new offline PNG stitcher CLI/crate (no live capture or scroll injection). Notably, its clean pure-Rust design documents useful algorithmic patterns: inverse-frequency MDL anchor scoring to reject repeating backgrounds/stripes, detection of fixed headers/footers/sidebars within +/-64 rows, and transient overlay cleanup across 3+ overlapping frames ([`screenshot-stitch/README.md`](https://github.com/moorbrook/screenshot-stitch/blob/main/README.md)).
- [`long-screen`](https://crates.io/crates/long-screen) (`0.1.1`, published 2026-10-19, `MIT`, 33 total downloads, repository `https://github.com/t41372/long-screen` currently returns HTTP 404 on GitHub) is unverified/unavailable upstream and unsuitable as a dependency.

#### Open-Source Reference Analysis: Snow Shot (`mg-chao/snow-shot`)
- **Repository**: [github.com/mg-chao/snow-shot](https://github.com/mg-chao/snow-shot) (`9,539` stars, actively updated 2026-12-28; migrated from an earlier Tauri stack to a hybrid C++/Qt + Rust FFI workspace).
- **License Verification (CRITICAL)**: Per [`mg-chao/snow-shot/LICENSE.md`](https://github.com/mg-chao/snow-shot/blob/main/LICENSE.md), Snow Shot uses a multi-license directory split:
  - `snow_shot/` (application & scrolling controller), `snow_image/`, `snow-crates/` (including **`snow-crates/crates/snow-stitch-images`**), and `snow_rust_ffi/` are licensed under **`GPL-3.0-or-later`** (`snow-shot-updater` is `GPL-3.0-only`).
  - Only `ant_design_qt/`, `snow-draw-engine/`, `snow_draw_qt/`, and `snow-crates/crates/simd-paddle-ocr-rs/` are `Apache-2.0`.
  - **Consequence**: If Vane-Snip uses a permissive license (MIT/Apache-2.0), **no source code may be copied from `snow_shot/` or `snow-stitch-images/`**.
- **How Snow Shot Implements Manual/Auto Scroll & Stitching (Architectural Study from Public Docs & Manifests)**:
  Verified from [`snow_shot/SCROLLING_DIAGNOSTICS.md`](https://github.com/mg-chao/snow-shot/blob/main/snow_shot/SCROLLING_DIAGNOSTICS.md) and [`snow-crates/crates/snow-stitch-images/Cargo.toml`](https://github.com/mg-chao/snow-shot/blob/main/snow-crates/crates/snow-stitch-images/Cargo.toml) + [`src/lib.rs`](https://github.com/mg-chao/snow-shot/blob/main/snow-crates/crates/snow-stitch-images/src/lib.rs):
  1. **Overlay Pass-Through & Capture Exclusion**: The selection overlay renders a transparent viewport with **whole-window mouse pass-through** (no window region cutout) and enables OS capture exclusion (`SetWindowDisplayAffinity` on Windows; `ScreenCaptureKit` window filters + `NSWindow` sharing policy on macOS) so the overlay border and live preview thumbnail never pollute captured frames.
  2. **Continuous Frame Stream Producer**: Uses an asynchronous native frame stream (`DXGI` Desktop Duplication, `WGC`, or `GDI` fallback on Windows; `ScreenCaptureKit` on macOS) cropped to the physical selection rectangle, dropping duplicate frames before handoff.
  3. **Manual vs. Auto Scroll**: Supports **manual mode** (user scrolls physically with mouse wheel/trackpad directly into the underlying window through the pass-through overlay—most reliable across custom scroll containers like Electron/VS Code/browsers) and **auto-scroll mode** (synthesizing periodic mouse-wheel inputs positioned at the selection center while verifying target window hit-testing and foreground/inactive wheel routing).
  4. **Pure-Rust SIMD Stitching Pipeline (No OpenCV)**: `snow-stitch-images` depends only on `image`, `rayon`, and internal memory helpers—zero OpenCV dependency. It strips fixed top/bottom sticky headers/footers (`ViewportState`), estimates vertical translation (`VerticalMotionEstimator`) via a two-stage pipeline combining fast row/region sampling (`sampling.rs`, `region.rs`) with SIMD-accelerated **ORB feature keypoints** (`orb.rs`, `orb_avx2.rs`, `orb_neon.rs`) to handle smooth scrolling and minor dynamic content, and appends verified strips onto a bounded-memory `TiledCanvas` (`tiled_canvas.rs`, `compositor.rs`).

---

### 3.3 2D Image Annotation & Offscreen Native-Resolution Export

To export crisp annotations at the captured monitor's **native physical pixel resolution** (e.g., 3840x2160 at 150% or 200% DPI) rather than downscaled logical UI coordinates, annotations should be stored as resolution-independent normalized or source-pixel vector primitives and rendered offscreen onto the raw capture buffer:

1. **`tiny-skia` (`0.12.0`, `BSD-3-Clause`)** — [crates.io/crates/tiny-skia](https://crates.io/crates/tiny-skia) | [github.com/linebender/tiny-skia](https://github.com/linebender/tiny-skia)
   - **Capabilities**: Pure-Rust (`no_std` capable), SIMD-accelerated (SSE/AVX2, NEON, WASM SIMD128) port of Skia's high-quality CPU 2D rasterizer maintained by Linebender ([`tiny-skia/Cargo.toml`](https://github.com/linebender/tiny-skia/blob/main/Cargo.toml)). Supports anti-aliased subpixel `PathBuilder` (cubic/quad Beziers for smooth freehand curves and geometric arrows), variable-width `Stroke` with round/butt/square caps, miter/round/bevel joins, dash patterns, `Transform` matrices, `Mask` clipping, gradients, and full Porter-Duff `BlendMode`s.
   - **Highlighter Alpha Blending Solution**: Drawing a semi-transparent freehand stroke directly onto the base canvas causes self-intersections or multi-segment joins to double-darken. With `tiny-skia`, render the active highlighter stroke at **100% opacity** onto a scratch `Pixmap` (or single-channel `Mask`) of identical dimensions, then composite that layer once onto the base `Pixmap` using `PixmapPaint { opacity: 0.35, blend_mode: BlendMode::SourceOver, .. }` (or `BlendMode::Multiply` for ink-preserving dark text legibility).
   - **Limitations**: CPU-only (though easily <5 ms for 4K vector overlays); **deliberately excludes text layout/rasterization and Gaussian blur filters**—must be paired with `cosmic-text` and `image`/`imageproc`. Note `tiny-skia` uses **premultiplied RGBA**, whereas `image::RgbaImage` uses straight (unpremultiplied) RGBA, requiring premultiply/demultiply conversion at pipeline boundaries.

2. **`cosmic-text` (`0.19.0`, `MIT OR Apache-2.0`) vs. `ab_glyph` (`0.2.33`, `Apache-2.0`)**
   - **`cosmic-text`** ([crates.io/crates/cosmic-text](https://crates.io/crates/cosmic-text), [github.com/pop-os/cosmic-text](https://github.com/pop-os/cosmic-text)): Full pure-Rust multi-line text engine combining `fontdb 0.24` (automatic OS system font discovery & per-codepoint **font fallback**), `harfrust 0.12` + `skrifa` (full OpenType shaping, ligatures, kerning, CJK, Arabic/Indic complex scripts), `unicode-bidi`, `unicode-linebreak`, and `swash 0.2.10` (anti-aliased coverage masks **and color emoji** bitmaps) ([`cosmic-text/Cargo.toml`](https://github.com/pop-os/cosmic-text/blob/main/Cargo.toml)). Exposes `Buffer::draw(...)` taking a per-pixel `(x, y, w, h, Color)` callback that writes directly into a `tiny_skia::Pixmap` or `image::RgbaImage`. *Limitation: MSRV `1.89`; scanning all system fonts via `FontSystem::new()` takes ~20–60 ms once at startup (should be initialized lazily on a background thread and cached).*
   - **`ab_glyph`** ([crates.io/crates/ab_glyph](https://crates.io/crates/ab_glyph), [github.com/alexheretic/ab-glyph](https://github.com/alexheretic/ab-glyph)): Minimal, ultra-fast TrueType/OpenType outline parser and coverage rasterizer (`owned_ttf_parser 0.25.3` + `ab_glyph_rasterizer`) ([`ab-glyph/glyph/Cargo.toml`](https://github.com/alexheretic/ab-glyph/blob/main/glyph/Cargo.toml)). **Limitations**: Single font buffer at a time—**no system font discovery, no automatic CJK/symbol fallback, no HarfBuzz complex shaping, no bidirectional layout, and no color emoji**. Insufficient for user-typed multilingual screenshot text annotations (where users routinely mix English, Chinese/Japanese/Korean, and emoji), though lightweight for fixed ASCII step-counter badges (`1`, `2`, `3`) if a bundled Latin font is used. **`cosmic-text` is strongly recommended for general text annotations.**

3. **`image` (`0.25.10`, `MIT OR Apache-2.0`) & `imageproc` (`0.27.0`, `MIT`)**
   - **`image`** ([crates.io/crates/image](https://crates.io/crates/image), [github.com/image-rs/image](https://github.com/image-rs/image)): Standard buffer & codec crate (PNG, JPEG, WebP, BMP, TIFF, AVIF; `rayon` parallel decoding/encoding). Built-in `image::imageops` provides **`fast_blur`** (linear-time O(1)-per-pixel box-blur approximation of Gaussian blur) and **`resize` with `FilterType::Nearest`** (downscale ROI by block factor *N* then upscale back with `Nearest` for instant **mosaic / pixelation** censoring over rectangular or brush-masked regions). Also aligns cleanly with `gpui 0.3.0` and `xcap 0.11.0`, which both depend on `image 0.25`.
   - **`imageproc`** ([crates.io/crates/imageproc](https://crates.io/crates/imageproc), [github.com/image-rs/imageproc](https://github.com/image-rs/imageproc)): Provides `filter::gaussian_blur_f32` and geometric helpers, **but** its `imageproc::drawing` module only renders basic 1 px lines, Bresenham/Wu primitives, and unstyled polygons without variable stroke widths, round joins/caps, Bezier path builders, or Porter-Duff alpha layers. Use **`tiny-skia` for all vector strokes/shapes/arrows/highlighters**, **`cosmic-text` for text**, and **`image` (`imageops::fast_blur` + downsample/Nearest mosaic)** for pixel censoring and file encoding—making `imageproc` optional unless specific morphological/filtering routines are needed.

---

### 3.4 Local OCR Without Bundled Weights

To keep the Vane-Snip installer compact (avoiding 15–100 MB of bundled neural weights and ~20–45 MB of bundled ONNX Runtime binaries), four approaches were verified:

1. **Windows Native `Windows.Media.Ocr` (via `windows` `0.101.0` `Media_Ocr` + `Graphics_Imaging` + `Globalization`)**
   - **License & Footprint**: `MIT OR Apache-2.0` bindings; **0 KB binary weight overhead and 0 KB model download**—uses the built-in Windows 10/11 WinRT `OcrEngine` ([`windows/Cargo.toml`](https://github.com/microsoft/windows-rs/blob/master/crates/libs/windows/Cargo.toml)).
   - **Strengths**: Instant cold start (<30 ms), hardware/SIMD optimized by Windows, returns word and line bounding boxes (`OcrResult` -> `OcrLine` -> `OcrWord::BoundingRect`), zero DLL distribution complexity.
   - **Limitations**:
     - Windows-only (macOS equivalent is Apple `Vision` framework `VNRecognizeTextRequest`).
     - **OS Language Pack Dependency**: Only recognizes languages currently installed in Windows Settings -> *Time & language -> Language & region* (`OcrEngine::AvailableRecognizerLanguages()`).
     - **Accuracy Gap on Screenshots**: Noticeably weaker than PP-OCRv4/v5 on mixed CJK + inline English/code identifiers, low-contrast dark-mode UI text, vertical text, and rotated text.

2. **`ort` (`2.0.0-rc.15`, `MIT OR Apache-2.0`) — ONNX Runtime Bindings** — [crates.io/crates/ort](https://crates.io/crates/ort) | [github.com/pykeio/ort](https://github.com/pykeio/ort)
   - **Version & Stability Note**: `ort` has no stable `2.0.0` release yet (`1.16.3` is legacy ONNX Runtime 1.16); the entire ecosystem pins exact `2.0.0-rc.*` versions (latest is **`2.0.0-rc.15`**, published 2026-10-19, MSRV **`1.92`**, wrapping ONNX Runtime 1.24–1.32 APIs via `api-23`..`api-32` feature flags) ([`ort/Cargo.toml`](https://github.com/pykeio/ort/blob/main/Cargo.toml)).
   - **License**: `ort` itself is `MIT OR Apache-2.0`; Microsoft's prebuilt ONNX Runtime CPU & DirectML binaries are **`MIT`**.
   - **Dynamic Linking (`load-dynamic`) vs. Static / Bundled DLL Size**:
     - Default `ort` features (`download-binaries` + `copy-dylibs`) link against or ship `onnxruntime.dll` (~18–25 MB for CPU; ~35–50 MB with `DirectML.dll`, or >100 MB statically linked into the `.exe`).
     - **Zero-Bundle Strategy**: Compile `ort` with `default-features = false, features = ["std", "ndarray", "load-dynamic"]`. With **`load-dynamic`**, `ort` compiles zero native ONNX Runtime code into Vane-Snip (`libloading` dlopen at runtime) and loads `onnxruntime.dll` from an application data directory (downloaded on-demand when the user enables Enhanced/Paddle OCR, or pointed to via `ort::init_from("/path/to/onnxruntime.dll")`, or reusing Windows System32's `onnxruntime.dll` only if its ORT C API version satisfies the minimum `api-*` feature—note Windows inbox `System32\onnxruntime.dll` is often an older build, so downloading a matched MIT-licensed `onnxruntime.dll` + PP-OCRv4/v5 `.onnx` models on first opt-in to `%LOCALAPPDATA%\VaneSnip\ocr\` is far safer).
     - Supports **`directml`** on Windows for vendor-agnostic GPU acceleration (Intel/AMD/NVIDIA) without CUDA.

3. **ONNX PaddleOCR / RapidOCR Rust Wrappers (`oar-ocr`, `rapidocr-core`, `paddle-ocr-rs`)**
   - **`oar-ocr` (`0.12.0`, `Apache-2.0`, published 2026-12-17)** — [crates.io/crates/oar-ocr](https://crates.io/crates/oar-ocr) | [github.com/greatv/oar-ocr](https://github.com/greatv/oar-ocr): Most actively maintained and comprehensive Rust PaddleOCR engine (471.6K downloads, SIMD pre/post-processing, PP-OCRv4 & PP-OCRv5 detection/recognition/orientation + layout analysis, `directml`/`coreml`/`webgpu`/`cuda` features, pinned to latest `ort = "=2.0.0-rc.15"`). Does **not** bundle model weights; accepts explicit `.onnx` filesystem paths or optional runtime `auto-download` into `$OAR_HOME` ([`oar-ocr/Cargo.toml`](https://github.com/greatv/oar-ocr/blob/main/Cargo.toml)). *Caveat: Sets aggressive MSRV `1.95` and does not expose an explicit `load-dynamic` feature flag on the top-level `oar-ocr` crate without disabling `default-features` and unifying `ort/load-dynamic` directly in the workspace.*
   - **`rapidocr-core` (`0.3.1`, `Apache-2.0`, published 2026-11-19)** — [crates.io/crates/rapidocr-core](https://crates.io/crates/rapidocr-core) | [github.com/White-NX/rapidocr-rs](https://github.com/White-NX/rapidocr-rs): Clean, focused RapidOCR detection + angle classification + recognition pipeline pinned to `ort = "=2.0.0-rc.15"` with `api-24` (compatible with ORT 1.24+ runtimes), and **explicitly exposes both `load-dynamic` and `directml` features** plus runtime `model-download` ([`crates/rapidocr-core/Cargo.toml`](https://github.com/White-NX/rapidocr-rs/blob/main/crates/rapidocr-core/Cargo.toml)). MSRV `1.92`.
   - **`paddle-ocr-rs` (`0.6.1` on crates.io, `Apache-2.0`, 2025-08-31)** — [crates.io/crates/paddle-ocr-rs](https://crates.io/crates/paddle-ocr-rs) | [github.com/mg-chao/rapid-ocr-rs](https://github.com/mg-chao/rapid-ocr-rs): Renamed upstream to `rapid-ocr-rs` (`0.7.0` unpublished on crates.io) while `mg-chao` moved active development into `snow-shot`'s internal `simd-paddle-ocr-rs` crate. Pinned to outdated `ort = "2.0.0-rc.10"` and pulls heavy transitive deps (`turbojpeg` requiring CMake, `nalgebra`). **Not recommended over `oar-ocr` or `rapidocr-core`.**

4. **`ocrs` (`0.14.0`, `MIT OR Apache-2.0`, published 2026-11-08)** — [crates.io/crates/ocrs](https://crates.io/crates/ocrs) | [github.com/robertknight/ocrs](https://github.com/robertknight/ocrs)
   - **Architecture**: 100% pure Rust inference via [`rten`](https://crates.io/crates/rten) (`0.28.0`, `MIT OR Apache-2.0`, zero C++ FFI or `onnxruntime.dll` needed). Models (`.rten` files, ~10–15 MB total) are loaded from disk or downloaded at runtime (`~/.cache/ocrs`).
   - **Critical Limitation**: Per [`ocrs/README.md`](https://github.com/robertknight/ocrs/blob/main/README.md), `ocrs` is still labeled *"early preview"* and **recognizes the Latin alphabet only (e.g., English)**—non-Latin/CJK language support remains open ([issue #8](https://github.com/robertknight/ocrs/issues/8)). Unsuitable if CJK or multilingual OCR is required.

**Recommended Tiered OCR Architecture (Zero Bundled Weights)**:
- **Default Tier (0 MB install)**: Native OS OCR (`Windows.Media.Ocr` on Windows; `Vision` on macOS) works offline immediately after installation.
- **Opt-In High-Accuracy Multilingual Tier**: `rapidocr-core` (or `oar-ocr`) + `ort` with `load-dynamic` + `directml`, downloading `onnxruntime.dll` and PP-OCRv4/v5 ONNX models (~15 MB) on user opt-in into user app-data.

---

### 3.5 QR Code Recognition

1. **`rqrr` (`0.11.0`, `(MIT OR Apache-2.0) AND ISC`, published 2026-09-02)** — [crates.io/crates/rqrr](https://crates.io/crates/rqrr) | [github.com/WanzenBug/rqrr](https://github.com/WanzenBug/rqrr)
   - **Pure Rust**: Yes (pure-Rust port of C library `quirc`; ISC license notice originates from `quirc` alongside `MIT OR Apache-2.0`—all three are permissive). Tiny dependency tree (`g2p`, `lru`, optional `image <= 0.25`) ([`rqrr/Cargo.toml`](https://github.com/WanzenBug/rqrr/blob/master/Cargo.toml)).
   - **Capabilities & Accuracy**: Dedicated **QR-code-only** detector and decoder. Locates **multiple QR codes in a single full-screen screenshot**, tolerates rotation, perspective skew, and moderate scaling via `PreparedImage` adaptive thresholding + capstone finder-pattern geometry. Fast and tiny compile footprint.
   - **Limitation**: QR codes only (no DataMatrix, Aztec, PDF417, or 1D barcodes); struggles on inverted (light-on-dark) QR codes unless a second pass runs on an inverted grayscale buffer (`255 - luma`), which takes ~2 ms and dramatically boosts dark-mode screenshot recall.

2. **`rxing` (`0.9.4` on crates.io, `Apache-2.0`, published 2026-11-08)** — [crates.io/crates/rxing](https://crates.io/crates/rxing) | [github.com/rxing-core/rxing](https://github.com/rxing-core/rxing)
   - **Pure Rust**: Yes (complete Rust port of ZXing). *Note: GitHub `main` is bumped to unreleased `0.10.0` with `rust-version = "1.95"`, whereas crates.io `0.9.4` requires `rust-version = "1.85"` and integrates with `image 0.25` and `imageproc 0.27`* ([`rxing/Cargo.toml`](https://github.com/rxing-core/rxing/blob/main/Cargo.toml)).
   - **Capabilities & Accuracy**: Supports **both 2D and 1D formats** (QR Code, Micro QR, DataMatrix, Aztec, PDF417, MaxiCode, EAN/UPC, Code 128, Code 39), includes `TryHarder` and `AlsoInverted` (native dark-mode inverted QR support) hints, and `multi_barcode_readers` for multiple codes per screenshot.
   - **Limitation**: Heavier dependency footprint than `rqrr` unless default features (`svg`, `resvg`, `encoders`, `client_support`) are disabled.

3. **`bardecoder` (`0.5.0`, `MIT`, published 2023-07-29)** — [crates.io/crates/bardecoder](https://crates.io/crates/bardecoder) | [github.com/piderman314/bardecoder](https://github.com/piderman314/bardecoder)
   - **Pure Rust**: Yes, QR-only.
   - **Limitation (Disqualified)**: **Unmaintained for >3 years** (last release July 2023, Edition 2018, Travis CI badge) and locked to outdated `image = "0.24"`, creating duplicate `image` crate versions alongside `gpui`/`xcap` (`image 0.25`) ([`bardecoder/Cargo.toml`](https://github.com/piderman314/bardecoder/blob/master/Cargo.toml)).

**Recommendation**: Use **`rqrr 0.11`** (with a fast normal + inverted-luma dual pass) if only QR codes are needed with minimal binary/compile overhead, or **`rxing 0.9.4`** (`default-features = false, features = ["image"]`) if Micro QR / DataMatrix / 1D barcodes and built-in `TryHarder`+`AlsoInverted` detection are desired.

---

### 3.6 Global Hotkeys, Clipboard & Secure Credential Storage

1. **`global-hotkey` (`0.11.0`, `Apache-2.0 OR MIT`, published 2026-12-03)** — [crates.io/crates/global-hotkey](https://crates.io/crates/global-hotkey) | [github.com/tauri-apps/global-hotkey](https://github.com/tauri-apps/global-hotkey)
   - **Maintenance & OS Support**: Actively maintained by the Tauri organization (MSRV `1.77`). Supports Windows (`Win32` `RegisterHotKey` via hidden event target / thread message pump), macOS (`objc2-app-kit` / Carbon event hotkeys), and Linux/BSD **X11** (`x11rb`) ([`global-hotkey/Cargo.toml`](https://github.com/tauri-apps/global-hotkey/blob/dev/Cargo.toml)).
   - **Integration & Limitations**:
     - Delivers press/release events via `GlobalHotKeyEvent::receiver()` (`crossbeam-channel`), which can be bridged into GPUI via a lightweight background thread forwarding onto an `async_channel`.
     - **Windows**: `GlobalHotKeyManager::new()` must be created on the thread running a Win32 message loop (such as GPUI's main UI thread!). Also note Windows reserves `PrintScreen` or `Win+Shift+S` if Snipping Tool owns it; `RegisterHotKey` fails gracefully with an error when another app holds the chord, so user-configurable hotkeys and conflict reporting are essential.
     - **Linux Wayland Limitation**: `global-hotkey 0.11.0`'s Unix dependency table links `x11rb` + `xkeysym` only—native Wayland `xdg-desktop-portal` `GlobalShortcuts` is not wired in `Cargo.toml`, so Wayland sessions without XWayland global key forwarding require `ashpd::desktop::global_shortcuts::GlobalShortcuts` directly.

2. **`arboard` (`3.7.0`, `MIT OR Apache-2.0`, published 2026-10-15)** — [crates.io/crates/arboard](https://crates.io/crates/arboard) | [github.com/1Password/arboard](https://github.com/1Password/arboard)
   - **Maintenance & OS Support**: Industry-standard clipboard crate maintained by 1Password (90.1M+ downloads, MSRV `1.71.0`). Supports Windows (`clipboard-win` + `windows-sys` + `image 0.25` PNG/BMP), macOS (`objc2-app-kit` `NSPasteboard` + TIFF/CGImage), and Linux X11 (`x11rb`) + optional Wayland (`wayland-data-control` feature via `wl-clipboard-rs 0.9.3`) ([`arboard/Cargo.toml`](https://github.com/1Password/arboard/blob/master/Cargo.toml)).
   - **Capabilities & Limitations**:
     - Copies and reads UTF-8 text, HTML, file lists, and **`ImageData` (RGBA pixel buffers)**—handling Windows `CF_DIB` / `CF_DIBV5` + registered `PNG` clipboard formats automatically so pasted screenshots preserve alpha transparency in modern apps ( browsers, Slack, Discord, Word) while still pasting cleanly into legacy Win32 apps (MS Paint).
     - **Linux Caveat**: On X11/Wayland, the clipboard owner serves paste requests asynchronously; dropping `Clipboard` or exiting the process immediately after `set_image` loses clipboard contents unless `SetExtLinux::wait()` is used or the tray daemon remains resident. (Note: GPUI also has built-in `cx.write_to_clipboard(ClipboardItem::new_image(...))`, which should be compared against `arboard` on Windows to verify PNG + `CF_DIBV5` dual-format paste compatibility across target apps.)

3. **`keyring` (`4.2.0` stable / `5.0.0-alpha.2` prerelease, `MIT OR Apache-2.0`)** — [crates.io/crates/keyring](https://crates.io/crates/keyring) | [github.com/open-source-cooperative/keyring-rs](https://github.com/open-source-cooperative/keyring-rs)
   - **Maintenance & Architecture**: Actively maintained (`4.2.0` stable released 2026-08-29, MSRV `1.88.0`; `5.0.0-alpha.2` published 2026-12-27). In v4+, `keyring` refactored platform backends into modular `keyring-core` store crates enabled by the default `v1` feature:
     - **Windows**: `windows-native-keyring-store` (**Windows Credential Manager** `CredWriteW` / `CredReadW`).
     - **macOS**: `apple-native-keyring-store/keychain` (**macOS Keychain**).
     - **Linux**: `zbus-secret-service-keyring-store` (pure-Rust D-Bus **Secret Service** API for GNOME Keyring / KDE KWallet, zero `libdbus` C dependency) ([`keyring v4.2.0 Cargo.toml`](https://github.com/open-source-cooperative/keyring-rs/blob/v4.2.0/Cargo.toml)).
   - **Limitations**:
     - Windows Credential Manager enforces a **2,560-byte (`CRED_MAX_CREDENTIAL_BLOB_SIZE`)** maximum secret payload size—ample for API tokens, OAuth refresh tokens, or S3/WebDAV upload keys, but unsuitable for large JSON blobs or certificates (store a 32-byte master symmetric key in `keyring` and encrypt larger blobs on disk if needed).
     - Headless or minimal Linux environments without a running Secret Service daemon (`gnome-keyring-daemon` / `kwalletd6`) fail credential storage unless a fallback store (`linux-keyutils-keyring-store` or encrypted file store) is configured.


---

## 4. Supplemental Verification: LLM Rust SDKs, Tray/i18n Crates & `gpui-kit` Component Modules

> **Verification Date:** 2026-12-28 (queried directly against `api.github.com`, `crates.io/api/v1/crates`, and `https://gpui-kit.com/component/`).

### 4.1 First-Party vs. Community Rust SDK Status for LLM Providers

| Provider | Official First-Party Rust SDK? | Verified Primary Source & Crate Status | Recommended Strategy for Vane-Snip |
| :--- | :--- | :--- | :--- |
| **Anthropic (Claude)** | **Yes (Official Public Beta)** | [github.com/anthropics/anthropic-sdk-rust](https://github.com/anthropics/anthropic-sdk-rust) — crate [`anthropic`](https://crates.io/crates/anthropic) **`0.5.0`** (published 2026-12-22, `Apache-2.0`, MSRV `1.94.1`, backed by `reqwest 0.13` with optional `native-tls` or `rustls`). | Use official **`anthropic = "0.5.0"`** (`default-features = false, features = ["native-tls", "rt-tokio"]`). |
| **OpenAI & OpenAI-Compatible** | **No** (`github.com/openai` hosts no official Rust API SDK) | Community crate [`async-openai`](https://crates.io/crates/async-openai) `0.43.0` (`MIT`, 13.2M+ downloads) exists, alongside `lexique`'s verified `reqwest 0.13` streaming adapter. | Reuse `lexique`'s lightweight `reqwest 0.13` adapter for maximum compatibility across official OpenAI, third-party relays, reasoning models, and keyless loopback Ollama/vLLM. |
| **Google Gemini Developer API** | **No** (`googleapis/google-cloud-rust` only provides `google-cloud-aiplatform-v1` for GCP Vertex AI IAM, not API-key `generativelanguage.googleapis.com`) | Community crate [`gemini-rust`](https://crates.io/crates/gemini-rust) `3.0.0` or [`genai`](https://crates.io/crates/genai) `0.8.0-alpha.2`. | Implement a focused ~250-line REST/SSE adapter over the shared `reqwest 0.13` client targeting `v1beta/models/{model}:streamGenerateContent?alt=sse` with `x-goog-api-key`. |

### 4.2 System Tray & Localization Companion Crates

- **[`tray-icon`](https://crates.io/crates/tray-icon) (`0.29.0`, `MIT OR Apache-2.0`, published 2026-12-23)** — [github.com/tauri-apps/tray-icon](https://github.com/tauri-apps/tray-icon): Official Tauri-team system tray icon crate for Windows/macOS/Linux, pairing cleanly with `global-hotkey 0.11.0` and `gpui-component`'s Win32 `NativeMenu`.
- **[`rust-i18n`](https://crates.io/crates/rust-i18n) (`4.2.4`, `MIT`, published 2026-09-29)** — [github.com/longbridge/rust-i18n](https://github.com/longbridge/rust-i18n): Maintained by Longbridge and already used internally inside `gpui-kit` (`rust_i18n::t`), enabling compile-time checked `zh-CN` / `en` locale bundles with zero runtime overhead.

### 4.3 Direct Component Verification from `https://gpui-kit.com/component/` (`v1.2.0`)

Verified live from `https://gpui-kit.com/component/` and `longbridge/gpui-kit/crates/component/`:
- **Split Action + Menu Button**: `DropdownButton` (`/component/dropdown_button`, `src/button/dropdown_button.rs`) joins a primary `Button` and a `PopupMenu` trigger into one unified control.
- **Markdown, GFM Tables & Pure-Rust Syntax Highlighting**: `TextView` (`/component/text-view`, `src/text/mod.rs`) provides built-in `markdown(...)` AST rendering, `TableData` GFM tables, and task lists. Enabling `gpui-component` feature **`syntect`** (`Cargo.toml`) activates pure-Rust syntax highlighting across ~200 languages (`syntect` + `two-face`) in both `TextView` and `Input`/`Editor` (`/component/editor`) without compiling 35 C `tree-sitter-*` grammar crates.
- **Multi-Page Settings Shell**: `Settings` (`SettingPage`, `SettingGroup`, `SettingItem`, `SettingField` at `/component/settings`, `src/setting/mod.rs`).
- **Undo/Redo History**: `History` & `UndoHistory` (`src/history.rs`, re-exported from `gpui-base`).

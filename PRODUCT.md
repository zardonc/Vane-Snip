# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Stack

delegated: Prototype delivered as Stitch MCP desktop web screens representing the native Windows 10/11 x64 application built with Rust, GPUI 0.3.0, and GPUI Kit 1.2.0 (`syntect` code highlighting, `TextView` GFM Markdown/tables, `Resizable` split panes, `Settings` multi-page skeleton, `UndoHistory`).

## Users

Windows 10/11 64-bit knowledge workers, software developers, technical writers, and researchers working across multi-monitor high-DPI desktops who frequently capture screen snippets to extract text, code, tables, formulas, or QR codes, translate foreign text, annotate/redact sensitive information, or ask multimodal AI models about on-screen content.

## Product Purpose

Vane-Snip is a lightweight, local-first screenshot, annotation, OCR, content recognition, and translation desktop utility. It exists to collapse everyday screen-capture workflows into near-instant keyboard/mouse actions while maintaining strict local privacy boundaries and zero bundled AI/ML model bloat. Success means 80% of daily captures complete directly from the post-snip quick action bar without opening a heavy editor, sensitive regions are irreversibly redacted before leaving the machine, and output is immediately copy-ready in the exact format needed (Markdown, GFM table/TSV, LaTeX, highlighted code, or side-by-side translation).

## Positioning

Unlike heavy screenshot suites or cloud-locked capture tools, Vane-Snip separates the rapid post-capture action bar from an on-demand vector annotation editor, ships with zero bundled ML models (instant offline QR via `rqrr` and Windows native OCR out of the box, plus user-managed on-demand ONNX PP-OCRv4/v5 + DirectML), enforces zero-disk capture history (memory released on window close), and exposes an opt-in, permission-gated built-in MCP server (`2026-07-28` / `2025-11-25`) for AI agent integration.

## Operating Context

- System-tray resident Windows desktop utility triggered via global hotkeys (including `PrintScreen` / `F1`–`F12`), tray menu, main hub window, or gated MCP requests.
- High-DPI and mixed-DPI multi-monitor setups (e.g., 4K 150% + 1080p 100%) in both bright office daylight and dim evening work environments.
- Four primary surfaces expanded into six prototype views (Simplified Chinese `zh-CN` default, `en` supported):
  1. Screen Capture Overlay & Quick Action Menu (frozen desktop, 8-point selection handles, pixel magnifier, compact floating bar with Copy / Save / Recognize `DropdownButton` / Edit / Cancel)
  2. Standalone Image Editor (6 tools: rectangle, arrow, pen, non-darkening highlighter, IME text, mosaic/blur; secondary vector editing; `UndoHistory`; Pin toggle; irreversible mosaic burn-in + "Ignore visible annotations" toggle when sending to AI)
  3. AI Content Recognition Result Window (Pin toggle, auto-detected `TYPE=` badge, preset/model switcher for re-run without re-snipping, `TextView` GFM Markdown/tables + `syntect` code highlight, multi-format copy: Markdown / LaTeX / Excel TSV)
  4. Screenshot Split-Pane Translation Result Window (Pin toggle, `Resizable` editable OCR source pane + translated output pane, multi-channel selector: LLM / DeepL / Keyless Microsoft & Google, one-click re-translate)
  5. Main Window & Settings — AI Providers & Local OCR (text/local-image input hub + `Settings` pages for 4 LLM protocols OpenAI/Anthropic/Gemini/OpenAI-compatible, 3 task routing slots, Windows.Media.Ocr + on-demand ONNX download/ZIP import & DirectML toggle, 7 built-in & custom prompt presets)
  6. Settings — Built-in MCP Server & Security Permissions (master switch off by default, `127.0.0.1` Streamable HTTP + `--mcp-stdio` proxy, Bearer Token & Host/Origin guard, 5-tool tiered permission matrix with high-risk opt-in + tray alerts, one-click Agent host JSON config copy)

## Capabilities and Constraints

- **64-bit Windows first**: Windows 10 2004 (Build 19041) x64+, optimized for Windows 11 x64; portable `VaneSnip-data/` and `%LOCALAPPDATA%\VaneSnip\` dual storage modes (`rusqlite` config + Windows DPAPI encrypted credentials).
- **Zero bundled AI/ML models**: Out-of-the-box offline baseline is `rqrr` QR + `Windows.Media.Ocr`; high-accuracy ONNX PP-OCRv4/v5 (`ch`/`latin`, `mobile`/`server`) is downloaded on demand or imported via local ZIP.
- **Zero persistent capture history**: Screenshots and recognition outputs are held in RAM only and discarded when windows close; Editor and Result windows reuse a single window by default unless the user clicks "Pin (钉住)" to keep multiple windows open for comparison.
- **Strict privacy & redaction rules**: Mosaic/blur layers are always irreversibly burned into pixel data before AI upload; visible annotations are merged by default with an explicit "Ignore visible annotations" checkbox; MCP external image inputs accept Base64 only (no arbitrary local file paths).
- **Strict permissive licensing**: MIT codebase; zero GPL-3.0 dependencies.
- **Bilingual & theming**: `zh-CN` and `en` UI copy; Light, Dark, and Follow System themes.
- **Deferred scope**: Vertical scrolling capture (`32,768 px` cap) and built-in MCP server are Phase 3 roadmap items (MCP settings UI is included in the prototype).

## Evidence on Hand

- Product direction overview: `PROJECT-OVERVIEW.md`
- Frozen requirements & architecture specification (Q1–Q29): `docs/research/feasibility-and-requirements-plan.md`
- External crate & protocol survey: `docs/research/external-tech-survey.md`
- No existing UI code, screenshots, or marketing claims exist yet; all sample screenshots, OCR text, tables, code blocks, and API endpoints shown in prototypes must be realistic synthetic developer/knowledge-worker data (never fabricated commercial claims, user counts, or testimonials).

## Product Principles

1. **Fast path first, power on demand**: Keep post-capture actions effortless and compact; isolate heavy vector editing into its own window.
2. **Visible privacy boundaries**: Always distinguish local offline processing from remote AI requests and make redaction/send scope unmistakable.
3. **Ephemeral by default, pinnable by intent**: Leave no hidden capture history on disk, while letting users pin active editor or result windows when comparing.
4. **Native desktop precision**: Honor standard Windows desktop conventions, crisp keyboard ergonomics, and high-DPI pixel accuracy over decorative chrome.
5. **Re-run without re-capturing**: Keep the captured image alive in the active result window so switching recognition presets, models, or translation languages takes one click.

## Accessibility & Inclusion

- High-contrast text and interactive controls across Light and Dark themes (WCAG AA minimum), clear keyboard shortcut hints (`Kbd`), full Windows IMM32 IME support for Chinese text annotations, and non-color-only indicators for privacy/permission states (explicit badges and icons alongside color).

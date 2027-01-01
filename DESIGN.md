---
name: Vane-Snip
description: Hands-On Optimism — fresh, daylight-clear, radically minimal Windows 64-bit screenshot, annotation, local OCR, recognition, and translation utility.
colors:
  action-green: "#29CC57"
  action-green-ink: "#002107"
  black-ink: "#000000"
  dark-panel: "#141619"
  secondary-ink: "#666666"
  tertiary-ink: "#999999"
  canvas-white: "#FFFFFF"
  oatmeal: "#F5F3F1"
  oat-edge: "#E4E4E4"
  demo-sage: "#E7EEE2"
  sage-ink: "#1A7A3A"
  reassurance-aqua: "#EAF7F6"
  proof-ice: "#F0F8FA"
  aqua-ink: "#0B6B82"
  demo-peach: "#FFEDE0"
  peach-ink: "#B43414"
  switch-off: "#8B949B"
typography:
  headline:
    fontFamily: "Source Serif 4, Lora, Noto Serif SC, Georgia, serif"
    fontSize: "28px"
    fontWeight: 500
    lineHeight: 1.15
    letterSpacing: "-0.015em"
  feature-title:
    fontFamily: "DM Sans, Noto Sans SC, sans-serif"
    fontSize: "18px"
    fontWeight: 500
    lineHeight: 1.3
  body:
    fontFamily: "DM Sans, Noto Sans SC, sans-serif"
    fontSize: "15px"
    fontWeight: 400
    lineHeight: 1.5
  control:
    fontFamily: "DM Sans, Noto Sans SC, sans-serif"
    fontSize: "14px"
    fontWeight: 500
    lineHeight: 1.25
  caption:
    fontFamily: "DM Sans, Noto Sans SC, sans-serif"
    fontSize: "13px"
    fontWeight: 400
    lineHeight: 1.45
  mono:
    fontFamily: "JetBrains Mono, monospace"
    fontSize: "13px"
    fontWeight: 500
    lineHeight: 1.45
rounded:
  chip: "8px"
  inner-card: "16px"
  stage: "24px"
  showcase: "28px"
  capsule: "9999px"
spacing:
  xs: "8px"
  sm: "16px"
  md: "24px"
  lg: "32px"
components:
  pill-green:
    backgroundColor: "{colors.action-green}"
    textColor: "{colors.action-green-ink}"
    typography: "{typography.control}"
    rounded: "{rounded.capsule}"
    padding: "10px 20px"
  pill-white:
    backgroundColor: "{colors.canvas-white}"
    textColor: "{colors.black-ink}"
    typography: "{typography.control}"
    rounded: "{rounded.capsule}"
    padding: "9px 18px"
  pill-tab-active:
    backgroundColor: "{colors.black-ink}"
    textColor: "{colors.canvas-white}"
    typography: "{typography.control}"
    rounded: "{rounded.capsule}"
    padding: "10px 18px"
  stage-oat:
    backgroundColor: "{colors.oatmeal}"
    textColor: "{colors.black-ink}"
    rounded: "{rounded.showcase}"
    padding: "24px"
  stage-sage:
    backgroundColor: "{colors.demo-sage}"
    textColor: "{colors.black-ink}"
    rounded: "{rounded.showcase}"
    padding: "24px"
  stage-aqua:
    backgroundColor: "{colors.reassurance-aqua}"
    textColor: "{colors.black-ink}"
    rounded: "{rounded.showcase}"
    padding: "24px"
  pill-peach-risk:
    backgroundColor: "{colors.demo-peach}"
    textColor: "{colors.peach-ink}"
    typography: "{typography.caption}"
    rounded: "{rounded.capsule}"
    padding: "4px 12px"
---

# Design System: Vane-Snip

## Overview

**Creative North Star: "Hands-On Optimism — Fresh Minimal Desktop"**

Adapted directly from `brilliant.org-DESIGN.md` for Vane-Snip's Windows 64-bit desktop screenshot, annotation, local OCR, recognition, and translation utility. Pure White (`#FFFFFF`) and Warm Oatmeal (`#F5F3F1`) dominate every window, paired with bookish contemporary serif headlines (`Source Serif 4` / `Lora` / `Noto Serif SC`), unshowy geometric sans UI (`DM Sans` / `Noto Sans SC`), buoyant **Action Green (`#29CC57`)** primary pills, crisp **Black Ink (`#000000`)** active showcase tabs, and restrained pastel demonstration stages (`#E7EEE2` Sage, `#EAF7F6` Aqua, `#F0F8FA` Ice, `#FFEDE0` Peach).

Every window maintains Vane-Snip's strict **Anti-Button-Stacking** minimalism: single-row pure-white headers (max 3–4 visible primary actions), a floating bottom editor tool dock over an ultra-subtle fading isometric diamond floor, thin `1px solid #E4E4E4` edges, and progressive-disclosure dropdowns.

**Key Characteristics:**
- Daylight-fresh Pure White and Warm Oatmeal canvases framed by thin `1px #E4E4E4` Oat Edge borders.
- Buoyant Action Green (`#29CC57`) focused strictly on primary calls to action, capture selection bounds, ON toggle switches, and download progress—never flooding whole backgrounds.
- Bookish Medium-weight serif page titles paired with clean geometric sans reading copy and zero uppercase eyebrows.
- Purposeful pastel stages: Demonstration Sage (`#E7EEE2`) for local offline OCR and comparison tables, Reassurance Aqua (`#EAF7F6`) for MCP security and translated reading output, and Demonstration Peach (`#FFEDE0`) for remote AI and high-risk warnings.

## UI control labeling

应用界面中的按钮、选项等控件，如果可以用用户能够理解的图标表达其含义，应尽可能仅使用图标，不添加额外的可见界面文字。图标可以保留鼠标悬停提示，用于说明操作名称或含义。

新增或修改界面时均遵循此原则；如果图标本身不足以清晰表达含义，则保留必要的文字标签。

## Colors

White and oatmeal keep the workbench calm and breathable; Action Green powers primary conversion; soft pastel stages separate local offline, translation/privacy reassurance, and remote/high-risk zones cleanly.

### Primary
- **Action Green** (`#29CC57`): Buoyant primary pill CTAs (`识别 ▾`, `脱敏并识别 ▾`, `复制 Markdown ▾`, `复制译文`, `立即截图`), capture selection border & 8 handles, ON toggle switches, and ONNX download progress bar.

### Secondary
- **Black Ink** (`#000000`) & **Dark Panel** (`#141619`): Active Showcase Tab pills (left sidebar active state, active `已钉住` pill, active editor cursor tool), compact secondary actions (`+ 添加模型`, `重译`), syntax-highlighted Rust code stage, and local MCP connection band.

### Tertiary (Pastel Demonstration Stages)
- **Demonstration Sage** (`#E7EEE2`, ink `#1A7A3A`): Local offline OCR stage, GFM table showcase shell, and `本地离线` / `默认使用 · 已校验` pills.
- **Reassurance Aqua** (`#EAF7F6`) & **Proof Ice** (`#F0F8FA`, ink `#0B6B82`): MCP privacy-reassurance permission chamber, right translation reading pane, LaTeX formula bar, and `双栏对照` / `Claude 远程视觉` / `人工确认` pills.
- **Demonstration Peach** (`#FFEDE0`, ink `#B43414`): Active OCR paragraph highlight, `远程 AI` / `DPAPI 加密 · 远程` pills, and high-risk MCP warning pills (`高敏 · 托盘提醒`, `高敏 · 外发付费`).

### Neutral
- **Pure White** (`#FFFFFF`): Dominant window canvas, inner working cards inside pastel stages, white outlined pill buttons, and reversed controls on dark bands.
- **Warm Oatmeal** (`#F5F3F1`): Model routing showcase shell, editor workbench canvas (with ultra-subtle fading isometric floor), language switcher pill, and collapsible source strip.
- **Secondary Ink** (`#666666`) & **Tertiary Ink** (`#999999`): Explanatory body copy and subtle metadata.
- **Oat Edge** (`#E4E4E4`): Crisp 1px hairline borders on white pill controls, cards, and showcase shells.
- **Switch OFF Slate** (`#8B949B`): Clearly perceptible medium-slate OFF switch track (≥3:1 non-text contrast on Aqua).

### Named Rules
**The Action-Green Concentration Rule.** Concentrate `#29CC57` in primary actions, selection handles, ON switches, and small active cues—never flood whole backgrounds with saturated green.

**The Bookish-Serif + Clean-Sans Rule.** Reserve `Source Serif 4 / Lora / Noto Serif SC` (Medium 500) for window/section titles and `DM Sans / Noto Sans SC` (Regular 400 / Medium 500) for concrete UI controls and explanations—never turn every heading into the same heavy sans weight.

## Typography

**Headlines:** Source Serif 4 / Lora + Noto Serif SC (Medium 500, `28px`/`1.15`, `-0.015em` tracking)
**UI & Body:** DM Sans + Noto Sans SC (Regular 400 `15px`/`1.5` reading; Medium 500 `14px`/`1.25` pill controls)
**Code & Measurements:** JetBrains Mono (Medium 500 `13px`/`1.45`, tabular numerals)

## Layout

Airy desktop proportions (`1280×1024` / `1440×900`) built on an 8px spacing scale (`8px` tab gaps, `16px` paragraph/action gaps, `24px` stage padding, `32px` outer canvas breathing room):
- Single calm Pure White header (`48px–56px`, max 3–4 visible controls, `1px solid #E4E4E4` bottom rule).
- Centered floating white 6-tool dock over the Warm Oatmeal isometric workbench in the Image Editor.
- Calm 220px Pure White Settings rail with buoyant Action Green single-line `立即截图` pill and Black Ink active Showcase Tab.
- Baseline-locked 50/50 split translation workspace (Pure White left + Reassurance Aqua right with subtle center resize grip).

## Elevation & Depth

Surfaces stay flat and crisp using `1px solid #E4E4E4` edges and pastel backplates (`#F5F3F1`, `#E7EEE2`, `#EAF7F6`). Soft buoyant shadows (`0 4px 7px rgba(0,0,0,0.05)` / `0 4px 14px rgba(0,0,0,0.08)`) appear only on primary conversion pills, floating capture bars, dropdown popovers, and the floating editor dock.

## Shapes

- **Pills & Controls (`9999px`)**: All actions, floating bars, active Showcase Tabs, status tags, and switches.
- **Showcase Shells (`24px–28px`)**: Outer Warm Oatmeal, Demonstration Sage, Reassurance Aqua, and Dark Ink chambers.
- **Inner Work Cards (`16px`)**: Clean Pure White tables, highlighted OCR/translation paragraphs, and active OCR rows nested cleanly inside pastel shells.

## Components

- **Action Green Primary Pill (`#29CC57`)**: Buoyant deep forest-ink (`#002107`) text conversion capsule (9.5:1 WCAG AAA contrast) with faint `0 4px 7px rgba(0,0,0,0.05)` lift.
- **White Outlined Pill (`#FFFFFF` + `1px #E4E4E4`)**: Quiet secondary route for `复制`, `导出 ▾`, `切换预设 ▾`, `导入离线包`.
- **Black Showcase Tab Pill (`#000000`)**: Active state for left sidebar navigation, `已钉住` pill, and active floating dock tool.
- **Warm Oatmeal Isometric Workbench**: Subtle 30°/150° fading diamond hairline grid anchoring the Image Editor's centered screenshot stage.

## Do's and Don'ts

### Do:
- **Do** keep Pure White and Warm Oatmeal as the dominant canvas so pastel stages and Action Green feel airy and fresh.
- **Do** pair serif section titles with clean sans controls and zero uppercase eyebrows.
- **Do** keep every window header to one calm row with at most 3–4 primary controls.
- **Do** keep OFF switches at clearly perceptible contrast (`#8B949B` slate with white thumb) on Reassurance Aqua panels.

### Don't:
- **Don't** cover large backgrounds in saturated green or stack heavy drop shadows on pastel cards.
- **Don't** add double-stacked toolbars or permanent cluttered inspector panels.
- **Don't** reuse Brilliant or Koji names, logos, mascots, or educational claims.

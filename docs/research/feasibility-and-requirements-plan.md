# Vane-Snip 技术可行性评估与产品需求规划报告（决策定稿版）

> **评估与定稿日期**：2026-12-28  
> **核查基准**：本报告所有外部技术栈、协议版本、Rust crate 元数据、SDK 现状与许可证均对照一手资料（官方 GitHub 仓库、`Cargo.toml`、`LICENSE`、crates.io 注册表、`gpui-kit.com` 官方组件文档及 MCP 官方规范文档）核实，详见配套外部技术核验附录 [external-tech-survey.md](file:///C:/Users/inthe/IdeaProjects/Vane-Snip/docs/research/external-tech-survey.md)；所有本地复用结论均直接核查自本机仓库 [PROJECT-OVERVIEW.md](file:///C:/Users/inthe/IdeaProjects/Vane-Snip/PROJECT-OVERVIEW.md) 与 `C:/Users/inthe/IdeaProjects/lexique/` 源码。  
> **信息标注约定**：文中严格区分 **`[产品需求]`**、**`[已确认决策]`**（经 `Q1`–`Q29` 逐项拍板冻结）、**`[已核实事实 / 技术建议]`** 与 **`[未经验证的假设 / 待原型验证]`**，不将尚未实机验证的运行表现写为既成事实。

---

## 目录

1. [可行性结论](#1-可行性结论)
2. [需求整理（已冻结规格）](#2-需求整理已冻结规格)
3. [技术方案、GPUI Kit 组件映射与复用建议（含 Lexique 专项评估）](#3-技术方案gpui-kit-组件映射与复用建议)
4. [已锁定决策台账与剩余待原型验证风险](#4-已锁定决策台账与剩余待原型验证风险)
5. [分阶段实施规划](#5-分阶段实施规划)
6. [架构建议](#6-架构建议)
7. [工作量评估](#7-工作量评估)
8. [一手参考来源汇总](#8-一手参考来源汇总)

---

## 1. 可行性结论

### 1.1 整体可行性判定

- **`[已核实事实 / 技术建议]` 整体结论：技术路线完全可行。采用 `GPUI 0.3.0` + `GPUI Kit 1.2.0` + 纯 Rust 分层架构，配合从本地 `lexique` 抽取的成熟后端模块，可在严格满足“轻量高效、仅 64 位、不随安装包内置任何 AI/ML 模型”约束的前提下高质量交付；高复杂度的“滚动截长图”已确认为后置阶段专项攻坚，不阻塞 MVP 核心闭环。**
- **四大可行性支撑事实**：
  1. **GPUI 与 GPUI Kit 已成熟并覆盖 90%+ 界面组件**：Zed 官方已独立发布 **`gpui = "0.3.0"`**（[`zed-industries/gpui`](https://github.com/zed-industries/gpui)，2026-12-09，**`Apache-2.0`**），Windows 端采用原生 Direct3D 11 + DirectComposition + DirectWrite + IMM32 中文输入法 + Per-Monitor DPI；Longbridge 官方 **`gpui-kit = "1.2.0"`**（[`longbridge/gpui-kit`](https://github.com/longbridge/gpui-kit)，2026-12-28，**`Apache-2.0`**，锁定 `gpui = "=0.3.0"`）直接提供分割按钮 `DropdownButton`、Markdown/GFM 表格渲染器 `TextView`、纯 Rust ~200 语言代码高亮 `syntect`、多页设置骨架 `Settings`、颜色选择器 `ColorPicker`、双栏分割 `Resizable` 以及撤销历史栈 `UndoHistory`。
  2. **“先轻量菜单分流、按需进独立编辑器”大幅降低交互负担**：按 **`[已确认决策 Q4/Q14]`**，完成框选后仅在选区旁弹出轻量快捷菜单（支持一键复制、保存、或通过 `DropdownButton` 直接提交识别/截图翻译），仅在用户确实需要标注或打码时才点击“编辑”进入独立图片编辑器窗口——既契合高频免标注快速识别，又让复杂矢量二次编辑（`Q6`）在独立标准窗口内稳健运行。
  3. **本地 `lexique` 仓库提供高复用 MIT 纯 Rust 资产**：实地核查确认 `C:/Users/inthe/IdeaProjects/lexique`（**`MIT`**，[LICENSE](file:///C:/Users/inthe/IdeaProjects/lexique/LICENSE)）已具备**零内置模型**的 `ort 2.0.0-rc.15`（`load-dynamic`）动态加载 ONNX 推理管线、断点续传/ZIP 导入模型管理器、带防注入护栏的 AI 视觉识别、OpenAI 兼容流式客户端、DeepL/免凭据翻译及 Windows DPAPI 凭据加密存储。
  4. **内置 MCP 服务具备官方 SDK 支撑**：官方 Rust MCP SDK **`rmcp = "3.17.1"`**（[`modelcontextprotocol/rust-sdk`](https://github.com/modelcontextprotocol/rust-sdk)，2026-12-28，**`Apache-2.0`**）支持最新稳定版 **`2026-07-28`** 规范并自动向下兼容 `2025-11-25` / `2024-11-05`，在后台双线程 Tokio 运行时中通过 `async-channel` 与 GPUI 主线程无缝协作。

### 1.2 已锁定的关键前提（`[已确认决策]`）

1. **平台与架构边界（`Q2, Q12`）**：**仅支持 64 位架构（无需考虑 32 位）**；MVP 至 V1.0 聚焦 **Windows 10 2004 (Build 19041) x64 及以上**（重点优化 Windows 11 x64），核心 crate 保留跨平台 trait，macOS 64 位作为后续版本扩展，暂不支持 Linux。
2. **开源许可与 GPL 隔离红线（`Q1`）**：自有源码采用 **`MIT`** 许可，所有依赖严格限定在 `MIT / Apache-2.0 / BSD-3-Clause / ISC` 等宽松许可范围；**严禁复制或引入任何 `GPL-3.0` 代码**（如 `zed-industries/zed/crates/ui` 与 `mg-chao/snow-shot` 的 GPL 目录）。
3. **零内置模型离线基线（`Q7, Q17`）**：安装包不附带任何机器学习权重或大型推理动态库；断网首装由 `rqrr`（二维码）与 `Windows.Media.Ocr`（系统原生 OCR，依赖系统已安装对应语言包）提供开箱即用能力，高精度多语种识别由用户按需下载或离线 ZIP 导入 `Vane-Snip` 独立托管的 ONNX 运行库与 PP-OCRv4/v5 模型包。

### 1.3 最需要优先原型验证（Phase 0 Spikes）的 5 个技术点

以下运行表现属于 **`[未经验证的假设 / 待原型验证]`**，必须在正式铺开业务开发前通过实机探针逐一闭环：

| 优先级 | 待原型验证技术点 | 实机验证目标与判定标准 | 备选与兜底方案 |
| :--- | :--- | :--- | :--- |
| **P0** | **Windows 双屏混合 DPI 冻结覆盖层与轻量快捷菜单定位** | 在异构缩放双屏（如主屏 4K 150% + 副屏 1080p 100%，含副屏负坐标 `x < 0`）上，验证每屏独立 GPUI `WindowKind::PopUp` 无边框置顶覆盖窗协同框选、`DWMWA_EXTENDED_FRAME_BOUNDS` 窗口高亮吸附及 `DropdownButton` 菜单边界避让零像素偏移。 | 锁定每显示器独立无边框覆盖窗共享同一捕获会话状态，所有裁剪严格按物理像素执行。 |
| **P0** | **GPUI 独立编辑器矢量画布与离屏原始物理分辨率导出对齐** | 验证在 150%/200% DPI 下，独立编辑器内二次移动/缩放后的矩形、箭头、荧光笔及带中文 IME 的文字标注，经 `tiny-skia` + `cosmic-text` + `image` 在原始物理像素位图上离屏重放导出后，位置、字号与色彩混合误差 < 1–2 px。 | 画布图元统一采用原始截图物理像素坐标系存储，GPUI 画布仅施加视图缩放变换（View Transform）。 |
| **P1** | **特定窗口未遮挡缓冲区直采兼容性** | 实测 `PrintWindow(PW_RENDERFULLCONTENT)` 与 Windows 11 无黄框 `Windows.Graphics.Capture` 在浏览器、VS Code、终端、WPF/WinUI、微信等常见桌面窗口被半遮挡时的完整图像直采成功率。 | 检测到全黑/空白帧或 API 返回失败时，自动无感回退至冻结桌面快照按窗口可视边界裁剪（`Q26`）。 |
| **P1** | **Windows GUI 子系统下的内置 MCP 双传输单实例桥接** | 验证 `#![windows_subsystem = "windows"]` 常驻托盘进程同时支持 `127.0.0.1` `StreamableHttpService` 与 `vane-snip.exe --mcp-stdio` 转发时，`stdout` 零杂讯污染且不产生重复托盘图标。 | 若单二进制双模式在某些宿主下存在句柄冲突，可拆出极轻量无窗口代理二进制 `vane-snip-mcp.exe` 转发至主进程命名管道/本地回环端口。 |
| **P2** | **本地 ONNX 真实权重（CPU + DirectML）推理与空闲卸载；以及 Phase 3 滚动长图拼接** | ① 实测 `onnxruntime`（含 DirectML GPU 加速）+ PP-OCRv4/v5 真实模型包识别耗时、准确率与 10 分钟空闲释放内存回落；② Phase 3 前实测 GPUI `HWND` `WDA_EXCLUDEFROMCAPTURE` + 滚轮穿透 + 纯 Rust 纵向拼接良率。 | DirectML 初始化失败自动回退 CPU；滚动长图遇管理员窗口 UIPI 拦截或重复纯色背景失配时保留已拼接片段并引导手动慢速滚动（`Q24`）。 |

---

## 2. 需求整理（已冻结规格）

### 2.1 模块一：截图与轻量快捷菜单（Screen Capture & Quick Action Menu）

- **`[产品需求]` & `[已确认决策]`**：
  1. **全屏截图（`Q15`）**：多显示器下默认截取**当前鼠标光标所在的单个显示器**，给出短暂边框高亮反馈并弹出轻量快捷操作菜单（设置页支持切换为“截取所有显示器完整虚拟桌面”，或配置为“静默直接复制/保存并弹托盘提示”）。
  2. **鼠标框选区域截图（`Q4, Q14`）**：冻结屏幕画面，支持拖拽框选、8 控制点微调选区、像素级放大镜（显示坐标与色值）与选区像素宽高提示。
  3. **选中特定窗口截图（`Q26`）**：移动鼠标自动吸附顶层可见窗口精确可视边界（剔除透明缩放阴影边框与隐藏虚拟桌面窗口）；确认截取时**优先直采目标窗口自身未遮挡完整画面**，不兼容窗口自动回退屏幕可见区域裁剪。
  4. **截图完成后的轻量快捷操作菜单（`Q4, Q14`）**：完成框选/选窗后**不直接展开重型原地标注工具栏**，仅弹出紧凑操作条：
     - **复制**（或 `Enter` / 双击选区）：写入剪贴板并退出遮罩；
     - **保存**：按默认路径模板保存（或另存为 PNG / JPEG / WebP）并退出遮罩；
     - **识别（`DropdownButton` 分割按钮）**：主按钮一键按默认预设（默认推荐“自动判断内容”，可配固定预设或上次使用项）关闭遮罩并打开独立识别结果窗口流式输出；右侧下拉小箭头可当场指定 **7 类识别任务之一、自定义提示词或“截图翻译”** 直接提交；
     - **编辑**：关闭全屏遮罩，将原图载入**独立图片编辑器窗口**；
     - **取消**（`Esc` / 右键）：放弃本次截图。
  5. **滚动截长图（`Q5, Q24`，排入 Phase 3 / V1.1）**：支持**手动滚动**与**自动滚动**；仅限**垂直（纵向）滚动拼接**，单张物理高度硬上限默认 **`32,768 px`**；遇管理员窗口 UIPI 拦截或连续帧失配时**保留已成功拼接的前半段图像**，提示切换手动慢速滚动或直接导出已有部分。
- **输入 / 输出**：
  - *输入*：全局快捷键、托盘菜单、主窗口按钮或受控 MCP 请求；屏幕/窗口帧缓冲与鼠键输入。
  - *输出*：原始物理像素 `Arc<RgbaImage>` + 源屏幕 DPI 与坐标元数据。

### 2.2 模块二：独立图片编辑器与送模脱敏（Standalone Image Editor）

- **`[产品需求]` & `[已确认决策]`**：
  1. **6 类标注与脱敏工具**：矩形框、箭头、自由画笔、荧光笔（独立图层渲染，单笔自相交不重复加深）、文字标注（支持多语种与中文输入法 IME）、马赛克／局部模糊。
  2. **矢量对象二次编辑与撤销重做（`Q6`）**：已绘制的矩形、箭头、画笔、荧光笔和文字在导出前均保留为独立矢量/文本对象，支持**二次点击选中、拖拽移动、调整尺寸/端点、修改颜色与字号**；马赛克/局部模糊作为有序滤镜图层节点参与重放；全部新建、修改与删除均接入 `Undo / Redo`。
  3. **高分导出与送模安全合成规则（`Q16`）**：
     - 复制到剪贴板或导出文件（PNG / JPEG / WebP）均按**原始截图物理像素分辨率**离屏光栅化合成；
     - 在编辑器内点击“识别 / 发送给大模型”时：**马赛克与局部模糊层强制不可逆烤入像素底图**（严禁任何配置绕过）；**可见标注层（红框、箭头、文字等）默认一并合成发送**（便于圈选重点向模型提问），同时在提交栏旁提供 **“忽略可见标注（仅发送脱敏底图）”** 勾选项。
  4. **窗口复用与“钉住”（`Q27`）**：编辑器窗口默认单窗刷新复用；点击右上角**“钉住（置顶保留）”**后，下次截图进入编辑时将另开新窗口，支持多图保留对比。

### 2.3 模块三：翻译与双路径 OCR（Translation & Zero-Bundle OCR）

- **`[产品需求]` & `[已确认决策]`**：
  1. **双路径零内置模型 OCR（`Q7, Q17, Q29`）**：
     - *本地层级 1（开箱即用默认兜底）*：Windows 原生 `Windows.Media.Ocr`（0 KB 安装增量）；
     - *本地层级 2（按需高精度多语种包）*：由 `Vane-Snip` Release 独立托管版本化 `manifest.json` 与 PP-OCRv4/v5 模型包（首批提供 **`ch` 中英混排** 与 **`latin` 英文/拉丁语系** 的 `mobile` / `server` 档位）及 `onnxruntime` 动态库，支持断点续传下载、**自定义镜像 Base URL**、**本地离线 ZIP 导入**、SHA-256 校验、空闲自动卸载及可选 **Windows DirectML GPU 加速**；
     - *远程路径*：调用用户配置的多模态大模型接口提取文字（**不移植**腾讯云专用商业 OCR）。
  2. **多渠道文本翻译与截图直译流（`Q8, Q28`）**：
     - 支持输入文本翻译与截图/图片文字识别后翻译；
     - 翻译渠道同时支持：**用户配置的大模型服务**、**DeepL 官方 API** 以及**免凭据 Microsoft / Google 快速翻译**（通用多语种）；
     - **“截图翻译”直达交互（`Q28`）**：触发截图翻译后，默认自动串联“当前激活 OCR 提字 -> 立即调用默认翻译渠道”，在结果窗口通过 `Resizable` 双栏展示**可编辑的 OCR 原文**与**译文**（修改原文可一键重译；设置中可选切换为多模态大模型看图一步直译）。

### 2.4 模块四：截图内容识别与自动判断（Content Recognition & Presets）

- **`[产品需求]` & `[已确认决策]`**：
  1. **7 类内置识别任务**：① 提取普通文字；② 提取表格并输出 GFM Markdown 表格；③ 提取 LaTeX 公式（`$...$` / `$$...$$`）；④ 提取代码（保留缩进与语言标签）；⑤ 提取并整理列表内容（如日程/待办）；⑥ 识别二维码并解析内容；⑦ 识别图片中的问题并调用大模型生成回答。
  2. **提示词体系**：每种识别类型内置**可编辑的默认提示词（支持一键恢复出厂默认）**，并支持用户新增、命名、编辑、删除**自定义提示词预设**；所有大模型请求强制包裹不可覆盖的防提示词注入系统护栏（System Prompt Guard）。
  3. **“自动判断内容”两级流水线与纠偏（`Q18`）**：
     - *第 1 步（< 15 ms 本地零成本预检）*：`rqrr` 原图灰度 + 反色灰度双通道扫描二维码；命中即刻展示解码结果（对 `http/https` URL 提供复制与手动打开按钮，禁止自动执行任何 URI），并附“继续识别图中其他文字/交由 AI 处理”入口；
     - *第 2 步（单次流式路由 / 离线回退）*：未命中二维码时，若已配置视觉大模型则仅发 **1 次**多模态流式请求（首行解析 `TYPE=<类型>` 标签后流式输出正文，标签缺失时优雅回退展示原文）；若未配置视觉大模型则自动降级调用本地离线 OCR 提取普通文字；
     - *免重截屏重跑*：结果窗口存活期间保留当前图像内存缓存，顶部随时改选任意识别类型、自定义提示词或模型即可立即重跑。
  4. **结果展示、渲染边界与无痕生命周期（`Q9, Q21, Q27`）**：
     - 采用 `gpui-kit` 的 `TextView`（原生 Markdown 与 GFM 表格预览）+ `syntect`（~200 语言纯 Rust 代码高亮）+ 多格式一键复制（Markdown / LaTeX / 可直接粘贴 Excel 的 TSV），**不自研复杂 LaTeX 数学公式图形排版器**；
     - 结果窗口默认单窗刷新复用，支持右上角**“钉住”**开启多窗对比；
     - **零历史落盘（`Q21`）**：截图与识别结果不自动写入磁盘历史库，关闭窗口即释放图像与文本内存。

### 2.5 模块五：快捷键、模型服务配置与本地存储（Shortcuts, Providers & Storage）

- **`[产品需求]` & `[已确认决策]`**：
  1. **分层快捷键（`Q22`）**：
     - *后台全局快捷键*：覆盖全屏、区域、特定窗口、滚动长图、截图直接识别、截图直接翻译、唤起主窗口；支持修饰键组合及单键 `PrintScreen` / `F1`–`F12`，遇到系统或其他软件占用冲突时在设置页可视化报错，不阻塞应用运行；
     - *窗口内局部快捷键*：编辑器工具切换、`Undo/Redo`、保存、复制、关闭等仅在对应窗口聚焦时通过 GPUI `KeyContext` 生效，文字输入态自动屏蔽单键热键。
  2. **4 类大模型协议与 3 槽位路由（`Q10, Q19, Q20`）**：
     - 支持多组服务商 Profile（名称、协议类型、API Key、自定义 Base URL、默认模型名、超时与视觉能力探测），协议范围精确锁定为 **OpenAI 官方、Anthropic Claude 官方、Google Gemini 官方、通用 OpenAI 兼容接口（含本机免密 `localhost`/`127.0.0.1` Ollama / LM Studio / vLLM）**，不含网页订阅 OAuth 与云厂商 IAM；
     - 支持按 **3 个任务槽位**（① 文本翻译、② 视觉内容识别、③ 图片问答与自定义提示词）独立指定默认服务/模型。
  3. **目录、SQLite 配置库、DPAPI 凭据与国际化（`Q13, Q25, Q29`）**：
     - 支持同级 `VaneSnip-data/`（首期优先交付 64 位免安装便携 ZIP）与 `%LOCALAPPDATA%\VaneSnip\` 双模数据目录；
     - 非敏感配置、Profile 元数据与提示词模板存入 **`rusqlite`（bundled SQLite）** 以便后续功能演进；API Key 与 Token 严格隔离存入 **Windows DPAPI** 加密文件；
     - 内置 **简体中文（`zh-CN`）+ English（`en`）** 双语界面与 `gpui-kit` 标准**浅色 / 深色 / 跟随系统**主题；托盘主窗口仅承载“纯文本/导入本地图片翻译与识别”及“设置中心”。

### 2.6 模块六：内置 MCP 服务（Built-in MCP Server）

- **`[产品需求]` & `[已确认决策 Q11, Q23]`**：
  1. **协议基准**：针对“MCP 2.0”业界表述歧义，明确依据官方最新稳定规范 **`2026-07-28`**（无状态请求级 `_meta`、`server/discover`、多轮往返请求 MRTR），并通过官方 `rmcp 3.17.1` 自动向下兼容 **`2025-11-25` / `2024-11-05`** 客户端。
  2. **双传输单实例运行方式**：常驻托盘进程在用户开启 MCP 后监听本地 **`127.0.0.1:<port>/mcp`**（Streamable HTTP，强制校验随机 Bearer Token 与 `Host`/`Origin` 头）；同时提供 **`vane-snip.exe --mcp-stdio`** 轻量无窗口代理模式转发至常驻进程，设置页支持一键复制主流 Agent 宿主配置 JSON。
  3. **5 工具分级权限与文件安全边界**：
     - **出厂总开关默认关闭**；
     - *开启 MCP 后默认启用*：`interactive_snip`（唤起桌面由用户手动框选［可进编辑器打码/画框］确认后返回给 Agent）、`ocr_image`（对传入 Base64 图片执行本地离线 OCR）、`decode_qr`（对传入 Base64 图片解析二维码）；
     - *高敏默认关闭（需单独二次勾选 + 调用时托盘实时通知）*：`capture_screen`（后台静默截屏/截窗）、`recognize_with_preset`（调用用户配置的外部付费视觉大模型）；
     - *文件隔离*：外部图片入参统一采用 **Base64 字节数据**，不开放任意本地磁盘路径读取。

---

## 3. 技术方案、GPUI Kit 组件映射与复用建议

### 3.1 GPUI 0.3.0 + GPUI Kit 1.2.0 组件级映射方案

经核查 [`https://gpui-kit.com/component/`](https://gpui-kit.com/component/) 与 [`longbridge/gpui-kit` `v1.2.0` 源码](https://github.com/longbridge/gpui-kit/tree/main/crates/component/src)，推荐开启 `gpui-kit` 默认 `gpui-pre`（官方 `gpui = "=0.3.0"`）与 `gpui-component` 的 **`syntect`** 特性（纯 Rust ~200 语言代码高亮，免除编译 35 个 C 语言 `tree-sitter` 语法库），各窗口直接复用如下组件：

| 窗口 / 交互表面 | 直接复用的 `gpui-kit 1.2.0` 组件 | 需自研的少量 GPUI 自定义元素 |
| :--- | :--- | :--- |
| **1. 全屏捕获覆盖层与轻量快捷菜单** | `Toolbar`、`Button`、**`DropdownButton`**（分割按钮：左键一键默认识别，右箭头弹出 7 类识别与截图翻译菜单）、`PopupMenu` / `Menu`、`Tooltip`、`Kbd` | 冻结屏幕纹理绘制、选区遮罩与 8 控制点拖拽手柄、像素级坐标/色值放大镜（基于 `gpui::canvas`） |
| **2. 独立图片编辑器窗口** | `TitleBar`（含右上角“钉住” `Toggle`）+ `WindowBorder`、`Toolbar`、`Toggle`（6 类标注工具切换）、`ColorPicker`、`Slider`（线宽/模糊度）、`NumberInput`（字号）、`Input` / `Textarea`（画布内文字输入，原生 IMM32 IME）、`Checkbox`（忽略可见标注）、`DropdownButton`（送模识别）、**`UndoHistory`** (`history.rs`) | 锚定原始物理像素坐标系的矢量图元（矩形/箭头/贝塞尔画笔/荧光笔/文字框/滤镜节点）命中测试与变换手柄画布（基于 `gpui::canvas`） |
| **3. 独立识别与翻译结果窗口** | `TitleBar`（含“钉住” `Toggle`）、`Badge` / `Tag`（展示判定类型与引擎/降级状态）、`Select` / `Combobox`（免重截屏切预设/模型/语种）、`Resizable`（原文/译文可拖拽双栏）、**`TextView`**（内置 `markdown(...)` AST 与 GFM `TableData` 表格渲染）、**`Editor` / `Textarea`**（配 `syntect` 代码高亮）、`Tabs`（预览/源码切换）、`Clipboard`（一键复制）、`Spinner` / `Shimmer`、`Alert` | 无需自研复杂排版控件（仅封装 TSV / `$...$` 公式包裹格式转换器写入 `arboard` / `Clipboard`） |
| **4. 托盘与设置/翻译主窗口** | **`Settings`**（`SettingPage` / `SettingGroup` / `SettingItem` / `SettingField` 多页分组设置骨架）、`Sidebar`、`Form`、`InputGroup`、`Switch`、`Radio`、`Table` / `List`（Profile、提示词与 MCP 权限表）、`Progress`（ONNX 下载进度条）、`Dialog` / `AlertDialog`、`Notification`、`Theme` + `NativeMenu`（配合 `tray-icon 0.29.0` 与 `rust-i18n 4.2.4`） | 聚焦按键捕获的快捷键录制输入框（约 50 行，监听 `KeyDownEvent` 并用 `Kbd` 渲染徽章） |

---

### 3.2 本地项目 `C:\Users\inthe\IdeaProjects\lexique\` 核查结论与抽取清单

按 **`[已确认决策 Q3, Q7, Q8, Q13, Q17, Q25]`**，初期按固定 Git Commit 快照从 `lexique`（`MIT`）抽取纯 Rust 代码到 `Vane-Snip` 独立 crate 中，保留原 MIT 版权头与来源 commit 记录：

| 来源模块（`C:/Users/inthe/IdeaProjects/lexique/`） | 处置决策 | 抽取后的具体适配动作 |
| :--- | :--- | :--- |
| [ocr/onnx_local.rs](file:///C:/Users/inthe/IdeaProjects/lexique/apps/desktop/src-tauri/src/ocr/onnx_local.rs) + [ocr/onnx_pipeline.rs](file:///C:/Users/inthe/IdeaProjects/lexique/apps/desktop/src-tauri/src/ocr/onnx_pipeline.rs) | **抽取复用** | 接入 `Vane-Snip` 自有 SQLite 配置结构；在 `ort = "=2.0.0-rc.15"` `load-dynamic` 基础上增加可选 **Windows DirectML Execution Provider**（失败自动回退 CPU）。 |
| [ocr/model_manager.rs](file:///C:/Users/inthe/IdeaProjects/lexique/apps/desktop/src-tauri/src/ocr/model_manager.rs) + `ocr/model_manager/*` + `scripts/package_ocr_onnx.py` | **抽取复用** | 默认清单 URL 指向 `Vane-Snip` GitHub Release（首批托管 `ch` 与 `latin` 的 `mobile`/`server` 包），开放用户自定义镜像 Base URL，保留 HTTP `Range` 断点续传、SHA-256 校验与离线 ZIP 导入；去掉 `REQUIRED_FRENCH_CHARS` 法语强校验。 |
| [ocr/preprocess.rs](file:///C:/Users/inthe/IdeaProjects/lexique/apps/desktop/src-tauri/src/ocr/preprocess.rs) + [ocr/postprocess.rs](file:///C:/Users/inthe/IdeaProjects/lexique/apps/desktop/src-tauri/src/ocr/postprocess.rs) + [ocr/manager.rs](file:///C:/Users/inthe/IdeaProjects/lexique/apps/desktop/src-tauri/src/ocr/manager.rs) | **抽取复用** | 删除 `WebWorker` (`tesseract.js`) 与 `TencentCloud` 分支，新增 `WindowsMediaOcr` 默认离线兜底分支（预留未来 macOS [ocr/apple_vision.rs](file:///C:/Users/inthe/IdeaProjects/lexique/apps/desktop/src-tauri/src/ocr/apple_vision.rs) 接口）；调高单次文本截断上限以适配整屏代码/表格。 |
| [ocr/ai_vision.rs](file:///C:/Users/inthe/IdeaProjects/lexique/apps/desktop/src-tauri/src/ocr/ai_vision.rs) | **抽取并扩展** | 保留 `SYSTEM_PROMPT_GUARD` 防注入护栏、JPEG 有界缩放白底合成与 64×32 `OK` PNG 视觉测试；将 4 类硬编码预设扩展为 7 类可编辑默认提示词 + 用户自定义提示词 + 单次流式 `TYPE=<...>` 自动分类解析器。 |
| [llm/mod.rs](file:///C:/Users/inthe/IdeaProjects/lexique/apps/desktop/src-tauri/src/llm/mod.rs) + [llm/openai_compatible.rs](file:///C:/Users/inthe/IdeaProjects/lexique/apps/desktop/src-tauri/src/llm/openai_compatible.rs) | **抽取并扩展** | 保留 `LlmProvider` 抽象与 `OpenAiCompatibleProvider`（含本地回环免密 HTTP 白名单、远端 HTTPS 校验与 `<think>` 剥离，增加推理模型可选省略 `temperature` 兼容）；在其旁并列新增官方 `anthropic 0.5.0` SDK 适配器与 Gemini `reqwest 0.13` 适配器。 |
| [translation_credentials.rs](file:///C:/Users/inthe/IdeaProjects/lexique/apps/desktop/src-tauri/src/translation_credentials.rs) + [translation_store.rs](file:///C:/Users/inthe/IdeaProjects/lexique/apps/desktop/src-tauri/src/translation_store.rs) | **抽取复用** | 保留 Windows DPAPI 按槽位 Entropy 加密、`cap-std` 防符号链接原子写盘、损坏自动备份与 `zeroize` 清零；清理网盘 OAuth 与腾讯云槽位，新增 `ai_provider:<id>`、`deepl` 与 `mcp_bearer_token` 槽位。 |
| `translation_deepl.rs` / `translation_keyless.rs` / `translation_google.rs` / `translation_microsoft.rs` / [translation_openai.rs](file:///C:/Users/inthe/IdeaProjects/lexique/apps/desktop/src-tauri/src/translation_openai.rs) | **抽取并重构** | **彻底移除 `fr / zh-CN / en` 三语硬编码枚举与“源语言等于目标语言时强制改译法语”的规则**，重构为通用多语种（BCP-47 代码，如 `zh-CN`、`zh-TW`、`en`、`ja`、`ko`、`fr`、`de`、`es`、`ru` 等）。 |
| [ocr/tencent_cloud.rs](file:///C:/Users/inthe/IdeaProjects/lexique/apps/desktop/src-tauri/src/ocr/tencent_cloud.rs)、`crates/dictionary`、`crates/sync`、Tauri 窗口/命令层 | **明确舍弃** | 按 `Q17` 舍弃腾讯云专用 OCR；词典/FSRS/云同步与 Tauri WebView2 宿主层不引入。 |

---

### 3.3 核心第三方依赖选型定稿表（全部宽松开源许可）

| 领域 | 选定 Crate 与锁定版本建议 | SPDX 许可证 | 核心职责与注意事项 |
| :--- | :--- | :--- | :--- |
| **UI 引擎与组件** | `gpui = "=0.3.0"` + `gpui-kit = "1.2.0"` (`gpui-component` 开启 `syntect`) | `Apache-2.0` | Direct3D 11 渲染、窗口、布局、60+ 组件、Markdown/GFM 表格预览、~200 语言纯 Rust 高亮、`UndoHistory`。 |
| **国际化与托盘** | `rust-i18n = "4.2"` + `tray-icon = "0.29"` + `global-hotkey = "0.11"` | `MIT` / `MIT OR Apache-2.0` | `zh-CN`/`en` 双语编译期检查；Windows 系统托盘与后台全局快捷键（主线程初始化，支持 `PrintScreen`/`F1–F12`）。 |
| **屏幕与窗口采集** | `windows = "0.101"` + `xcap = "0.11"` + `windows-capture = "2.0"` (Phase 3) | `MIT` / `Apache-2.0` | GDI `BitBlt` 全屏极速快照、`DWMWA_EXTENDED_FRAME_BOUNDS` 窗口边界、`PrintWindow` / Win11 WGC 独立窗口直采、DXGI/WGC 滚动连续帧流。 |
| **离屏渲染与图像** | `tiny-skia = "0.12"` + `cosmic-text = "0.19"` + `image = "0.25"` + `arboard = "3.7"` | `BSD-3-Clause` / `MIT OR Apache-2.0` | 原始物理分辨率离屏矢量合成、独立层非叠黑荧光笔（注意预乘 Alpha 转换）、系统字体多语种/Emoji 文本光栅化、马赛克/局部模糊与剪贴板写入。 |
| **二维码与本地 OCR** | `rqrr = "0.11"` + `ort = "=2.0.0-rc.15"` (`load-dynamic`, `directml`) + `windows` (`Media_Ocr`) | `(MIT OR Apache-2.0) AND ISC` / `MIT OR Apache-2.0` | 毫秒级正反色双通道二维码解析；0 KB `Windows.Media.Ocr` 兜底；动态加载按需下载的 ONNX Runtime 与 PP-OCRv4/v5。 |
| **大模型与网络** | `anthropic = "0.5"` (`native-tls`) + `reqwest = "0.13"` (`native-tls`, `stream`, `system-proxy`) + `tokio = "1"` | `Apache-2.0` / `MIT OR Apache-2.0` | Claude 官方第一方 Rust SDK；OpenAI、OpenAI 兼容（含本机免密 Ollama）与 Gemini Developer API 共用 `reqwest 0.13` 流式客户端。 |
| **本地配置与安全** | `rusqlite = "0.38"` (`bundled`) + `cap-std = "4.0"` + `zeroize = "1.9"` | `MIT` / `Apache-2.0 WITH LLVM-exception` | SQLite 版本化配置与扩展表存储；DPAPI 防符号链接原子加密凭据槽位与内存密钥清零。 |
| **内置 MCP 服务** | `rmcp = "3.17"` (`transport-io`, `transport-streamable-http-server`, `transport-async-rw`) + `axum` / `hyper` | `Apache-2.0` / `MIT` | MCP `2026-07-28` + `2025-11-25` 兼容服务端，支持 `127.0.0.1` Streamable HTTP 与 `--mcp-stdio` 单实例代理桥接。 |

---

## 4. 已锁定决策台账与剩余待原型验证风险

### 4.1 需求与架构决策冻结台账（`[已确认决策 Q1–Q29]`）

原先全部待确认事项均已闭合，不再遗留未决产品假设：

- **Q1 许可证**：自有代码 `MIT`，严禁引入任何 `GPL-3.0` 代码。
- **Q2 & Q12 平台与位数**：仅支持 64 位；首期聚焦 Windows 10 2004 (Build 19041) x64+（重点优化 Win11 x64），核心层预留跨平台抽象，macOS 64 位后置，不支持 Linux。
- **Q3 代码复用**：从 `lexique` 固定 Commit 快照抽取纯 Rust 模块至本仓独立维护。
- **Q4 & Q14 截图主工作流**：托盘常驻；截图后弹出轻量快捷菜单（复制 / 保存 / `DropdownButton` 一键或选预设识别与截图翻译 / 点“编辑”进独立图片编辑器 / 取消）。
- **Q5 & Q24 滚动截长图**：排入 Phase 3（手动滚动保底 + 自动滚动增强）；仅纵向拼接，物理高度上限 `32,768 px`，UIPI/失配保留已拼片段。
- **Q6 & Q16 编辑器模型与脱敏**：矢量与文字对象支持二次选中移动/调参 + `UndoHistory`；送模时马赛克/模糊强制不可逆烤入，可见标注默认合成发送（附“忽略可见标注”勾选项）。
- **Q7, Q17 & Q29 本地 OCR 与下载兜底**：`Windows.Media.Ocr` 零体积兜底 + `Vane-Snip` 独立托管 ONNX（首批 `ch`/`latin` `mobile`+`server`，支持自定义镜像 URL、本地 ZIP 导入与 Windows DirectML 加速）；舍弃腾讯云 OCR。
- **Q8 & Q28 翻译与截图直译**：支持大模型 + 去法语硬编码后的 DeepL 与免凭据 Microsoft/Google 翻译；截图翻译默认自动串联“OCR -> 立即翻译”并以双栏可编辑原文/译文展示（可选视觉一步直译）。
- **Q9 & Q18 内容识别与渲染**：自动判断采用“<15ms `rqrr` 双扫二维码预检 -> 单次多模态流式 `TYPE=<...>` 路由（无视觉模型降级本地 OCR）”+ 免重截屏切换重跑；结果用 `TextView` + `syntect` 高亮 + 多格式复制，不自研复杂 LaTeX 图形公式渲染器。
- **Q10, Q19 & Q20 大模型协议、SDK 与路由**：锁定 OpenAI / Claude / Gemini / OpenAI 兼容 4 类接口（不含订阅 OAuth 与云 IAM）；Claude 使用官方 `anthropic 0.5.0` SDK，OpenAI/兼容与 Gemini 共用 `reqwest 0.13` 轻量流式实现；支持 3 个任务槽位独立绑定默认模型。
- **Q11 & Q23 内置 MCP 服务**：`rmcp 3.17.1` 实现 `2026-07-28`（兼容 `2025-11-25`）；默认关闭；开启后提供 `127.0.0.1` HTTP（Bearer Token + `Host`/`Origin` 校验）与 `--mcp-stdio` 单实例代理；5 个工具分级授权（静默截屏与外部付费模型调用默认禁用需二次勾选+托盘提醒；外部图片仅收 Base64 禁读任意本地路径）。
- **Q13, Q15, Q21, Q22, Q25, Q26, Q27 细节基线**：便携 `VaneSnip-data/` 与 `%LOCALAPPDATA%\VaneSnip\` 双模目录（首期便携 ZIP 优先）+ `rusqlite` 配置库 + DPAPI 凭据；多屏全屏默认截当前光标显示器；窗口截图优先直采未遮挡窗口缓冲区；不自动落盘历史截图库；编辑窗与结果窗默认单窗复用并支持“钉住”多窗对比；全局热键允许单键 `PrintScreen`/`F1–F12` 并可视化报冲突；内置 `zh-CN`/`en` 双语与标准浅/深色主题。

### 4.2 剩余工程风险清单（`[未经验证的假设 / 待原型验证]`）

1. **滚动截长图在异构桌面软件中的拼接鲁棒性（高风险，已隔离至 Phase 3）**：Windows UIPI 会阻断普通权限进程向管理员窗口注入自动滚轮；平滑滚动惯性、悬浮粘性顶底栏、大面积纯色背景会导致纯图像匹配抖动。通过“手动滚动优先保底 + 顶底固定区检测剥离 + 异常不丢已拼结果”控制风险。
2. **多显示器异构缩放比（Mixed DPI）与 HDR 色调映射（中–高风险，Phase 0 首要验证）**：需在真实双屏异构 DPI 与开启 HDR 的 Windows 11 机器上验证冻结覆盖窗坐标对齐与 GDI/WGC 亮度一致性。
3. **`anthropic 0.5.0`（Public Beta）与 `ort = "=2.0.0-rc.15"` 预发布版本升级边界（中风险）**：两者上游均处于 `0.x` Public Beta / `2.0-rc` 阶段，在 `Cargo.toml` 中必须精确锁定版本号并封装在内部 `LlmProvider` / `OcrProvider` trait 之后，避免上游破坏性更新波及业务层。

---

## 5. 分阶段实施规划

### Phase 0：关键技术探针（Architecture Spikes）
- **阶段目标**：验证 Windows 64 位平台上 GPUI `0.3.0` + `gpui-kit 1.2.0` 的多屏覆盖窗、窗口直采与离屏高分导出闭环。
- **交付与验收标准**：
  1. 在 100% + 150%/200% 混合 DPI 双屏实机上，全局快捷键（含 `PrintScreen`）唤起冻结框选 < 80 ms，跨屏框选、`DWMWA_EXTENDED_FRAME_BOUNDS` 窗口吸附与 `PrintWindow` 半遮挡窗口直采（及回退）准确无偏移；
  2. `DropdownButton` 轻量快捷菜单、独立编辑器 `gpui::canvas` + 中文 IME 文字输入与 `tiny-skia` + `cosmic-text` + `image` 原始物理分辨率导出视觉误差 < 2 px；
  3. GPUI 主线程与后台 2 线程 Tokio Runtime 的 `async-channel` 通信与 `rusqlite` + DPAPI 双模数据目录初始化通过集成测试。

### Phase 1：MVP（轻量截图 + 快捷菜单 + 独立编辑器 + 二维码/系统 OCR + OpenAI 兼容与多渠道翻译）
- **阶段目标**：交付零内置模型、日常高频即开即用的 64 位便携版截图、编辑、识别与翻译完整闭环。
- **包含范围**：
  - 系统托盘（`tray-icon` + `NativeMenu`）、全局/局部快捷键、全屏（当前光标屏）/区域/特定窗口截图 + **轻量快捷弹出菜单**；
  - **独立图片编辑器窗口**（6 类工具含独立层荧光笔与马赛克烤入、矢量/文字二次选中编辑、`UndoHistory`、“钉住”多窗开关、剪贴板与 PNG/JPEG/WebP 导出、一键送模）；
  - `rqrr` 正反色双扫二维码解析 + `Windows.Media.Ocr` 零下载离线提字；
  - 从 `lexique` 抽取改造的 SQLite 配置 + DPAPI 凭据、OpenAI 官方及 OpenAI 兼容流式适配器、通用多语种翻译（LLM + DeepL + 免凭据 Microsoft/Google）及“截图翻译”双栏自动直译流；
  - **独立识别与翻译结果窗口**（`TextView` Markdown/GFM 表格 + `syntect` 代码高亮 + 多格式复制 + “钉住”开关）与 `Settings` 设置中心（`zh-CN` / `en` 双语、浅/深色主题）。
- **验收标准**：便携 ZIP 包零内置模型文件；断网首次运行即可完成三类截图、二次矢量编辑与不可逆马赛克脱敏、二维码解码及系统原生 OCR；联网或连本机 Ollama 可完成流式内容识别与截图双栏翻译；关闭编辑/结果窗后原图内存即时释放且磁盘无历史截图残留。

### Phase 2：按需本地 ONNX 高精度 OCR、Claude/Gemini 官方接口与自动判断内容系统
- **阶段目标**：补齐高精度离线多语种 OCR（含 DirectML 加速）、全部 4 类大模型协议、3 槽位路由及“自动判断内容 + 自定义提示词”完整能力。
- **包含范围**：
  - `Vane-Snip` Release 独立托管 `ocr-onnx` `manifest.json`（`ch` + `latin` × `mobile`/`server`），集成断点续传下载（`Progress` 进度条）、自定义镜像 URL、本地离线 ZIP 导入、`ort` `load-dynamic` + Windows DirectML 加速与 10 分钟空闲卸载；
  - 集成 **Anthropic 官方 `anthropic 0.5.0` SDK** 与 **Google Gemini 官方 REST/SSE 流式适配器**、64×32 `OK` PNG 视觉能力探测及 **3 槽位任务级模型路由**；
  - 完整 **7 类内容识别预设**（可编辑默认提示词 + 恢复默认 + 自定义提示词 CRUD）与 **“自动判断内容”两级流水线**（本地二维码预检 + 单次流式 `TYPE=<...>` 路由/离线降级 + 免重截屏切换重跑）。
- **验收标准**：离线导入或镜像下载 ONNX 包后断网重启，中英代码混排与暗色小字准确率显著优于系统原生 OCR 且空闲正常释放内存；OpenAI / Claude / Gemini / Ollama 四类端点实测流式识别全部通过；自动判断模式对 7 类样本正确分流并支持一键切换预设重跑。

### Phase 3：滚动截长图与内置 MCP 服务（及后续 macOS 64 位扩展）
- **阶段目标**：交付纵向滚动截长图，并安全开放内置 MCP 服务接入主流 AI Agent 生态。
- **包含范围**：
  - **纵向滚动截长图**：覆盖框 `HWND` `WDA_EXCLUDEFROMCAPTURE` 自排除与滚轮穿透、`windows-capture 2.0` 连续采帧去重、手动滚动实时拼接 + `SendInput` 自动滚动与触底检测、固定顶底栏剥离、`32,768 px` 上限保护与 UIPI/失配保留已拼片段降级；
  - **内置 MCP 服务**：基于 `rmcp 3.17.1`（`2026-07-28` + `2025-11-25` 兼容），实现默认关闭的 `127.0.0.1:<port>/mcp` Streamable HTTP（Bearer Token + `Host`/`Origin` 校验）与 `vane-snip.exe --mcp-stdio` 单实例代理、5 工具分级授权与托盘提醒、主流宿主配置 JSON 一键生成。
- **验收标准**：主流浏览器、代码编辑器与文档阅读器中手动/自动纵向长图拼接无断层重影，管理员窗口自动提示切换手动滚动且不丢图；MCP Inspector v2 与主流 Agent（Claude Desktop / Cursor / Zed / T3 Code）通过 HTTP 与 `stdio` 调用通过，未授权工具、非法 `Origin` 与非 Base64 路径读取 100% 阻断。

---

## 6. 架构建议

采用 **GPUI 界面宿主 crate 与纯 Rust 领域核心 crates 严格解耦** 的 Cargo Workspace（64 位 `edition = "2024"`）：

```mermaid
flowchart TD
    subgraph UI["vane-app (GPUI 0.3.0 + GPUI Kit 1.2.0 主线程)"]
        Tray["托盘 (tray-icon + NativeMenu)\n全局热键 (global-hotkey)"]
        Overlay["冻结屏幕覆盖层 (每屏 PopUp)\n窗口吸附 + DropdownButton 快捷操作菜单"]
        Editor["独立图片编辑器窗口 (支持钉住)\n矢量二次编辑画布 + UndoHistory"]
        ResultWin["独立识别/翻译结果窗口 (支持钉住)\nResizable 双栏 + TextView(GFM) + syntect"]
        MainWin["设置与文本翻译主窗口\nSettings 多页框架 + rust-i18n (zh-CN/en)"]
    end

    subgraph Core["纯 Rust 领域核心 Crates (无 GPUI 依赖)"]
        Capture["vane-capture\nGDI BitBlt 全屏 / DWM 窗口边界\nPrintWindow & WGC 窗口直采\nPhase 3: windows-capture 帧流与纵向拼接"]
        Imaging["vane-imaging\n物理像素原图 + 矢量标注场景图\n不可逆马赛克烤入 + tiny-skia + cosmic-text 离屏导出\nrqrr 正反色二维码双扫"]
        Ocr["vane-ocr\nOcrManager (CancellationToken)\nWindows.Media.Ocr 零体积兜底\nonnx_local (ort load-dynamic + DirectML) & 下载器"]
        Ai["vane-ai\n统一 LlmProvider & 3 槽位路由\nanthropic 0.5 官方 SDK\nOpenAI/兼容 & Gemini reqwest 0.13 流式\n7 类/自定义提示词 + 自动路由 + 多渠道翻译"]
        Store["vane-store\n便携/AppData 双模目录\nrusqlite (bundled SQLite) 配置与预设库\nWindows DPAPI 加密凭据文件 (zeroize)"]
    end

    subgraph Mcp["vane-mcp (后台 2 线程 Tokio Runtime)"]
        Rmcp["rmcp 3.17.1 (MCP 2026-07-28 + 2025-11-25)\n127.0.0.1 Streamable HTTP & --mcp-stdio 单实例代理\nToken/Origin 校验 + 5 工具分级权限网关"]
    end

    Tray --> Capture
    Overlay --> Capture
    Overlay -->|"一键/选预设识别或截图翻译"| ResultWin
    Overlay -->|"点击编辑"| Editor
    Editor --> Imaging
    Editor -->|"合成脱敏图送模"| ResultWin
    ResultWin --> Imaging
    ResultWin --> Ocr
    ResultWin --> Ai
    MainWin --> Store
    MainWin --> Ocr
    MainWin --> Ai
    Ocr --> Store
    Ai --> Store
    Rmcp <-->|"async-channel + oneshot (interactive_snip)"| Overlay
    Rmcp --> Imaging
    Rmcp --> Ocr
    Rmcp --> Ai
    Rmcp --> Store
```

### 核心数据流摘要

1. **快捷直达流（免进编辑器，覆盖 80% 日常操作）**：
   `快捷键触发` -> `vane-capture` 捕获全屏/框选/未遮挡目标窗口物理像素 `Arc<RgbaImage>` -> `Overlay` 弹出轻量快捷菜单 -> 用户点 **`DropdownButton` “识别”**（或选“截图翻译”）-> 立即关闭全屏遮罩，复用（或新开未钉住的）`ResultWin` -> 自动执行 `<15ms` `rqrr` 二维码预检 / 单次流式多模态识别（或“OCR 提字 -> 自动翻译”双栏流）-> 关闭 `ResultWin` 即释放内存，零磁盘残留。
2. **标注脱敏与二次编辑流**：
   用户在轻量快捷菜单点 **“编辑”** -> 载入独立 `Editor` 窗口 -> 绘制/二次调整矢量对象与马赛克节点（记入 `UndoHistory`）-> 点导出或送模 -> `vane-imaging` 在原始物理像素位图上**强制不可逆烤入马赛克/模糊**，并按勾选项合成（或跳过）可见红框/箭头/文字 -> 输出高分文件/剪贴板或交由 `vane-ai` 上传流式识别。
3. **MCP 受控调用流**：
   外部 Agent 通过 `127.0.0.1:<port>/mcp` 或 `vane-snip.exe --mcp-stdio` 请求 -> `vane-mcp` 核验总开关、Bearer Token、`Host`/`Origin` 与目标工具授权位 -> `interactive_snip` 经 `async-channel` 唤起桌面框选（可进 `Editor` 打码）待用户确认后经 `oneshot` 返回脱敏 Base64；`ocr_image` / `decode_qr` 对传入 Base64 纯本地执行；高敏 `capture_screen` / `recognize_with_preset` 仅在二次授权开启时放行并触发托盘通知。

---

## 7. 工作量评估

基于已冻结的全部 29 项决策（Windows 10 2004+ x64 单平台首发、直接复用 `gpui-kit 1.2.0` 现成组件与 `lexique` 纯 Rust 模块），各模块相对复杂度定稿如下：

| 模块 | 相对复杂度 | 主要工作来源（已消除需求不确定性） | 剩余技术验证点 |
| :--- | :---: | :--- | :--- |
| **1. 基础截图与轻量快捷操作菜单** | **中–高** | 多屏异构 DPI 冻结覆盖窗协同、`DWMWA_EXTENDED_FRAME_BOUNDS` 窗口高亮吸附、`PrintWindow` / Win11 WGC 未遮挡窗口直采与回退、放大镜与 8 控制点、`DropdownButton` 快捷菜单流转。 | Phase 0 双屏异构 DPI 与 HDR 实机探针验证。 |
| **2. 独立图片编辑器与离屏高分导出** | **中–高** | 矢量与文字对象的命中检测、拖拽移动/控制点缩放/样式二次修改状态机（对接 `UndoHistory`）、中文 IME 定位，以及 `image`（马赛克烤入）+ `tiny-skia`（独立层荧光笔）+ `cosmic-text` 物理像素离屏导出对齐。 | Phase 0 验证高 DPI 下画布预览与离屏导出 1:1 对齐。 |
| **3. 翻译与双层本地 OCR（含模型管理器）** | **低–中** | 复用 `lexique` `onnx_local`、断点续传/ZIP 导入模型管理器与 DeepL/免凭据翻译；新增 `Windows.Media.Ocr` 接入、DirectML 可选加速、翻译去法语硬编码，以及用 `gpui-kit` `Resizable`/`Settings`/`Progress` 构建界面。 | 真实 ONNX 权重 + DirectML 在不同显卡驱动下的耗时与空闲内存回落实测。 |
| **4. 7 类内容识别、自动判断与结果窗口** | **中** | `rqrr` 双通道二维码预检、扩展 `ai_vision` 至 7 类可编辑/自定义提示词、单次流式 `TYPE=<...>` 路由器、免重截屏重跑、直接复用 `gpui-kit` `TextView`（GFM 表格）+ `syntect` 代码高亮 + 多格式复制与“钉住”窗口管理（省去了图形公式排版器开发）。 | 不同视觉模型对首行 `TYPE=` 路由协议的遵循率与回退测试。 |
| **5. 快捷键、SQLite/DPAPI 存储与 4 协议模型客户端** | **中** | `global-hotkey`（含 `PrintScreen`/功能键与冲突提示）+ GPUI `KeyContext`、`rusqlite` 配置/预设 schema、复用 DPAPI 凭据、接入官方 `anthropic 0.5.0` SDK + Gemini `reqwest 0.13` 流式适配器与 3 槽位路由、`rust-i18n` 中英双语。 | 标准 API 与本地存储边界清晰，风险可控。 |
| **6. 内置 MCP 服务（Phase 3）** | **中** | `rmcp 3.17.1`（`2026-07-28` + `2025-11-25`）服务端、Tokio <-> GPUI 桥接、`127.0.0.1` Token/`Origin` 防护、`--mcp-stdio` 单实例代理转发、5 工具权限网关与宿主配置生成器。 | Phase 1/3 验证 Windows GUI 子系统下 `--mcp-stdio` 管道转发稳定性。 |
| **7. 纵向滚动截长图（Phase 3）** | **高（最高）** | 独立自研 GPUI `HWND` `WDA_EXCLUDEFROMCAPTURE` 自排除 + 滚轮穿透、`windows-capture 2.0` 连续帧流、`SendInput` 自动滚轮与 UIPI 受限降级、固定顶底栏剔除、抗纯色干扰纵向位移匹配与 `32,768 px` 分块画布合成。 | 目标主流桌面应用矩阵的实测拼接良率调优。 |

---

## 8. 一手参考来源汇总

- **本地仓库文件**：
  - [Vane-Snip/PROJECT-OVERVIEW.md](file:///C:/Users/inthe/IdeaProjects/Vane-Snip/PROJECT-OVERVIEW.md)
  - [Vane-Snip/docs/research/external-tech-survey.md](file:///C:/Users/inthe/IdeaProjects/Vane-Snip/docs/research/external-tech-survey.md)（完整外部 crate 版本、SPDX 许可证与协议核验表）
  - [lexique/LICENSE](file:///C:/Users/inthe/IdeaProjects/lexique/LICENSE)、[lexique/Cargo.toml](file:///C:/Users/inthe/IdeaProjects/lexique/Cargo.toml)、[lexique/apps/desktop/src-tauri/Cargo.toml](file:///C:/Users/inthe/IdeaProjects/lexique/apps/desktop/src-tauri/Cargo.toml)、[lexique/resources/ocr-onnx/README.md](file:///C:/Users/inthe/IdeaProjects/lexique/resources/ocr-onnx/README.md)、[lexique/docs/evidence/issue-271/README.md](file:///C:/Users/inthe/IdeaProjects/lexique/docs/evidence/issue-271/README.md)
  - `lexique/apps/desktop/src-tauri/src/` 下 [`ocr/`](file:///C:/Users/inthe/IdeaProjects/lexique/apps/desktop/src-tauri/src/ocr/mod.rs)、[`llm/`](file:///C:/Users/inthe/IdeaProjects/lexique/apps/desktop/src-tauri/src/llm/mod.rs)、[`translation_credentials.rs`](file:///C:/Users/inthe/IdeaProjects/lexique/apps/desktop/src-tauri/src/translation_credentials.rs)、[`translation_store.rs`](file:///C:/Users/inthe/IdeaProjects/lexique/apps/desktop/src-tauri/src/translation_store.rs)、[`translation_openai.rs`](file:///C:/Users/inthe/IdeaProjects/lexique/apps/desktop/src-tauri/src/translation_openai.rs)
- **核心上游项目与官方规范**：
  - GPUI (`0.3.0`, `Apache-2.0`): https://github.com/zed-industries/gpui
  - GPUI Kit 组件文档与源码 (`1.2.0`, `Apache-2.0`): https://gpui-kit.com/component/ | https://github.com/longbridge/gpui-kit
  - Anthropic 官方 Rust SDK (`anthropic 0.5.0`, `Apache-2.0`): https://github.com/anthropics/anthropic-sdk-rust
  - MCP 官方规范 (`2026-07-28` & 历史版本): https://modelcontextprotocol.io/specification/2026-07-28 | https://github.com/modelcontextprotocol/modelcontextprotocol
  - 官方 Rust MCP SDK (`rmcp 3.17.1`, `Apache-2.0`): https://github.com/modelcontextprotocol/rust-sdk
  - GPL 隔离核查对照: [zed/crates/ui/Cargo.toml (`GPL-3.0-or-later`)](https://github.com/zed-industries/zed/blob/main/crates/ui/Cargo.toml) | [mg-chao/snow-shot/LICENSE.md (`GPL-3.0-or-later` / `Apache-2.0`)](https://github.com/mg-chao/snow-shot/blob/main/LICENSE.md)

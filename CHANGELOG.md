# 变更日志

## 未发布 / Unreleased

## v0.8.0 - 2026-12-30

### Windows build 2026.1230.1739 / Windows 构建更新

- Tap Alt once or turn on hover preview to browse files without holding a key. Press Alt again or Esc to exit.
- Select Excel cells, rows or columns and copy visible values to Excel or WPS. Paste text temporarily in the grid and undo with Ctrl+Z. Closing the preview discards temporary changes and leaves the file intact.
- 按一下 Alt 或勾选“悬停预览”，移动鼠标就能连续预览文件。再按 Alt 或 Esc 退出。
- Excel 预览支持框选单元格、整行或整列，复制到 Excel 或 WPS 时保留行列。可在预览内临时粘贴文本，按 Ctrl+Z 撤销。关闭预览后清除临时内容，原文件保持不变。
- Older WebView2 versions may add an apostrophe to keep identifiers and formula-like text as text. 旧版 WebView2 仅支持纯文本复制时，编号和类似公式的文本前可能会加单引号。

### Improvements

- Zoom, rotate and jump to pages in document previews. Select text on supported PDF and Office pages. Word text previews retain hyperlink text when page rendering is unavailable.
- Switch Excel sheets, inspect formulas and copy cell values. Print layout uses a temporary copy with saved values where possible. If rendering is unavailable or formulas cannot be safely excluded, the preview returns to the worksheet and lets you retry.
- Preview code with syntax highlighting, format JSON without rounding long numbers and read CSV columns beyond Z.
- Search and background indexing now use a consistent lock order. Large folders render only the rows in view, and resizing the fourth folder pane keeps its new width.
- On Windows, dropping files into the workspace reuses the file list received when the drag entered the window. This avoids a freeze when the source app stalls on a second request.
- Selecting a filtered folder keeps matching siblings visible and shows all its subfolders. Press Enter to open a unique match or Esc to clear the folder filter without losing your place.

### 修复与改进

- 文档预览支持缩放、旋转、跳页，带文字层的 PDF 和部分 Office 页面可直接选字复制。Word 回退到文字预览时保留超链接文字。
- Excel 可切换工作表、查看公式和复制单元格。原样版式优先在临时副本中使用已保存的值。无法安全处理公式或转换失败时，自动返回表格视图，可再次尝试。
- 代码预览增加语法高亮，格式化 JSON 时保留长数字原文，CSV 超过 26 列后继续显示 AA、AB 等列名。
- 修复搜索与后台索引同时进行时可能卡住的问题。大目录按需显示可见行，调整第四级目录宽度时不再弹回。
- 修复在 Windows 上从其他应用拖入文件时，松手后可能卡住的问题。工作区复用本次拖入的文件清单，取消拖动后立即清除。
- 选中筛选出的目录后，同级保留匹配结果，下一级显示全部子目录。只有一个匹配项时可按 Enter 进入，按 Esc 清除目录筛选，保留当前位置和文件筛选条件。

### Compatibility / 使用说明

- **OCR rename no longer keeps an extra copy of a rotated PDF.** Undo restores the filename and page orientation, but the bytes may differ. Keep a separate original if needed. Recognition alone leaves files unchanged. Keep existing backups for undoing older batches.
- **OCR 改名保存 PDF 转正方向时不再另存原件。** 撤销可恢复文件名和页面方向，文件字节可能与原件不同。需要完整保留原件时，请先自行备份。「仅识别」不修改文件。旧批次撤销仍需保留原有备份。
- Office page layout requires a compatible local installation of Office, WPS or LibreOffice. Office 原样版式需要本机安装兼容的 Office、WPS 或 LibreOffice。
- Windows x64 · Microsoft Edge WebView2 · Original build / 初始构建 `2026.1230.1114` · Updated build / 更新构建 `2026.1230.1739`。

## v0.7.1 - 2026-12-21

### Improvements

- OCR now rechecks page orientation when scanner stamps or sideways text interfere with field boxes. Uncertain values stay out of proposed filenames.
- When renaming a PDF, the app saves confirmed 90°, 180° and 270° corrections on recognized pages. The original moves to the adjacent `OCR 原件备份` folder. Keep the backup to restore the original filename and contents from rename history.

### 修复与改进

- 修复横放扫描件可能误读归档字样的问题。发现文字方向或字段位置异常时，会转正整页重新识别，无法确认的候选值不再用于命名。
- 改名时会把识别页已确认的 90°、180° 或 270° 旋转写入 PDF，重新打开仍保持正向。原件移入同目录的「OCR 原件备份」，请保留备份，以便从「改名记录」恢复原文件名和内容。

### Compatibility / 使用说明

- Run OCR again for older results. Recognition alone leaves files unchanged. Slight skew correction is for recognition only. Signed or encrypted PDFs requiring rotation are skipped.
- 旧任务需重新识别才能保存方向。「仅识别」不改文件，轻微倾斜仅在识别时校正。需要转正的签名或加密 PDF 会跳过改名。
- Windows x64 · Microsoft Edge WebView2 · Application build / 应用构建版本 `2026.1221.2229`。

## v0.7.0 - 2026-12-21

### Improvements

- Drag files from Windows File Explorer onto the file list to copy them into the current folder. Drop onto a folder or breadcrumb to choose a different destination. Existing files stay intact and new copies get a number when names collide.
- PDF recognition now checks each page's orientation and corrects sideways, upside-down and tilted scans before applying field boxes. The OCR preview uses the same orientation. Renaming leaves the PDF contents unchanged.
- Batch naming can read text directly from simple PDFs and recognize clearly separated lines on scans. Complex layouts use image OCR. If page orientation is unclear and a field box lacks a matching label, the file goes to review before renaming.

### 新功能与改进

- 从资源管理器拖入文件，松开到文件列表即可复制到当前目录，也可以直接拖到文件夹或上方路径中的目录。同名副本自动加序号，原文件和已有文件都会保留。
- PDF 识别会逐页判断方向，先摆正横放、倒置和倾斜的扫描页，再按画框提取字段。画框预览与正式识别使用同一方向，改名不改写 PDF 内容。
- 批量命名可直接读取简单 PDF 的原文，清晰扫描件可逐行识别。复杂版式使用图像识别。若页面方向无法确认且画框内缺少匹配的字段标签，文件将留待复核。

### Compatibility / 使用说明

- Both the installer and the standalone edition include offline OCR and require Windows x64 and Microsoft Edge WebView2. Drag in individual files or multiple files together. Folder imports are skipped.
- 安装版和免安装单文件版都包含离线 OCR，需要 Windows x64 和 Microsoft Edge WebView2。文件工作区支持一次拖入一个或多个普通文件，会跳过文件夹。
- Application build / 应用构建版本 `2026.1221.2100`。

## v0.6.0 - 2026-11-25

### Improvements

- Choose the Windows x64 installer (`_x64-setup.exe`) or the standalone executable (`_x64-portable.exe`). Both include the same application and offline OCR models. The standalone edition unpacks its runtime into a temporary folder for each launch.
- Process batches of scans with automatic or manual concurrency of 1–8 files. On smaller or memory-constrained PCs, automatic mode reuses one model and uses up to four inference threads. See elapsed time for the whole batch and the actual inference thread count in file details.
- Batch renaming follows input order and saves progress per file. Filename conflict handling, review and undo remain available. OCR field extraction runs locally, and the Jev scoring integration has been removed.
- Word and PowerPoint preview can use a local Office renderer to preserve pagination, tables, images and slide layout. A text fallback is available when the renderer is unavailable or active content prevents rendering.
- The Assistant reuses compressed conversation context and sends fewer redundant updates while streaming.

### 新功能与改进

- Windows x64 提供安装版（`_x64-setup.exe`）和免安装单文件版（`_x64-portable.exe`）。两者包含同一份主程序和离线 OCR 模型。单文件版双击即可运行，每次启动时将组件展开到临时目录。
- 扫描件批量识别支持自动推荐，也可手动选择同时处理 1～8 份文件。低配或内存紧张时自动逐份复用一套模型，单份最多使用 4 个推理线程。文件清单显示整批用时，详情可看实际推理线程数。
- 批量改名按导入顺序分配重名序号，逐份保存进度，支持复核和撤销。OCR 字段由本机规则提取，已移除 Jev 评分功能。
- Word 和 PowerPoint 可调用本机 Office 排版引擎预览分页、表格、图片和幻灯片布局。遇到活动内容或排版引擎不可用时，可查看文字预览。
- 助理复用已压缩的会话上下文，流式回复减少重复刷新。

### Compatibility / 使用说明

- Both editions require Windows x64 and Microsoft Edge WebView2. The installer can help obtain WebView2. The standalone edition and the installed app use the same settings and OCR history for the current Windows user.
- 两个版本都需要 Windows x64 和 Microsoft Edge WebView2。缺少 WebView2 时可选安装版。单文件版和安装版共用当前 Windows 用户的应用配置和 OCR 任务记录。
- Application build / 应用构建版本 `2026.1125.2301`。

## v0.5.10 - 2026-11-11

### Improvements

- Reduce Assistant context-limit failures by trimming older sent conversation turns and bounding reference lists. Keep the full local history and the current request.
- Retry or resume the selected task with its original question, folder and images, including when conversation history is disabled. Restore running-task status after refresh or a temporary connection loss.
- Report task-record saving failures, retain unsaved results during the current app run and offer saving again. Show the actual connection or service error when automatic continuation fails.
- Remove the redundant summary buttons and persistent waiting-budget prompt. Show one main recovery action per unresolved error, with parameter settings when relevant; hide superseded retry actions.
- Validate model parameters before saving. New configurations use the model's default reasoning, while existing explicit settings remain compatible.
- Use Alt-hover for file previews alongside Ctrl-click selection. Move and resize the preview window, remember its layout, and read long file names from tooltips without expanding file rows.

### 修复与完善

- 通过精简发送的旧对话和限制资料编号清单，减少助手会话超限；保留本机完整记录和本轮要求。
- 重试和续接绑定被选中的原任务，恢复原问题、目录和图片，关闭聊天历史后也能带回原图；刷新或连接短暂中断后继续核对运行状态。
- 任务记录保存失败时明确提示，本次运行内保留尚未保存的结果并支持重新保存；自动补写失败显示真实连接或服务错误。
- 移除重复的“仅整理已有资料/结果”和常驻“调整等待”入口。未解决的错误只提供一个主要恢复操作，参数相关错误再提供设置入口；旧操作被后续恢复承接后不再重复显示。
- 保存前检查模型参数的范围和等待预算关系。新配置使用模型默认思考程度，已有显式设置保持兼容。
- 文件预览改为 Alt 悬停，与 Ctrl 单击多选配合使用；预览窗口可移动、缩放并记住布局，长文件名单行显示并提供完整名称提示。

### Compatibility / 使用说明

- Windows x64 and Microsoft Edge WebView2 are required. Existing settings and OCR components remain compatible; file access still requires authorization and per-file confirmation.
- If results cannot be saved, keep the app running until storage is available and the results have been saved again. In-memory recovery does not survive app exit.
- 需要 Windows x64 和 Microsoft Edge WebView2。继续兼容已有设置和 OCR 组件，文件访问仍需授权及逐文件确认。
- 结果无法保存时，请保持应用运行，处理存储问题后重新保存；仅保留在内存中的结果无法保证退出后恢复。
- Application build / 应用构建版本 `2026.1111.1932`。

### Verification scope / 验证范围

- 21 targeted Rust checks, Assistant/settings state checks, local frontend production and Windows installer builds passed. The embedded version, x64 runtime, bundled components and SHA-256 were verified. Real model requests, desktop end-to-end flows and installation/upgrade were not tested for this release; no GitHub Actions workflows are configured.
- 21 项针对性 Rust 回归、会话及设置状态检查、本机前端生产构建和 Windows 安装包构建通过，已核验内嵌版本、x64 运行组件、随包资源和 SHA-256。本版未验证真实模型请求、桌面端到端流程及安装升级，仓库未配置 GitHub Actions 工作流。

## v0.5.9 - 2026-11-10

### Improvements

- Find tools, files and folders by name or path in the quick panel, and reopen recent items. Text and Excel translation are available in the Assistant.
- See more files at once in the compact File Workspace. Ctrl-click files on the current page and use Send to OCR to add supported documents and images to the queue together.
- Customize page, search and quick panel shortcuts in Settings, including the global quick panel shortcut. Press Ctrl+Enter on a focused file or use the preview pin to keep it open.
- Preview worksheets in legacy Excel files (`.xls`) and move between slides to read text in PowerPoint files (`.ppt`, `.pptx`).

### 修复与完善

- 快捷面板可按名称或路径查找工具、文件和文件夹，并打开最近访问的项目。文本和 Excel 翻译可在助手中使用。
- 文件工作区采用更紧凑的布局，首屏可显示更多文件。在当前页按住 Ctrl 单击可增减选中项，点击「送入 OCR」即可批量加入待识别清单。
- 在「设置 → 快捷键」中可自定义页面切换、搜索、快捷面板及全局唤起键。聚焦文件后按 Ctrl+Enter，或使用预览中的图钉，可固定预览。
- 支持预览旧版 Excel（`.xls`）的工作表，以及逐页查看 PowerPoint（`.ppt`、`.pptx`）中的幻灯片文字。

### Compatibility / 使用说明

- Windows x64 and Microsoft Edge WebView2 are required. PowerPoint previews show slide text. Legacy Excel previews show cell values and cached formula results. The OCR queue accepts PDF, PNG, JPEG, BMP and TIFF.
- 需要 Windows x64 和 Microsoft Edge WebView2。PowerPoint 预览显示幻灯片文字，旧版 Excel 预览显示单元格值及已有的公式结果。OCR 支持 PDF、PNG、JPEG、BMP 和 TIFF。
- Application build / 应用构建版本 `2026.1110.1651`。

### Verification scope / 验证范围

- Local production frontend and Windows installer builds passed. The embedded version, x64 runtime, bundled Office preview modules and SHA-256 were verified. Multi-select and batch import were checked with sample files in the browser preview.
- 本机前端生产构建和 Windows 安装包构建通过，已核验内嵌版本、x64 运行组件、Office 预览模块和 SHA-256。多选与批量导入已在浏览器示例预览中核对。

## v0.5.8 - 2026-11-06

### Improvements

- Right-click a file to open its containing folder and select it in Windows Explorer. Right-click a directory to open it directly; selected files also have an explicit folder button.
- Distinguish 18 file categories with a consistent SVG icon set in the file list and quick panel: red PDF, blue Word, green Excel, orange PowerPoint and white text icons, plus images, archives, audio, video, code, configuration, CAD, email, databases, applications and fonts.
- Recognize legacy Office formats and uppercase extensions, retain a generic icon for unknown formats, and suppress the browser context menu in the file panel.

### 修复与完善

- 右键文件即可在资源管理器中打开所在文件夹并选中文件，右键目录直接打开该目录；所选文件另提供“打开所在文件夹”按钮。
- 文件列表和快捷面板统一使用 18 类 SVG 图标：PDF 红色、Word 蓝色、Excel 绿色、PowerPoint 橙色、文本白色，并覆盖 OFD、图片、压缩包、音视频、代码、配置、CAD、邮件、数据库、应用和字体等常见格式。
- 补齐旧版 Office 格式及大写扩展名的识别，未知格式显示通用图标；文件面板不再弹出浏览器默认右键菜单。

### Compatibility / 使用说明

- Windows x64 and Microsoft Edge WebView2 are required. SVG icons are bundled locally; existing settings and OCR components remain compatible.
- 需要 Windows x64 和 Microsoft Edge WebView2。SVG 图标随软件提供，继续兼容已有设置和 OCR 组件。
- Application build / 应用构建版本：`2026.1106.1318`。

### Verification scope / 验证范围

- Local frontend and Windows installer builds, 18 static SVG resources, production-bundle checks, directory-action checks and SHA-256 verification passed. A candidate with the same application behavior was upgraded and opened locally; this release increments its build version. A complete desktop workflow was not run, and no GitHub Actions workflows are configured.
- 本机前端与 Windows 安装包构建、18 枚静态 SVG 资源、生产构建内容、目录操作检查及 SHA-256 核验通过。功能一致的候选版已在本机覆盖安装并成功启动，本次发布递增构建版本；未进行完整桌面流程验收，仓库未配置 GitHub Actions 工作流。

## v0.5.7 - 2026-11-02

### Improvements

- Speed up configured OCR regions while keeping the original image resolution for text recognition. Missing or uncertain fields fall back to the original detection path; the model and inference thread count are unchanged.
- Reuse compatible first-page results. When only one eligible profile exists and a separate classification pass is needed, try the upper part of the first page first, then fall back to the full page on a miss. Multiple profiles retain full-page conflict checks.
- Update changed OCR results incrementally and show measured rendering, detection, direction, recognition, extraction and saving times, together with OCR process CPU time.

### 修复与完善

- 加速已绑定字段的画框识别，文字识别仍使用原清晰度裁片；字段缺失或需要复核时自动回退原检测流程，保持原模型和推理线程数。
- 复用条件一致的首页识别结果。只有一个候选配置且需要额外分类时，先探测首页上部，未命中再识别完整首页；多个配置仍保留全页冲突判断。
- 识别进度改为增量更新，减少整批结果的复制与传输；结果详情增加页面处理、文字检测、方向判断、文字识别、字段提取、保存及 OCR 进程 CPU 的实测耗时。

### Compatibility / 使用说明

- Windows x64 and Microsoft Edge WebView2 are required. OCR remains local. Existing profiles, page/region boundaries, file-state checks, non-replacing renames and undo remain supported. Performance depends on document quality and configuration; fallback cases may take longer.
- 需要 Windows x64 和 Microsoft Edge WebView2。OCR 仍在本机处理，继续兼容已有配置，保留页范围、画框、文件状态校验、不覆盖改名和撤销保护。速度取决于文档质量及配置，触发回退时可能耗时更长。
- Application build / 应用构建版本：`2026.1102.37`。

### Verification scope / 验证范围

- Using an unchanged saved quotation profile and 10 independently authored fictional scans, three native desktop rounds achieved median times of 11.02 → 5.30 seconds for direct recognition (2.08×), and 27.03 → 12.24 seconds for automatic matching, export and rename (2.21×). All 30 fields and 10 filenames matched the ground truth in every round. These measurements apply to this local fixture set, not every document.
- 使用未修改的已有报价单配置及独立生成的 10 份虚构扫描文件，三轮原生桌面测试中，直接识别的中位耗时由 11.02 秒降至 5.30 秒（2.08 倍速度）；自动匹配、导出并改名由 27.03 秒降至 12.24 秒（2.21 倍速度）。每轮 30 个字段及 10 个文件名均符合独立真值；结果仅代表本机这组样本，不保证所有文档均可翻倍。
- Local regression checks cover precise fallback, missing header keywords, profile conflicts, cancellation/retry, export, rename/undo and original-file hashes. Worker measurements showed lower cumulative CPU time and peak memory. No original business documents or paid services were used. Fresh-install acceptance and cloud CI were not run; the repository has no configured GitHub Actions workflows.
- 本机回归覆盖精确检测回退、标题区未命中、多配置冲突、取消重试、导出、改名撤销及原文件哈希；OCR 子进程的累计 CPU 时间与峰值内存均下降。未使用真实业务文档或付费服务，未进行全新安装验收或云端 CI；仓库未配置 GitHub Actions 工作流。

## v0.5.6 - 2026-10-30

### Improvements

- Export one or all OCR profiles, including field rules and selected regions, as JSON for later import. Existing files are not overwritten; oversized collections must be exported separately.
- Organize the OCR profile editor into fields, regions and general settings, with a clearer sample preview and region list.
- Group model connections, reply preferences and advanced settings, and clarify assistant workspace permissions and individual file approvals.

### 修复与完善

- 支持将单个或全部 OCR 配置导出为 JSON，保留字段规则与框选区域，便于再次导入；不会覆盖已有文件，合辑过大时需分别导出。
- OCR 配置编辑器按字段、框选区域和通用设置分区，调整样本预览及区域列表，方便查看和修改。
- 模型设置按连接、回复偏好和高级参数分组，优化助理工作目录授权与逐文件确认界面。

### Compatibility / 使用说明

- Windows x64 and Microsoft Edge WebView2 are required. OCR models run locally; optional connected services and diagnostic sharing may incur provider fees. Review redacted previews before sharing. File-state checks, non-replacing renames and undo protections remain in place.
- 需要 Windows x64 和 Microsoft Edge WebView2；OCR 模型在本机运行，可选联网服务及诊断共享可能产生服务商费用。共享前请核对脱敏预览；继续保留文件状态校验、不覆盖改名与撤销保护。
- Application build / 应用构建版本：`2026.1030.2107`。

### Verification scope / 验证范围

- Frontend production build, Rust static checks and installer configuration checks passed. No simulated tests, complete desktop walkthrough, fresh-install acceptance, real OCR or paid-service validation was performed; no user business files were read. No GitHub Actions workflows are configured.
- 前端生产构建、Rust 静态检查和安装配置检查通过。未进行模拟测试、完整桌面走查、全新安装验收、真实 OCR 或付费服务验证，未读取用户业务文件；仓库未配置 GitHub Actions 工作流。

## v0.5.5 - 2026-10-29

### Improvements

- Edit saved model configurations, including their name, endpoint and model ID. Changes and replacement keys are saved only after a successful connection test; failed tests retain the original configuration. Changing the service origin requires a new key.
- Share a selected OCR result with the assistant after reviewing and editing a local redacted preview. Diagnostic sessions use the confirmed snapshot and model connection, block public search and unrelated file access, and require separate confirmation before saving configuration proposals.
- Improve document-date selection when quotation, expiry and print dates are adjacent. Score multi-value product candidates in batches before applying the configured result limit, and distinguish attempted local extraction from skipped fallback and incomplete historical records.
- Preserve known token usage and cache data when some requests omit usage. Hide textual tool-call protocols from replies and report unexecuted requests accurately.

### 修复与完善

- 已保存的模型配置支持编辑名称、服务地址和模型 ID；修改及新密钥测试成功后才保存，测试失败保留原配置。更换服务来源时需填写新服务密钥。
- OCR 单份结果支持“让助理诊断”：先在本机核对、删改脱敏预览，再确认共享。诊断会话只使用已确认快照和模型连接，禁止公开搜索及无关文件访问；配置方案仍需单独确认后保存。
- 完善报价日期、有效期和打印日期相邻时的字段判断；多值产品候选先分批评分再按配置数量保留，明确区分本地提取已尝试、无需回退和旧记录缺失。
- 部分请求缺少用量时保留已知 token 和缓存统计；屏蔽回复中的工具协议标签，准确提示尚未执行的请求。

### Compatibility / 使用说明

- Windows x64 and Microsoft Edge WebView2 are required. OCR models run locally; optional connected services and diagnostic sharing may incur provider fees. Automatic redaction is limited: review the preview before sharing. Existing file-state checks, non-replacing renames and undo protections remain in place.
- 需要 Windows x64 和 Microsoft Edge WebView2；OCR 模型在本机运行，可选联网服务及诊断共享可能产生服务商费用。自动脱敏有局限，共享前请核对预览；继续保留文件状态校验、不覆盖改名与撤销保护。
- Application build / 应用构建版本：`2026.1029.1323`（最小递增）。

### Verification scope / 验证范围

- Local checks cover model-configuration updates, OCR extraction and diagnostic scope, assistant reply protocols, usage statistics and installer configuration. The release installer is production-built with matching versions and SHA-256 checksums. No full desktop walkthrough, fresh-install acceptance, real OCR or paid-service validation was performed. No user business files were read. No GitHub Actions workflows are configured.
- 本机检查覆盖模型配置修改、OCR 提取与诊断范围、助理回复协议、用量统计及安装配置；发布安装包完成生产构建、版本与 SHA-256 核验。未进行完整桌面走查、全新安装验收、真实 OCR 或付费服务验证，未读取用户业务文件；仓库未配置 GitHub Actions 工作流。

## v0.5.4 - 2026-10-29

### Improvements

- Restore right-click-to-open on folder rows and suppress the browser context menu in blank folder panels. Keep immediate folder filtering and one-click filter clearing.
- Rename a file or folder by editing its name and confirming once, including Enter. Checks run automatically and the dialog closes after success; guarded undo remains available in rename history.
- OCR filenames automatically replace slashes and other invalid characters with underscores without requiring review for that normalization. Preserve extracted values and exports, handle Windows reserved names, and retain review for uncertain recognition or truncated names.
- Simplify the OCR toolbar, move advanced options into recognition settings, and show task history on demand. Completed list items can be hidden and restored; incomplete and uncertain results are retained.
- Improve OCR profile matching diagnostics and assistant profile proposals. Normalize supported date-format aliases, accept omitted optional values, and preserve strict validation and explicit save confirmation.
- Put stable conversation history before changing task metadata in assistant requests to improve cache reuse opportunities. Actual cache hits remain provider-reported.

### 修复与完善

- 恢复目录行右键直接打开文件夹，屏蔽目录面板空白处的浏览器菜单；保留目录即时筛选与一键清空。
- 单个文件或文件夹改名简化为“修改名称 → 按 Enter 或确认一次”，自动预检并在成功后关闭；可在改名记录中安全撤销。
- OCR 拟命名中的斜杠等非法字符自动替换为下划线，不再仅因此要求复核；保留识别原值和导出内容，补齐 Windows 保留名称处理，识别不确定或名称截断仍需核对。
- 精简 OCR 工具栏，高级选项收进“识别设置”，任务记录按需查看；已完成清单项支持清除与恢复，待复核、失败、中断和未完成后续步骤的结果保留。
- 完善 OCR 自动匹配诊断和助理配置方案，统一受支持的日期格式写法，兼容可选参数省略；继续严格校验必填项和未知字段，保存配置仍需用户确认。
- 助理请求将稳定历史放在每轮变化的任务资料前面，增加缓存复用机会；实际命中情况以模型服务回包为准。

### Compatibility / 使用说明

- Windows x64 and Microsoft Edge WebView2 are required. OCR models are bundled and run locally; optional connected services may charge provider fees. Renames retain file-state checks, collision numbering, non-replacing writes and undo protections.
- 需要 Windows x64 和 Microsoft Edge WebView2；OCR 模型随安装包提供并在本机处理，可选联网服务可能产生服务商费用。改名继续核对文件状态、同名自动加序号、不覆盖文件，并保留撤销保护。
- Application build / 应用构建版本：`2026.1029.1322`。

### Verification scope / 验证范围

- Local targeted checks cover directory actions, OCR naming and completion rules, assistant request ordering, and OCR profile proposals. The release installer is production-built with matching versions and SHA-256 checksums. No complete desktop walkthrough, fresh-install acceptance, real OCR run or paid-service cache measurement was performed. No user business files were read. No GitHub Actions workflows are configured.
- 本机定向检查覆盖目录操作、OCR 命名与完成条件、助理请求顺序和 OCR 配置方案；发布安装包完成生产构建、版本与 SHA-256 核验。未进行完整桌面走查、全新安装验收、真实 OCR 或付费服务缓存命中率测量，未读取用户业务文件；仓库未配置 GitHub Actions 工作流。

## v0.5.3 - 2026-10-27

### Improvements

- The OCR action is now explicitly “Recognize and rename in one click.” It runs recognition and automatic renaming continuously, without another rename button or filename confirmation for eligible files. Old review-only or preview-only preferences no longer interrupt new one-click tasks; the OCR-only action remains available.
- One-click tasks report completion only when every file has a successful rename record. Uncertain results, errors, locked files, and conflicts remain visible for review. Identity checks, non-replacing renames, execution records, and undo protections are retained.

### 修复与完善

- OCR 的一键入口明确为“一键识别并改名”，按当前配置连续完成识别与自动重命名，正常项无需再次点击改名或确认名称；兼容旧的只核对/只预览设置，保留“仅识别”分步入口。
- 只有本批全部文件都有成功改名记录时，才显示“识别与重命名已完成”。需复核、失败、占用或冲突项集中保留，继续沿用文件身份校验、不覆盖、执行记录与撤销保护。

### Compatibility / 使用说明

- Windows x64 and Microsoft Edge WebView2 are required. OCR models are bundled and run locally; optional connected services may charge provider fees. Clicking the clearly labelled one-click action authorizes that task's recognition and renaming using the current profiles; uncertain items are not forced through.
- 需要 Windows x64 和 Microsoft Edge WebView2；OCR 模型随安装包提供并在本机处理，可选联网服务可能产生服务商费用。点击明确标注的一键入口即按当前配置执行本次识别与改名；不确定或异常项不会被强行处理。
- Application build / 应用构建版本：`2026.1027.1553`（最小递增）。

### Verification scope / 验证范围

- Reused passing checks from this session: 12 legacy-option/export-format combinations, the rename-completion regression, the existing task-authorization regression, and the frontend build. The final version is production-built and its installer configuration, versions, and SHA-256 checksums are verified. No complete GUI walkthrough, fresh-install acceptance, real OCR, or connected-service validation was performed; no user business files were read. No GitHub Actions workflows are configured.
- 复用本会话已通过的 12 种旧选项/导出格式组合、改名完成条件回归、原有任务级授权回归与前端构建；最终版本完成生产构建、安装配置、版本与 SHA-256 核验。未进行完整界面走查、全新安装验收、真实 OCR 或联网服务验证，未读取用户业务文件；仓库未配置 GitHub Actions 工作流。

## v0.5.2 - 2026-10-27

### Improvements

- Rename a single file or folder from its context menu, selected-item action, or F2. Extensions are preserved by default; review the original and target paths before confirming.
- Renaming uses a pinned Windows source handle without replacing existing targets. Persistent intent/result records support guarded undo and interrupted-operation checks; affected paths, navigation, and indexes are refreshed, and stale OCR results require reimport.
- Ctrl+K history now records files and folders only after a successful system-open request. Selection, browsing, locating, and previews no longer add entries. Frequently used program history is retained; older mixed file/folder history starts accumulating again from explicit opens.

### 修复与完善

- 文件工作区新增单个文件/文件夹安全重命名：右键菜单、所选项按钮及 F2，默认保留扩展名，核对原路径和目标路径后再确认。
- 通过 Windows 源对象句柄执行不覆盖目标的改名，操作前后保留本地记录，支持安全撤销和中断状态核对。同步索引、目录后代路径、导航与最近打开记录；受影响的旧 OCR 结果需重新导入，OCR 运行期间禁止改名。
- Ctrl+K 只记录成功发起系统打开的文件/文件夹，选择、浏览、定位和预览不计入。常用程序历史继续保留；旧文件历史未区分操作来源，从实际打开重新累计。

### Compatibility / 使用说明

- Windows x64 and Microsoft Edge WebView2 are required. OCR models are bundled and run locally. The app and installer remain in Simplified Chinese; optional connected services may charge provider fees.
- Rename checks use file IDs, sizes, and Windows timestamps without reading document bodies. Only local working folders are supported. Case-only changes, links, protected objects, target paths over 240 UTF-16 units (including descendants), folders exceeding 10,000 descendants, and file systems without reliable change timestamps are rejected. Undo stops on changes or conflicts; uncertain interrupted operations require manual review. Other programs are not transactionally frozen during folder renames.
- 需要 Windows x64 和 Microsoft Edge WebView2；OCR 模型随安装包提供并在本机处理。软件界面和安装器仍为简体中文，可选联网服务可能产生服务商费用。
- 重命名仅核对文件标识、大小和 Windows 时间，不读取正文。仅支持本地工作目录；暂不支持只改大小写、链接、受保护对象、完整目标路径（含子项）超过 240 个 UTF-16 字符、目录超过 10,000 个子项或缺少可靠变更时间的文件系统。撤销遇到状态变化或名称占用会停止，无法确认的中断记录需人工处理；目录改名不能事务性冻结其他程序。
- Application build / 应用构建版本：`2026.1027.1552`。

### Verification scope / 验证范围

- Reused passing checks from this session: 15 workspace/OCR rename safety cases, one index regression, path checks, and Rust static checks. The final version is production-built and its installer configuration, versions, and SHA-256 checksum are verified. No complete GUI walkthrough, fresh-install acceptance, real OCR, or connected-service validation was performed; no user business documents were read. No GitHub Actions workflows are configured.
- 复用本会话已通过的 15 项改名/OCR 安全用例、1 项索引回归、路径检查和 Rust 静态检查；最终版本完成生产构建、安装配置、版本及 SHA-256 核验。未进行完整界面走查、全新安装验收、真实 OCR 或联网服务验证，未读取用户业务正文；仓库未配置 GitHub Actions 工作流。

## v0.5.1 - 2026-10-24

### Improvements

- Directory filters prioritize exact directory-name or relative-path matches before partial matches, with ranking applied before pagination.
- Clearing file-search keywords returns focus to the search box while retaining other filters.
- The default README is now in English, with a complete Simplified Chinese edition, language switching, clearer Windows download instructions, and existing screenshots and demos.

### 修复与完善

- 目录筛选优先展示目录名或相对路径精确匹配的结果，在候选分页前完成排序，避免目标被大量模糊结果挤到后页。
- 清空文件搜索关键词后，焦点返回搜索框，方便继续输入；其他筛选条件保留。
- 默认 README 改为英文首页，提供完整中文版和语言切换，突出 Windows 下载与快速上手，并保留已有真实截图和演示。

### Compatibility / 使用说明

- Windows x64 and Microsoft Edge WebView2 are required. OCR models are bundled and run locally. The app and installer remain in Simplified Chinese; optional connected services may charge provider fees.
- 需要 Windows x64 和 Microsoft Edge WebView2；OCR 模型随安装包提供并在本机处理。软件界面和安装器仍为简体中文，可选联网服务可能产生服务商费用。
- Application build / 应用构建版本：`2026.1024.1522`。

### Verification scope / 验证范围

- Production build and installer checksum verification, with existing Rust static-check and test-target compilation results reused. No simulated tests, real OCR, or fresh-install verification in this release.
- 本次验证范围为程序编译、安装包构建及校验，复用已有 Rust 静态检查和测试目标编译结果；未运行模拟测试、真实 OCR 或全新环境安装验收，未读取用户业务数据。

## v0.5.0 - 2026-10-22

### 新增

- OCR 支持按首页关键词逐文件匹配配置；无唯一匹配或文字质量不足时保留文字供复核，可更换配置仅重新处理单个文件。
- 新增 OCR 一键任务，可组合识别、TXT / CSV / JSON 导出、改名预览或确认后的自动改名；中断后可仅继续后续步骤。
- 文件工作区支持跨层目录筛选，按目录名或相对路径查找，并与文件关键词、扩展名和修改时间组合使用。
- Ctrl+K 快捷面板增加常用工具和最近访问的文件、目录，支持应用内定位、分页选中及记录移除。
- 助理支持生成 Markdown，以及在已确认读取的 XLSX 副本中翻译指定文字单元格，保留其他样式、合并、数字与公式。

### 修复与完善

- 助理文件夹使用独立授权范围，支持授权范围内的绝对路径、子目录与分页查找，相关追问和续接保留目录范围。
- OCR 自动改名将名称截断、非法字符替换等命名警告纳入复核；继续任务时根据最新结果重新生成未执行项目的预览。
- OCR 导出先完整写入临时文件再发布；通过已保存的内容校验值恢复中断记录，无法确认的同名文件保留并另加序号新建。
- 兼容已有 OCR 配置、任务和改名记录；保留文件身份校验、不覆盖原文件和改名撤销机制。
- 应用构建版本同步为 `2026.1022.1606`。

### 使用说明与限制

- Windows x64 桌面版依赖 WebView2，离线 OCR 组件随安装包提供；联网模型服务可能产生费用，使用前仍需确认服务与数据范围。
- 自动匹配依赖已有配置的关键词，不代表模型置信度；自动改名首次启用或规则改变时需确认，需复核项不会直接处理。
- Excel 翻译只新建副本，不修改原文件；译文完整性、行高列宽仍需核对，替换单元格中的富文本会转为普通文字。
- 本次完成静态检查、测试目标编译和安装包构建；未运行模拟测试、真实 OCR 或实机安装验收，也未读取用户业务数据。人工验收范围见 [OCR 与文件工作区验收清单](docs/issues-9-12.md)。

## v0.4.0 - 2026-10-19

### 新增

- 联网搜索新增 DeepSeek 渠道，保留 Tavily；支持复用指定 DeepSeek 官方模型配置的密钥，或单独填写搜索 Key。
- DeepSeek 搜索优先使用返回的网页正文，缺失时使用摘要；支持按需额外抓取网页正文，默认关闭，并与搜索共用任务联网次数上限。
- 会话费用新增 DeepSeek Search / Fetch 按次明细，与模型 token 费用分别统计；保留请求时单价，后续回答失败或任务中断不丢失已记录费用，无法核实的请求标为待核实。
- 费用计价支持编辑搜索与抓取单价、来源及核对日期；连接测试费用在测试结果和联网活动中查看。
- AI 助手新增 PDF 创建，支持中文标题、段落与简单表格；排版完成后预览并逐文件确认保存，生成文件可在应用内预览。
- 文件列表及目录浏览支持 Windows 原生拖出文件和文件夹，可复制到资源管理器，或交给支持接收文件的其他应用。
- 新增 `Alt+1` 至 `Alt+5` 模块切换快捷键。

### 修复与完善

- 统一搜索配置与设置页的草稿、保存和撤销流程，修复保存成功后仍提示“未保存”、底栏无法保存或撤销搜索参数的问题。
- 调整搜索渠道与密钥来源的表单对齐，收起详细计费说明；明确区分密钥测试保存与模块参数保存。
- 搜索与网页抓取统一遵循仅本地模式、联网授权及本地资料会话隔离；更换渠道或凭据时停止旧请求，测试未启用渠道的密钥不会打断当前渠道搜索。
- 来源链接和生成报告区分搜索摘要、网页正文及截断状态，优先复用已有足够正文，避免重复抓取计费。
- 更新配置引导、数据与隐私说明，以及 DeepSeek 搜索、计费和保存状态的人工验收清单。
- 修复助理目录已经授权、生成文件却无法通过交付链接预览或打开的问题；文件浏览目录与助理目录仍分别授权。
- 改善 Office 文件保持打开时的读取兼容性；文件被独占、已移动、权限不足或在确认期间变化时，给出具体原因并停止读取。
- 修复助手收起后文件确认不可见的问题，确认窗口可独立显示；拒绝、取消及撤销权限后不执行待确认操作。
- 新配置默认任务等待提高至 30 分钟、单次请求 10 分钟；已有设置保留，低于推荐值时可查看调整建议，不改变用户的思考程度。
- 上下文接近容量时压缩发送副本中的历史回复和工具资料；超限时最多进行一次更强压缩重试，完整本地记录和当前用户约束保留。
- 继续未完成任务时保留原目标、范围及成功交付的文件，避免重复生成；任务目标和调度状态及时保存，应用中断后可继续处理。
- 修复多行流式事件解析及缺少完成原因仍被当成完整回复的问题；模型服务异常显示脱敏后的具体错误与请求标识。
- 重新排列常用工具设置中的类型、名称、分组、路径和操作按钮，修复分组输入过窄及不同宽度下的对齐问题。
- 减少操作界面的意外文本选中，保留输入与正文区域的正常复制能力。
- 应用构建版本同步为 `2026.1019.2128`。

### 使用说明与限制

- PDF 当前支持创建和本地预览，尚不支持通过助理工具读取 PDF 正文；生成文件仍只允许新建，不覆盖、修改或删除原文件。
- 模型连接使用 OpenAI 兼容接口；Anthropic Messages 协议尚未接入。服务地址、模型 ID、权限与余额仍需按厂商文档核对；更换模型后需重新确认助理目录授权，涉及本地资料时新建会话。
- Windows x64 桌面版依赖 WebView2，离线 OCR 组件随安装包提供。联网模型、搜索与抓取可能产生服务商费用，使用前会核对服务与数据范围。
- 已完成本机隔离流程回归与安装包构建，并由用户进行实际测试；未对所有模型服务和全新安装环境逐项验收。验证范围见[本版调整与验收清单](docs/next-release.md)。

## v0.3.0 - 2026-10-15

### 新增

- 首次配置引导，提供工作目录、模型与联网搜索的分步设置，以及 DeepSeek、Tavily 密钥获取说明。
- 隐私与联网设置，支持仅本地模式、按功能及服务授权、撤销授权和查看脱敏活动摘要。
- 独立模型连接配置。
- AI 助手新增专用工作区域，可在用户授权后读取本地资料，并将整理结果保存为新文件，具体用法见下文。
- 文件预览窗口支持拖动调整大小、方向键微调，并记住窗口尺寸。

#### AI 助手工作区域：读取资料与生成文件

在 AI 助手中用日常语言提出需求，即可让模型读取指定资料、提取信息、整理摘要，并生成可打开使用的文档。例如，将会议材料整理为 Word 纪要、将资料中的项目整理成 Excel 清单，或根据已有内容制作要点式 PPT。

文件工作台中添加的浏览、搜索目录，与这里的“助理工作目录”分别管理。添加索引目录不会自动允许 AI 读取正文；助理只能在另行选择并授权的专用文件夹内操作。

**如何开启与使用**

1. 打开“设置 → 助理配置 → 助理工作目录与文件权限”，选择一个本地专用文件夹，放入本次需要处理的资料。只选择或保存位置不会授予文件访问权限。
2. 勾选“允许助理在此目录读取文件内容和新建文件”，核对目录、当前模型服务与数据使用说明，再勾选风险确认并保存授权。
3. 返回 AI 助手，说明要读取的文件、处理目标及输出格式。文件可使用相对于助理工作目录的名称；读取子目录文件时，需提供相对路径。
4. 读取前核对确认框中的文件名、目录、格式、大小和模型服务；生成前检查文件名、格式及内容预览。逐项确认后才会读取正文或保存文件，保存成功后显示文件交付入口。

**支持范围**

| 操作 | 支持内容 | 当前限制 |
| :--- | :--- | :--- |
| 查看可用文件 | 列出助理工作目录根部支持的文件名及大小 | 最多展示 100 个文件，不读取正文，也不递归列出子目录文件 |
| 读取文字资料 | TXT、MD、CSV、JSON、HTML | 文本需为 UTF-8 编码；读取 HTML 时不执行其中的脚本或外部链接 |
| 读取 Office 资料 | Word DOCX、Excel XLSX、PowerPoint PPTX | 提取文字及单元格内容，不还原完整排版；Excel 只读取已有缓存值，不计算公式，缓存可能过期；不读取含宏的文档 |
| 新建普通文档 | TXT、Word DOCX、Excel XLSX、静态 HTML、PowerPoint PPTX | 支持标题、段落、简单表格与标题/要点幻灯片；Excel 内容写为文字，不提供复杂公式、宏或嵌入对象 |
| 新建交互网页 | 自包含的交互式 HTML，如简单网页、小游戏或交互图表 | 需额外授权；使用内联 CSS/JavaScript，不支持外部库、网络接口或浏览器持久存储 |

单个读取文件上限为 8 MB，返回给模型的文字最多 4 万字符，超出时截取并提示；Office 文档另有内部结构和解压大小限制。PDF、图片及旧版 DOC/XLS/PPT 不属于这项文件正文读取能力的支持格式。

生成文件只保存到助理工作目录根部，单个输出不超过 8 MB。当前仅支持新建，不支持覆盖、直接修改、删除或重命名原文件，也不执行本地程序。同名文件会提示换名，已有文件保留。

**可以这样提出需求**

以下文件名仅为用法示例，需先将相应资料放入已授权的目录：

- “读取 `会议记录.docx`，整理主要结论和后续事项，保存为 `会议纪要.docx`。”
- “读取 `资料/项目清单.xlsx`，按负责人整理一份新清单，保存为 `项目分工.xlsx`。”
- “读取 `方案说明.md`，整理成 5 页要点式演示文稿，保存为 `方案汇报.pptx`。”

**交互式 HTML 的额外授权**

基本文件读写权限不会自动开启脚本能力。需要制作交互网页时，须额外勾选“允许生成含脚本的交互式 HTML”，完成二次确认；每个文件保存前还需查看源码并确认脚本风险。完整源码上限为 1 MB。

应用只保存文件，不自动打开或执行。用户手动用浏览器打开后，代码在受限隔离容器中运行；不支持 CDN、外部资源、网络接口、localStorage、cookie、下载或动态代码求值，页面状态关闭后不保留。隔离措施不能代替代码审计或运行验证，生成成功不代表网页或游戏已经测试可用。

**授权与数据处理说明**

- 读取文件名和正文是为了交给当前模型处理，相关内容可能保存在模型服务及本机聊天记录中；该功能不等同于纯本地 AI 处理。授权前请核对资料是否适合发送给该服务。
- 目录权限默认关闭，每次正文读取和文件生成仍需单项确认。拒绝、取消或超时不会执行；单项文件确认最长等待 5 分钟，也受本次任务总预算限制。
- 只允许本地专用目录，不能授权磁盘根目录、整个个人目录、系统/应用目录或网络路径；拒绝通过链接或路径跳转访问目录外文件。配置导入、聊天指令或角色文件不能代替用户授权。
- 更换目录、模型配置、服务账号或更新密钥后，需要重新确认权限；涉及本地资料的旧会话不能直接转交给新服务继续处理，需新建会话并重新授权读取。
- 会话接触助理工作目录的文件名或正文后，将停止该会话的公开联网搜索；如需搜索公开资料，请另建会话。
- 可在同一设置页查看近期文件操作记录、撤销读写授权，或清空目录设置。撤销会取消涉及文件的运行中任务，但不会删除已有文件或聊天，也无法收回已发送给模型的内容；关闭交互网页权限不会停止外部浏览器中已打开的网页。

更多权限细节见 [助理文件工作目录与安全边界](docs/assistant-workspace-security.md)。

### 修复与完善

- 收集箱显示条目拖拽手柄，可直接拖入四象限归类。
- OCR 改名提供逐项预检、异常排除和部分成功统计，支持失败项重试、异常 CSV 导出与撤销重试，兼容旧记录。
- Tavily 连接测试与启用分开处理，新密钥测试成功后再保存；仅本地模式及授权撤销可阻止相关联网请求。
- WebView2 下载与安装失败时显示中文恢复说明和微软官方下载入口，并修正安装路径引号。
- 扩充六类 OCR 示例配置、虚构演示资料生成脚本及使用指南，更新产品说明和演示图片。
- 应用构建版本同步为 `2026.1015.2117`。

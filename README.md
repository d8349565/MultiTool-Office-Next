[English](README.md) | [简体中文](README.zh-CN.md)

# MultiTool Office Next

**Find files, preview documents, and rename scans in one Windows desktop app.**

MultiTool Office Next (MTO) is a free, open-source toolbox for column-based file browsing, local file search, document previews, and offline OCR batch renaming. Browsing, search, preview, and default OCR run on your PC without an app account or AI API key. The AI assistant uses a model service you choose to connect.

[**Download for Windows x64**](https://github.com/d8349565/MultiTool-Office-Next/releases/latest) · [Quick start](#quick-start) · [Features](#features) · [Report an issue](https://github.com/d8349565/MultiTool-Office-Next/issues)

![Windows x64](https://img.shields.io/badge/Windows-x64-0078D4?logo=windows) [![License: Apache-2.0](https://img.shields.io/badge/License-Apache--2.0-blue)](LICENSE)

**Current app and installer language: Simplified Chinese.**

## Installation

1. Open the [latest release](https://github.com/d8349565/MultiTool-Office-Next/releases/latest).
2. For a Start menu entry, download the **installer** ending in `_x64-setup.exe`, follow the wizard, and open **MultiTool Office Next**.
3. For a single download you can run directly, choose the **standalone executable** ending in `_x64-portable.exe`. It unpacks the application and components into a temporary folder and cleans up on normal exit from the tray. Both editions use the current Windows user's application settings and OCR task history.

Both editions require **Windows x64 and Microsoft Edge WebView2** and include the offline OCR models. The installer can help obtain a missing WebView2 runtime. The app window uses the name **MultiTool Office**.

The app is free to use. Optional model and search services may require provider accounts and paid API access. See the release notes for what the downloadable build includes. The `main` branch may contain newer fixes.

## Quick start

1. **Add a working folder:** in the first-run setup or File Workspace (`文件工作区`), choose `添加工作目录` and wait for local indexing. You can skip AI setup.
2. **Find a file:** press `Ctrl + F` and enter part of its filename.
3. **Check its contents** by tapping `Alt` once and moving the pointer over files. Press `Alt` again or `Esc` to exit. Double-click to open a file in the default application.

You can now browse folder levels, search your selected working folders, and preview files from one window.

## Screenshots

Screenshots and GIFs come from existing app builds; some controls have changed in newer versions.

| Light mode | Dark mode |
| :---: | :---: |
| ![Column-based file browsing with a local PDF preview in light mode](images/light.png) | ![The file workspace and preview panel in dark mode](images/dark.png) |

## Features

### File browsing and local search

Keep several folder levels visible while moving through project or client folders.

- Drop files from File Explorer onto the file list to copy them into the current folder. To choose a destination, drop on a folder or breadcrumb. During a global search, pick a specific folder. Original files stay in place and duplicate names get a number.
- Search filenames across your configured working folders; narrow results by file extension, modification date, or path.
- Filter folder names directly in the visible directory levels, within each level’s selected parent. The selected path stays visible; use × to clear the filter and restore the lists.
- Clear file-search keywords with × while retaining other filters.
- Copy names or paths, open files in their default applications, or reveal them in Windows File Explorer.
- Rename one file or folder using the selected-item action or `F2`. Extensions are preserved by default. Edit the name and press Enter or confirm once; rename history supports persistent records and guarded undo.

Renaming is restricted to ordinary objects inside local working folders and never replaces an existing target. Identity and state checks use Windows file IDs, sizes, and timestamps, without reading document bodies. Case-only changes, links, protected objects, target paths over 240 UTF-16 units (including descendants), and folders exceeding 10,000 descendants are currently rejected. Uncertain interrupted operations require manual review. Running OCR tasks block renaming, and affected OCR results must be imported again.

The index stores filenames, paths, and other metadata. Search does not index document body text.

<details>
<summary>Watch file browsing and search</summary>

![Navigating folder columns and searching for files](images/快速检索.gif)

</details>

### Local document previews

Tap `Alt` or enable hover preview above the file list. Release the key and move the pointer between files to preview them. Press `Alt` again or `Esc` to exit. Press `Ctrl + Enter` on a focused file, click the preview button, or click the pin in the preview to keep it open. `Ctrl + click` is reserved for multi-selection.

The preview starts in the bottom-right corner. Drag its title to move it, or its top-left or bottom-right corner to resize it. Position and size are remembered locally for the current user. Focus the title or a resize handle and use the arrow keys for fine adjustments.

- Preview PDF, common image formats, text, Markdown, CSV, Word (`.docx`), Excel (`.xls`, `.xlsx`), and PowerPoint (`.ppt`, `.pptx`).
- Turn PDF, rendered Word and PowerPoint pages, switch Excel worksheets, and resize the preview window.
- Preview content stays local and is not automatically added to AI conversations. Macros, formulas, and scripts are not executed.

Word and PowerPoint first use an installed local Office, WPS, or LibreOffice engine to render pages, preserving pagination, fonts, images, tables, and slide layouts. The first preview can take a few seconds; turning pages reuses the conversion. Conversion uses disposable copies without changing or uploading the source. Animations and videos appear as static pages. If no suitable engine is available, conversion fails, or a file contains external resources or active content, the preview explains why it falls back to text. Missing fonts and differences between rendering engines can still affect layout.

In the Excel grid, drag to select cells or click a row or column heading. Press `Ctrl+C` to copy visible values and `Ctrl+V` in Excel or WPS to paste them in rows and columns. Selecting a cell pins the preview. You can also paste text into the preview with `Ctrl+V` and undo with `Ctrl+Z`. These temporary changes disappear when the preview closes. The original file and print layout stay unchanged.

Excel previews have row, column, and content limits and use cached formula values. `.xls` previews show cell values. Use the original application to save changes.

### Offline OCR and batch renaming

The region editor and OCR check page orientation before extracting fields. Simple text PDFs can be read directly. Recognition alone leaves the files unchanged. If a region cannot be matched reliably, review the proposed name before applying it.

In OCR settings, select automatic concurrency or choose 1–8 files at once. Automatic mode processes scans one file at a time and reuses one model when the app has at most 8 logical CPUs, the machine has at most 8 GiB of RAM, or less than 6 GiB of RAM is available. In this mode, 4 logical CPUs use 2 inference threads and 8 use 4. Larger machines can process several files in parallel. The text recognizer reuses working memory when enough RAM is available. Renames follow the input order, and the file list shows elapsed time for the batch.

Import scanned PDFs or images, extract fields such as company, date, and document number, and assemble filenames using your rules.

**Add files → match or select a profile → recognize and rename in one click → view the results.**

- Local OCR supports label-based extraction, regular expressions, drawn regions, and date normalization.
- Match profiles per file using first-page keywords. Ambiguous matches or low-quality text stay available for review; change the profile and retry only the affected file.
- Reuse, import, and export profiles, or ask the optional AI service to draft one for review.
- Edit extracted values, inspect their sources, export results, and retry failed or interrupted items.
- The one-click action runs OCR and renames eligible files using the selected profiles, without another rename button or filename confirmation. Optional TXT / CSV / JSON export settings are retained. Uncertain results and errors are held for review; use the OCR-only action for the step-by-step flow.
- Invalid filename characters such as slashes are automatically replaced with underscores without requiring review. Extracted values and exports retain the original text; truncated names and uncertain recognition still require review.
- Renaming checks file state and naming conflicts, reports partial failures, and supports undo. Export an exceptions CSV and retry failed undo operations after resolving file locks or conflicts.

When OCR confirms a 90°, 180° or 270° correction on a recognized PDF page, renaming saves the corrected orientation without rasterizing the document or keeping an extra copy. Undo restores the original filename and reverses the recorded rotations. The saved PDF may differ from the original at the byte level. If the original name is taken or the file changes, undo stops. Pages outside the selected range stay unchanged. Slight skew correction is used only for recognition. Signed or encrypted PDFs requiring a turn are left untouched.

See the [OCR profile and example guide](ocr-samples/OCR提示词与案例使用指南.md) (Chinese) for purchase contracts, quotations, delivery notes, and other forms.

<details>
<summary>Watch OCR extraction and batch renaming</summary>

![Importing documents, reviewing extracted fields, and batch renaming files](images/OCR演示.gif)

</details>

### Optional AI assistant

Connect your own model service to ask for file searches, check whether related files are missing, or prepare a document from the results. For example: “List folders that contain Contract.docx but are missing Contract.pdf.”

- Tool calls are shown as the assistant works. Public web search is optional through Tavily or DeepSeek; image questions require a vision-capable model.
- Reading document contents or creating files requires a separately authorized assistant folder and confirmation for each operation.
- Create basic TXT, Markdown, Word, Excel, PowerPoint, HTML, and PDF documents. Outputs focus on text, simple tables, and bullet slides; new files do not overwrite existing ones.
- PDF creation and local preview are supported; reading PDF body text through the assistant is not currently supported.

Extra DeepSeek page fetching is off by default and shares the task's web-request limit with search. Connected services send relevant information to your chosen providers. See [Privacy and data](#privacy-and-data).

<details>
<summary>Watch the AI assistant search public information</summary>

![The AI assistant searching public sources and organizing a response](images/AI助理资讯搜索.gif)

</details>

### Everyday tools

| Tool | What you can do |
| :--- | :--- |
| Quick panel | Press `Ctrl + K` to see up to five recently opened files or folders, with more available on demand. Search by name or path to locate files and folders or launch matching tools. Only files and folders you open appear in history. Use `Ctrl + Shift + Space` to bring the app back from another application. |
| Tasks and reminders | Organize work in a quadrant or list view, add dates and steps, and restore deleted tasks. |

Tasks with a specific date and time can remind you 10 minutes before they are due. The app must remain running; closing the main window can leave it in the system tray.

<details>
<summary>See the quick panel and task views</summary>

![Quick panel showing recently opened files and folders with their locations](images/ctrl+k.png)

![Tasks organized in a quadrant view](images/todo.png)

</details>

## Optional AI setup

You can reopen the setup guide from `配置引导` in the top bar or from Settings. Local file tools and default OCR work without completing this setup.

<details>
<summary>Connect a model and optional web search</summary>

1. **Model:** create an API key on the [official DeepSeek platform](https://platform.deepseek.com/api_keys), or use another OpenAI-compatible service. In `模型参数` (Model parameters), check the endpoint and model, enter the key, test and save, then choose `使用此配置` (Use this configuration). Existing configurations are retained.
2. **Web search:** in `联网搜索` (Web search), select Tavily or DeepSeek. DeepSeek can reuse a saved official DeepSeek model profile or use a separate search key. Tavily requires its own key from the [Tavily platform](https://app.tavily.com/). After a successful test, enable search and choose `保存此模块` (Save this module). A successful search test does not configure an AI model.
3. **Page content and costs:** DeepSeek search uses page content when available and otherwise uses summaries. Extra page fetching is off by default. DeepSeek Search / Fetch costs are included in session costs; review their prices in `费用计价` (Pricing). See the [search and billing guide](docs/deepseek-search.md) (Chinese).

Connection tests send fixed test content, not your business files, and may incur provider charges. Invalid replacement keys do not replace existing valid keys. DeepSeek search-test costs appear in the test result and network activity.

</details>

## Keyboard shortcuts

Use Settings → Keyboard Shortcuts to change or disable page, search, and quick launcher bindings, or to restore the defaults below.

| Shortcut | Action |
| :--- | :--- |
| `Ctrl + F` | Focus file, tool, or task search in the current view |
| `Alt` | Toggle hover preview |
| `Ctrl + left-click` / `Ctrl + Space` | Toggle file selection for batch import with Send to OCR |
| `Ctrl + Enter` | Keep a file preview open |
| `Ctrl + K` | Toggle the quick launcher |
| `Ctrl + Shift + Space` | Bring the desktop app back and open the launcher |
| `Alt + 1` / `Alt + 2` / `Alt + 3` / `Alt + 4` | Open File Workspace, Tools, Document OCR, or Tasks, respectively |
| `Esc` | Close the current dialog or preview |

## Privacy and data

| Operation | Data handling |
| :--- | :--- |
| Browsing, indexing, and file search | Local metadata processing: filenames, paths, size, and dates; document body text is not indexed. |
| Document preview | Reads limited content from the selected file locally; does not upload it or automatically include it in AI context. |
| Default OCR | Reads selected PDFs or images and extracts text locally. |
| AI assistant and AI profile drafting | Sends relevant input to the configured model service. Assistant requests can include chat history, images, role files, filenames, full paths, and document content you approved for reading. |
| Tavily / DeepSeek search and optional fetching | Sends public queries or URLs to the selected provider and passes returned material to the model. A session that has accessed local workspace material cannot continue with public search or fetching. |

File-browser folders and the assistant's authorized read/create folder have separate permissions. API keys are stored in **Windows Credential Manager**. Conversations, OCR results, tasks, and generated files may remain on your PC until you clear them.

Connected features request consent on first use and when the service, account, or data scope changes. In `隐私与联网` (Privacy and network), revoke consent, enable local-only mode, or inspect activity. Local-only mode blocks application API requests while local file tools and OCR remain available.

Activity keeps metadata and DeepSeek tool-cost snapshots for up to 30 days and 1,000 entries, without additionally recording body text, full file paths, or keys. Setup progress, consent, and activity records are not transferred with exported settings.

Further details (Chinese): [Usage and data safety](USAGE_AND_PRIVACY.txt) · [Assistant folder permissions](docs/assistant-workspace-security.md) · [Release changes and manual checks](docs/next-release.md).

## Troubleshooting

- **WebView2 is missing or installation fails:** install the runtime using [Microsoft's official WebView2 download](https://developer.microsoft.com/en-us/microsoft-edge/webview2/), then run the app installer again.
- **A model or search connection test fails:** check the key, account balance, model permissions, endpoint, and network using the reported error.
- **Document formatting looks different:** previews and AI-created documents have the limits described above. Open the file in its original application for full layout and editing.

## Contributing

Bug reports, feature requests, and pull requests are welcome. When [opening an issue](https://github.com/d8349565/MultiTool-Office-Next/issues), include the app version, Windows version, and steps to reproduce. See [CHANGELOG.md](CHANGELOG.md) for release history (Chinese).

<details>
<summary>Build and run from source on Windows</summary>

The desktop app uses Tauri 2, React, TypeScript, and Rust. Development requires Windows x64, Node.js/npm, Rust, and Windows C++ build tools with the SDK. Building the OCR component requires **64-bit Python 3.12**.

```powershell
git clone https://github.com/d8349565/MultiTool-Office-Next.git
cd MultiTool-Office-Next
npm.cmd ci
npm.cmd run ocr:build
npm.cmd run desktop
```

The desktop workspace should open. Use `npm.cmd run package:keep` to create the Windows installer and standalone executable at the current project version. See [package.json](package.json) and the [Windows build script](scripts/windows.ps1).

</details>

## License

[Apache License 2.0](LICENSE). Copyright 2026 Lee; see [NOTICE](NOTICE) for attribution. Third-party dependencies, fonts, and icons retain their respective licenses.

<div align="center">

<img src="assets/logo_app.png" alt="BlinkFind Logo" width="104" />

# BlinkFind

**Fast, lightweight local file, media, document, and Windows settings finder with a built-in Storage Cleaner and Duplicate Finder.**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Built%20with-Rust-orange.svg)](https://www.rust-lang.org/)
[![Platform: Windows](https://img.shields.io/badge/Platform-Windows%2010%2F11-2563EB.svg)](#build-from-source-windows)
[![Release](https://img.shields.io/github/v/release/MhDTam/BlinkFind?label=Release)](https://github.com/MhDTam/BlinkFind/releases/latest)
[![Microsoft Store](https://img.shields.io/badge/Microsoft%20Store-Get%20it%20on%20Windows-0078D4?logo=windows&logoColor=white)](https://apps.microsoft.com/detail/9NRJ1TFG5KCX)

<br />

<a href="https://apps.microsoft.com/detail/9NRJ1TFG5KCX"><strong>Get on the Microsoft Store</strong></a> · <a href="https://github.com/MhDTam/BlinkFind/releases/latest"><strong>GitHub Releases (Portable + Auto-Update)</strong></a>

<br />

<img src="docs/screenshots/full-search.png" alt="BlinkFind Full Search & Live Preview (Light Mode)" width="100%" />

</div>

---

## Screenshots

| Full Search & Preview (Dark) | Mini Floating Launcher (`Alt+Space`) |
| :---: | :---: |
| ![Full Search Dark](docs/screenshots/full-search-dark.png) | ![Mini Search](docs/screenshots/mini-search.png) |

| Storage Cleaner — Largest Files | Storage Cleaner — Folder Sizes (Drives) |
| :---: | :---: |
| ![Largest Files](docs/screenshots/cleaner-largest.png) | ![Folder Sizes Drives](docs/screenshots/cleaner-folders-drives.png) |

| Folder Sizes Drill-Down (Light) | Folder Sizes Drill-Down (Dark) |
| :---: | :---: |
| ![Folder Sizes Light](docs/screenshots/cleaner-folders.png) | ![Folder Sizes Dark](docs/screenshots/cleaner-folders-dark.png) |

| Duplicate Finder — BLAKE3 (Light) | Duplicate Finder — BLAKE3 (Dark) |
| :---: | :---: |
| ![Duplicates Light](docs/screenshots/cleaner-duplicates.png) | ![Duplicates Dark](docs/screenshots/cleaner-duplicates-dark.png) |

| Clipboard History | Settings (English & Arabic RTL) |
| :---: | :---: |
| ![Clipboard History](docs/screenshots/clipboard.png) | ![Settings Arabic Dark](docs/screenshots/settings-ar-dark.png) |

---

## Highlights

- **Instant Local Search across Millions of Files** — Zero-copy Win32 memory-mapped index (`index_v4.bin`) with NTFS MFT scanning, parallel fallback walker, and streaming delta updates.
- **Smart Bilingual Search (AR ↔ EN)** — Full Arabic shaping/RTL rendering, cross-language concept/synonym matching, and optional local offline document body indexing (PDF, DOCX, XLSX, PPTX, TXT, MD).
- **Mini & Full Modes** — Compact floating launcher (`Alt+Space` default) that expands smoothly with results, or full finder with Scopes, Drives, Live Preview, Inline Thumbnails, and Clipboard History.
- **Storage Cleaner** — Three calm, unified views:
  - **Largest Files** with category/drive filtering and proportional share bars.
  - **Folder Sizes** grouped disk-first with interactive stacked drive bars and safe Recycle Bin actions.
  - **Duplicates (BLAKE3)** with fast two-stage hashing, automatic Recycle Bin/system exclusions, collapsible groups, and exportable AI-ready Markdown reports.
- **Built-in In-App Auto-Updater (GitHub Builds)** — Portable/GitHub builds check silently for new releases via native Windows WinHTTP, verify SHA-256 checksums, and update cleanly in place. Microsoft Store (MSIX) installs automatically disable self-updating and receive updates exclusively through the Store.
- **Private & Local-First** — Zero telemetry, zero analytics, and zero cloud uploads. Your files and index stay on your PC.
- **Ultra-Light Footprint** — Resident Win32 tray daemon uses **~2.2 MB committed / ~0.2 MB working set and 0.00% CPU**. Open window uses **~33 MB active RAM** on 3.1M+ indexed files and launches in **~97 ms**.

## Download

Download the latest portable Windows release from [GitHub Releases](https://github.com/MhDTam/BlinkFind/releases/latest) (`BlinkFind-v1.0.0-windows-x64.zip`). Extract and run `blinkfind.exe`. Future updates arrive inside the app automatically.

## Search Syntax

Plain words match the file name or its folder, and every word must match. Quote a phrase to keep it together, e.g. `"quarterly report"`. You can also narrow a search with the filters below — they combine freely with plain words.

| Syntax | Example | What it does |
| --- | --- | --- |
| `ext:` | `ext:pdf,docx` | Only these extensions (comma-separated; a leading dot is fine) |
| `*.ext` | `*.pdf` | Shorthand for one extension |
| `type:` | `type:image` | Only a category: `image`, `video`, `audio`, `doc`, `code`, `archive`, `folder`, `app`, or `setting` (aliases like `img`, `vid`, `music`, `docs` work too; combine with commas, e.g. `type:image,video`) |
| `size:` | `size:>100mb` | File size, with `>`, `>=`, `<`, or `<=` and units `b`, `kb`, `mb`, `gb` (a bare value like `size:10mb` means at least that size) |
| `dm:` | `dm:week` | Modified recently: `today`, `week`, `month`, `year`, or a year like `dm:2025` (modified in or after that year) |
| `path:` | `path:downloads` | The containing folder path contains this text |
| `content:` | `content:invoice` | Text inside the file contains this word (files up to 16 MB) |
| `!term` / `-term` | `!temp` | Exclude results whose name or folder contains the term |
| `r:` | `r:^invoice.*\.pdf$` | Match the file name against a regular expression (case-insensitive) |
| `*` / `?` | `report_202?.pdf` | Wildcards in a name: `*` matches any run of characters, `?` matches one |

Filters combine, so a single query can say a lot:

```text
ext:mp4,mkv size:>100mb dm:week !temp holiday
type:doc path:documents content:invoice
dm:today type:image
```

A few plain-language phrases are understood as well — for example, `big videos` or `photos today` add the matching type, size, and date filters for you. Finally, start a query with `>` to search commands and Windows settings instead of files, e.g. `> bluetooth`.

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Alt+Space` | Toggle BlinkFind (configurable in Settings) |
| `Ctrl+E` | Switch between Mini and Full mode |
| `Enter` | Open selected file or folder |
| `Ctrl+Enter` | Reveal in Windows Explorer |
| `Tab` | Toggle Live Preview |
| `Esc` | Clear search / collapse to Mini / close to tray |

## Build from Source (Windows)

Requirements: Rust (stable, `edition = 2024`), Windows SDK (`rc.exe`).

```powershell
cargo test
cargo build --release
```

The standalone executable is output to `target/release/blinkfind.exe`.

### CLI Modes

- `blinkfind.exe` — Starts the lightweight tray daemon (if not already running) and opens the UI.
- `blinkfind.exe --daemon` — Runs only the lightweight background tray & global hotkey daemon.
- `blinkfind.exe --ui [--mode mini|full] [--path <dir>] [--rebuild]` — Opens the UI directly.

## Microsoft Store Packaging (MSIX)

See [STORE_SUBMISSION.md](STORE_SUBMISSION.md) and `packaging/msix/build_msix.ps1`.

## Privacy & License

- [Privacy Policy](PRIVACY.md) — Local-first, zero telemetry, optional GitHub release update check (disabled on Microsoft Store builds).
- [Security Policy](SECURITY.md)
- [MIT License](LICENSE)

---

## ملخص بالعربية

تطبيق **BlinkFind** هو محرك بحث محلي فائق السرعة وخفيف الوزن لملفات وصور وفيديوهات ومستندات وإعدادات ويندوز، مع منظّف مساحة ومكتشف ملفات مكررة بواجهة زجاجية هادئة تدعم العربية والإنجليزية والوضعين الفاتح والداكن. يتضمن التطبيق تحديثاً تلقائياً مباشراً لإصدارات GitHub (يتوقف تلقائياً في نسخ متجر مايكروسوفت)، ويعمل محلياً بالكامل دون جمع بيانات أو تتبّع.

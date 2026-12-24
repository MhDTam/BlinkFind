# Changelog

## 1.0.2 — 2026-12-24

- **In-app updater**: every update is checked against its published SHA-256 checksum before it is installed. When the check fails or cannot run, nothing is installed and the app says so in English or Arabic.

## 1.0.1 — 2026-12-21

### Highlights
- **Settings Workspace Redesign (`/unslop`)**: Calm two-column drafting-glass layout with quiet sidebar navigation, monochrome vector icons, muted section headings, neutral hairline cards, unified sliding segmented controls (`English | العربية`, `Light | Dark`), and refined non-neon toggle switches.
- **Full Arabic RTL Mirroring**: Entire Settings workspace (sidebar moves right, labels align right, controls align left, sliders and toggles fill/slide right-to-left, RTL search input), Header (logo & nav mirrored right-to-left), and Footer (status right, shortcuts and controls left) now mirror naturally in Arabic.
- **Zero-Bleed Opaque Window-Only Screenshots**: Recaptured all 12 documentation/Store screenshots at 100% opacity with clean transparent rounded corners.

## 1.0.0 — 2026-12-21

### Highlights
- **Initial public release** of BlinkFind for Windows (x64).
- Zero-copy Win32 memory-mapped file index (`index_v4.bin`) for instant startup (~97 ms) and minimal RAM footprint.
- Split lightweight resident tray/hotkey daemon (`--daemon`, ~2.2 MB committed / ~0.2 MB working set / 0.00% CPU) and instant foreground UI (`--ui`, ~33 MB active RAM on 3.1M+ files).
- Full bilingual **English & Arabic (RTL)** interface with identical **Light (Porcelain Frost)** and **Dark** themes.
- Local offline bilingual concept/synonym and document-body search (`doc_index_v1.zst`).
- Redesigned **Storage Cleaner** with smooth soft animations:
  - **Largest Files** summary card, category/drive filters, and proportional share bars.
  - **Folder Sizes** disk-first overview with interactive stacked drive bar and drill-down actions.
  - **Duplicates (BLAKE3)** with fast per-drive sequential hashing, Recycle Bin/system exclusions, collapsible groups, and exportable AI-ready Markdown reports.
- Explorer right-click integration (`Search here with BlinkFind`), Clipboard History, Quick Preview, and high-DPI vector Radar Pupil icon with 9-frame `.ico`.
- Windows `VERSIONINFO` resource metadata and Microsoft Store MSIX packaging scripts.

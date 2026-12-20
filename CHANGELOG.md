# Changelog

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

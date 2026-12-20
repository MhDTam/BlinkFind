# Microsoft Store Submission Guide — BlinkFind

## 1. Prerequisites
- A **Microsoft Partner Center** individual or company developer account.
- Reserve the app name **`BlinkFind`** under **Apps and games → New product → MSIX or PWA app**.
- Copy your exact **Package Identity Name**, **Publisher (`CN=...`)**, and **PublisherDisplayName** from **Product management → Product identity**.

## 2. Build the Store-Ready MSIX Package
```powershell
.\packaging\msix\build_msix.ps1 `
  -Version "1.0.0.0" `
  -IdentityName "YOUR_PARTNER_CENTER_NAME" `
  -Publisher "CN=YOUR_PARTNER_CENTER_GUID" `
  -PublisherDisplayName "YOUR_DISPLAY_NAME"
```
This outputs `dist/BlinkFind-1.0.0.0-x64.msix`. (Microsoft Store signs the package automatically during certification, so no paid code-signing certificate is required to upload!)

### Local Sideload Test (Optional)
Create a temporary self-signed certificate and pass `-PfxPath` to test installation locally before uploading.

## 3. Required `runFullTrust` Justification (Copy & Paste)
> BlinkFind is a native Win32 desktop file search and storage cleaner utility for Windows. It requires `runFullTrust` to index user-selected local drives/folders for fast offline search, read file metadata, extract text excerpts from local documents when enabled, move user-confirmed files to the Windows Recycle Bin, and register a global hotkey and system tray icon. BlinkFind makes zero network requests and collects no personal data.

## 4. Partner Center Fields Checklist
- **Category:** Utilities & tools → File managers
- **Privacy Policy URL:** `https://github.com/MhDTam/BlinkFind/blob/main/PRIVACY.md`
- **Support / Website URL:** `https://github.com/MhDTam/BlinkFind`
- **Age Rating:** Complete the IARC questionnaire (no user-generated content, no violence, no network/chat — rated **3+ / Everyone**).
- **Store Listing Icons & Screenshots:**
  - `packaging/msix/Assets/StoreListing_300x300.png` (`300x300`)
  - Capture 3–5 clean screenshots (`1366x768` or `1920x1080`):
    1. Mini Search (Light)
    2. Full Search + Live Preview (Light)
    3. Storage Cleaner → Duplicates (Light)
    4. Storage Cleaner → Folder Sizes (Light & Dark)
    5. Settings (Arabic RTL)

## 5. Store Listing Copy (Ready to Paste)

### English
**Short description:** Fast, ultra-light offline file, media, document, and Windows settings search with a built-in Storage Cleaner and Duplicate Finder.

**Full description:**
BlinkFind replaces slow built-in file search with instant, zero-lag local search across millions of files. Featuring a calm frosted-glass interface in both Light and Dark themes with full English and Arabic (RTL) support, BlinkFind stays completely offline and private.

- Instant search across files, folders, images, videos, documents, and Windows settings.
- Memory-mapped local index for fast startup (~97 ms) and tiny background footprint (~2.2 MB committed, 0% CPU).
- Smart bilingual concept search (Arabic ↔ English) and optional local document text search.
- Built-in Storage Cleaner: Largest Files, disk-first Folder Sizes, and fast BLAKE3 Duplicate Finder with safe Recycle Bin removal and exportable reports.
- Global hotkey (`Alt+Space`), Mini & Full modes, live media preview, clipboard history, and Explorer context menu integration.

### العربية
**الوصف المختصر:** محرك بحث محلي فائق السرعة وخفيف جداً لملفات وصور وفيديوهات ومستندات وإعدادات ويندوز، مع منظّف مساحة ومكتشف ملفات مكررة يعمل دون إنترنت وبخصوصية تامة.

**ملاحظة مهمة حول ميزة التوافق مع المتجر:** عند التشغيل داخل حزمة المتجر، لا يقوم البرنامج بتعديل مفاتيح التشغيل التلقائي إلا عند تفعيل المستخدم، وتستخدم حزمة المتجر `windows.startupTask` رسمياً.

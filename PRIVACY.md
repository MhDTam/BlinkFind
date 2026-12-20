# Privacy Policy — BlinkFind

**Effective Date:** December 21, 2026  
**Publisher:** MhDTam

## Summary

BlinkFind is a **100% offline, local-only** Windows desktop application. It does **not** collect, transmit, sell, or share any personal data, file names, file contents, clipboard history, or usage analytics.

## Data Processed Locally on Your Device

All data BlinkFind accesses remains strictly on your local computer inside standard Windows user directories:

- **File Index Cache (`%LOCALAPPDATA%\BlinkFind\BlinkFind\cache\index_v4*.bin`):** Stores local file names, folder paths, sizes, and modification timestamps so searches complete in milliseconds.
- **Local Document Search Cache (`%LOCALAPPDATA%\BlinkFind\BlinkFind\cache\doc_index_v1.zst`):** Only created when local document search is enabled in Settings; stores normalized excerpts from user document folders for offline search.
- **Configuration & Clipboard History (`%APPDATA%\BlinkFind\BlinkFind\config\`):** Stores your chosen theme, language, hotkey, search scopes, and (if enabled) local clipboard history.

You can disable clipboard history or local document indexing, clear caches, or uninstall the app at any time from Settings or Windows.

## Network Access & Third Parties

BlinkFind performs **no telemetry, analytics, advertising, or personal data transmission**.

- **Microsoft Store builds:** Make **zero** outbound network requests; updates are handled entirely by the Microsoft Store.
- **Direct GitHub builds (optional):** If enabled in Settings (`auto_check_updates`), BlinkFind performs a standard anonymous HTTPS `GET` request to `https://api.github.com/repos/MhDTam/BlinkFind/releases/latest` strictly to check for newer app versions. No personal information, file names, or system identifiers are sent. You can disable this check at any time in Settings.

## File Safety

When you choose to remove files or duplicates inside Storage Cleaner, BlinkFind moves them to the **Windows Recycle Bin** after confirmation. It never permanently deletes files automatically.

## Contact

For privacy questions or support, please open an issue at:  
https://github.com/MhDTam/BlinkFind/issues

# Security Policy

## Reporting a Vulnerability

If you discover a security issue in BlinkFind, please avoid opening a public issue containing exploit details. Instead, report it privately via GitHub Security Advisories:

https://github.com/MhDTam/BlinkFind/security/advisories/new

## Security Model

- BlinkFind operates **100% offline** with no listening network ports or outbound requests.
- File deletions triggered from Storage Cleaner always use the **Windows Recycle Bin** with explicit user confirmation.
- Duplicate scanning excludes `$RECYCLE.BIN` and `System Volume Information` by default.
- All configuration, index caches, and clipboard history are stored strictly inside the current user's `%APPDATA%` and `%LOCALAPPDATA%` folders.

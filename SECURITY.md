# Security Policy

## Supported Versions

| Version | Supported |
| --- | --- |
| 0.1.x | Yes |

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report vulnerabilities privately through GitHub Security Advisories:
https://github.com/cael-apps/caelrename/security/advisories/new

Include a clear description of the issue, reproduction steps (or a minimal fixture folder), and the affected version.

## Security Architecture Summary

CaelRename treats all scanned files, folders, media metadata tags, regex patterns, presets, and locale catalogs as untrusted input:
- **Strictly offline:** Zero HTTP/socket client or server crates are used; CaelRename never performs telemetry, update checks, or background network requests. (Note: `cael-core v0.7.0` enables `Win32_Networking_WinHttp` on Windows for its unused `updater` module, which CaelRename never calls or exposes.)
- **Directory confinement:** Replacement outputs are rejected if they contain `..`, leading slashes, any path separator (`/` or `\`), drive prefixes, colons/NTFS Alternate Data Streams, NUL bytes, or illegal control characters.
- **Symlink non-dereference:** UNC network shares, raw device paths, symlinks, and disallowed Windows reparse points are blocked before metadata/open calls, never followed during scanning or tag reading, and excluded from renaming.
- **ReDoS immunity:** Regular expressions use Rust's linear-time `regex` crate exclusively (no backtracking engines) with explicit pattern-length (512 chars) and compiled-automaton size caps.
- **Non-clobber & transactional rollback:** Two-phase staging handles cyclic swaps and Windows case-only renames without overwriting untouched existing files; mid-batch failures automatically roll back completed steps in reverse order.
- **UI hardening:** Every WebView render uses a fresh 128-bit CSP nonce (`default-src 'none'`), strips Unicode bidirectional (BiDi) override/isolate controls in display strings, and escapes dynamic output via safe DOM APIs.
- **Single-instance IPC:** Windows named pipes enforce `PIPE_REJECT_REMOTE_CLIENTS` and owner SID; Linux Unix domain sockets live in `$XDG_RUNTIME_DIR` with `0600` permissions.

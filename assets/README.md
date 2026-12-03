# Application assets

The Rust application embeds its runtime assets from this directory. Production
Rust builds and release packaging do not read files from the C# `src/` tree.

| Directory | Contents |
| --- | --- |
| `desktop/fonts` | Bundled Inter fonts and their SIL Open Font License |
| `desktop/icons` | Settings and connection icons |
| `desktop/TapMyPC.ico` | Windows executable and tray icon |
| `web` | Browser remote HTML, JavaScript and CSS |
| `windows` | PowerShell helper for verified capture-service setup |

These files were copied byte-for-byte from the preserved C# reference. That
reference retains its original copies so it can still build independently.
Change current application assets here; do not synchronize new behavior into
the frozen reference copies. Git reuses identical blobs for the initial copies.

Keep the font license and existing third-party notices when packaging. The
capture helper runs under built-in Windows PowerShell and contains small inline
C# Win32 declarations for pipe verification and INI access. It does not reference
the retained C# projects, require a separate .NET 10 deployment, or stay resident.
See [the architecture](../docs/architecture.md) and
[C# reference guide](../docs/csharp-reference.md).

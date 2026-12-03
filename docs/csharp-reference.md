# C# reference

The current Windows app is Rust. The earlier C#/WPF implementation remains in
`src/`, with its original assets and tests, for behavior comparisons and recovery.
Production Rust builds do not depend on this tree. The separate capture-setup
PowerShell asset contains small inline C# Win32 declarations; those are maintained
with the current helper, not loaded from the historical projects. Optional comparison tools
under `tools/` may reference its .NET projects.

## Preserved baseline

Windows C# **0.19.16 (build 56)** is preserved at commit
`260c46d0d407b61ea857103f42cc031dd87da878`, named
`csharp-v0.19.16-build56`. This is the last source checkpoint before the Rust
replacement. The full repository at that commit includes its original version
metadata and assets. The current `src/` tree remains unchanged from that baseline.

To inspect the exact baseline without changing the current checkout:

```powershell
git worktree add --detach ../TapMyPC-CSharp-Reference csharp-v0.19.16-build56
```

If the tag is unavailable in a clone, use the full commit hash above. In the
reference worktree, install the .NET SDK specified by its `global.json`, then:

```powershell
dotnet build TapMyPC.sln -c Release -m:1
dotnet test TapMyPC.sln -c Release -m:1
```

Build outputs are not stored by Git. Keep a complete verified C# binary package
separately if executable rollback is required. Do not run the C# and Rust hosts
against the same live configuration at the same time.

## Code map

| Project | Responsibility |
| --- | --- |
| `src/TapMyPC.Core` | Feature contracts, authorization, timers and preferences |
| `src/TapMyPC.Windows` | Windows operations, identity, firewall and service adapters |
| `src/TapMyPC.Api` | HTTPS API and embedded browser remote |
| `src/TapMyPC.Desktop` | WPF settings, tray and application composition |
| `tests/` | Reference implementation tests |

The current Rust counterpart is described in [Architecture](architecture.md).
Shared protocol behavior is documented in [the API contract](api.md). Compare
observable behavior and error handling when investigating a regression; the
implementations need not have identical class or module structures.

## Executable rollback

Inspecting historical code is separate from restoring an installed application.
Exit the Rust host normally, preserve current credentials and revocations, and
use `tools/Restore-PreviousHost.ps1` with a complete verified C# binary backup.
Start with `-VerifyOnly`. The helper exports current Rust authority before
restoring the old host; restoring an original pairing backup could revive revoked
credentials. Keep both hosts stopped if an interrupted settings transaction is
reported. See [setup and updates](setup.md#apply-a-staged-update).

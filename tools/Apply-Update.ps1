param([switch]$Launch, [string]$InstallDirectory)
$ErrorActionPreference = 'Stop'
$workspacePath = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$stagedPath = [System.IO.Path]::GetFullPath((Join-Path $workspacePath 'artifacts\publish\TapMyPC-next'))
$installedPath = if ($InstallDirectory) {
    $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($InstallDirectory)
} else {
    Join-Path $workspacePath 'artifacts\publish\TapMyPC'
}
$installedPath = [System.IO.Path]::GetFullPath($installedPath)
$installedExecutable = Join-Path $installedPath 'TapMyPC.exe'
if (-not (Test-Path -LiteralPath (Join-Path $stagedPath 'TapMyPC.exe'))) {
    throw 'Build the staged release first. See docs/setup.md.'
}
$running = @(Get-Process -Name 'TapMyPC' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $installedExecutable })
if ($running.Count -gt 0) {
    throw 'Exit TapMyPC using its tray menu first. This cancels pending power timers. Then run this script again.'
}
$nativePackage = Test-Path -LiteralPath (Join-Path $stagedPath 'package.manifest.json')
if ($nativePackage) {
    . (Join-Path $PSScriptRoot 'Validate-RustPackage.ps1')
    $null = Read-RustPackageManifest $stagedPath
    if ($stagedPath.Equals($installedPath, [StringComparison]::OrdinalIgnoreCase) -or $installedPath.StartsWith($stagedPath + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase) -or $stagedPath.StartsWith($installedPath + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) { throw 'Staged and installed trees must be separate.' }
    $settingsProcess = @(Get-Process -Name 'tapmypc-desktop' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq (Join-Path $installedPath 'tapmypc-desktop.exe') })
    if ($settingsProcess.Count -gt 0) { throw 'Close the installed settings window before replacing its package.' }
    # Preserve the complete previous binary tree. This is not a credential/settings rollback.
    if (Test-Path -LiteralPath $installedPath) {
        $backupRoot = Join-Path $workspacePath ('artifacts\update-backups\TapMyPC-' + [Guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $backupRoot | Out-Null
        Get-ChildItem -LiteralPath $installedPath -Recurse -File | ForEach-Object {
            $relative = $_.FullName.Substring($installedPath.Length).TrimStart([char[]]'\/')
            $copy = [IO.Path]::GetFullPath((Join-Path $backupRoot $relative))
            if (-not $copy.StartsWith($backupRoot + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) { throw 'Backup path escaped its root.' }
            New-Item -ItemType Directory -Path ([IO.Path]::GetDirectoryName($copy)) -Force | Out-Null
            Copy-Item -LiteralPath $_.FullName -Destination $copy
        }
        $backupFiles = @(Get-ChildItem -LiteralPath $backupRoot -Recurse -File | ForEach-Object {
            [ordered]@{ path = $_.FullName.Substring($backupRoot.Length + 1).Replace('\', '/'); length = $_.Length; sha256 = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash }
        })
        $previousInfo = (Get-Item -LiteralPath $installedExecutable -ErrorAction SilentlyContinue).VersionInfo
        $previousImplementation = if ($previousInfo.FileDescription -eq 'TapMyPC background host') { 'Rust' } else { 'CSharp' }
        [IO.File]::WriteAllText((Join-Path $backupRoot 'binary-backup.manifest.json'), (([ordered]@{ format = 1; implementation = $previousImplementation; productVersion = $previousInfo.ProductVersion; files = $backupFiles }) | ConvertTo-Json -Depth 8))
        Write-Output "Previous binary tree preserved at $backupRoot; per-user settings are separate."
    }
}
# Preserve the original executable location so startup and program-scoped firewall rules remain applicable.
# Only copy files produced by publish; never delete files or modify per-user settings.
New-Item -ItemType Directory -Path $installedPath -Force | Out-Null
Get-ChildItem -LiteralPath $stagedPath -File -Recurse | ForEach-Object {
    $relativePath = $_.FullName.Substring($stagedPath.Length).TrimStart([char[]]"\/")
    $destinationPath = [System.IO.Path]::GetFullPath((Join-Path $installedPath $relativePath))
    if (-not $destinationPath.StartsWith($installedPath + [System.IO.Path]::DirectorySeparatorChar, [System.StringComparison]::OrdinalIgnoreCase)) {
        throw 'A published file resolved outside the installation directory.'
    }
    New-Item -ItemType Directory -Path ([System.IO.Path]::GetDirectoryName($destinationPath)) -Force | Out-Null
    Copy-Item -LiteralPath $_.FullName -Destination $destinationPath -Force
}
if ($nativePackage) { $null = Read-RustPackageManifest $installedPath -AllowExistingFiles }
Write-Output "Updated TapMyPC at $installedPath"
if ($Launch) { Start-Process -FilePath $installedExecutable -WindowStyle Hidden }

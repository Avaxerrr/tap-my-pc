param(
    [Parameter(Mandatory)][string]$BinaryBackupDirectory,
    [string]$InstallDirectory,
    [string]$RustStateDirectory = (Join-Path $env:LOCALAPPDATA 'TapMyPC-Rust'),
    [string]$CSharpSettingsDirectory = (Join-Path $env:LOCALAPPDATA 'TapMyPC'),
    [string]$ExportDirectory,
    [switch]$Launch,
    [switch]$VerifyOnly
)
$ErrorActionPreference = 'Stop'
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
if (-not $InstallDirectory) { $InstallDirectory = Join-Path $projectRoot 'artifacts\publish\TapMyPC' }
$installedPath = [IO.Path]::GetFullPath($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($InstallDirectory))
$backupPath = [IO.Path]::GetFullPath($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($BinaryBackupDirectory))
$installedExe = Join-Path $installedPath 'TapMyPC.exe'
$running = @(Get-Process -Name 'TapMyPC', 'tapmypc-desktop' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $installedExe -or $_.Path -eq (Join-Path $installedPath 'tapmypc-desktop.exe') })
if ($running.Count -gt 0 -and -not $VerifyOnly) { throw 'Exit the Rust host normally before rollback. Do not force-close it or cancel a timer silently.' }
if ($backupPath.Equals($installedPath, [StringComparison]::OrdinalIgnoreCase) -or $backupPath.StartsWith($installedPath + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase) -or $installedPath.StartsWith($backupPath + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) { throw 'Binary backup and installation must be separate trees.' }
$proofPath = Join-Path $backupPath 'binary-backup.manifest.json'
if ((Get-Item -LiteralPath $proofPath).Length -gt 1048576) { throw 'Binary backup proof exceeds its bound.' }
$proof = [IO.File]::ReadAllText($proofPath) | ConvertFrom-Json
$files = @($proof.files)
if ($proof.format -ne 1 -or $proof.implementation -ne 'CSharp' -or $files.Count -lt 2 -or $files.Count -gt 4096 -or -not ($files.path -contains 'TapMyPC.runtimeconfig.json')) { throw 'Choose the complete C# binary backup made before migration.' }
$seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
foreach ($entry in $files) {
    $relative = [string]$entry.path
    if ([IO.Path]::IsPathRooted($relative) -or $relative.Split('/') -contains '..' -or -not $seen.Add($relative)) { throw 'Invalid binary backup path.' }
    $path = [IO.Path]::GetFullPath((Join-Path $backupPath $relative))
    if (-not $path.StartsWith($backupPath + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) { throw 'Binary backup path escaped its root.' }
    $item = Get-Item -LiteralPath $path
    if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $item.Length -ne $entry.length -or (Get-FileHash -LiteralPath $path).Hash -ne $entry.sha256) { throw 'Binary backup file failed verification.' }
}
if (-not $seen.Contains('TapMyPC.exe') -or (Get-Item -LiteralPath (Join-Path $backupPath 'TapMyPC.exe')).VersionInfo.ProductVersion -ne $proof.productVersion) { throw 'Binary backup executable/version mismatch.' }
. (Join-Path $PSScriptRoot 'Validate-RustPackage.ps1')
$null = Read-RustPackageManifest $installedPath -AllowExistingFiles
if ($VerifyOnly) { Write-Output 'PASS: complete C# binary backup and native package verified. No settings/binaries changed; no app launched.'; return }
if (-not $ExportDirectory) { $ExportDirectory = Join-Path $projectRoot ('artifacts\migration\rollback-' + [Guid]::NewGuid().ToString('N')) }
$exportPath = [IO.Path]::GetFullPath($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($ExportDirectory))
if (Test-Path -LiteralPath $exportPath) { throw 'Choose a fresh export directory. Rollback exports are never replayed.' }
New-Item -ItemType Directory -Path ([IO.Path]::GetDirectoryName($exportPath)) -Force | Out-Null
function Invoke-RustRollbackCommand([string[]]$Arguments) {
    $start = [Diagnostics.ProcessStartInfo]::new($installedExe)
    $start.UseShellExecute = $false; $start.CreateNoWindow = $true; $start.RedirectStandardError = $true
    foreach ($argument in $Arguments) { $start.ArgumentList.Add($argument) }
    $process = [Diagnostics.Process]::Start($start)
    $errorOutput = $process.StandardError.ReadToEndAsync()
    try {
        if (-not $process.WaitForExit(120000)) { throw 'Rollback helper is still running. Keep both hosts stopped; it has not been terminated.' }
        if ($process.ExitCode -ne 0) { throw ('Rollback helper did not complete. Keep both hosts stopped and inspect the retained export; do not restore old credentials or retry automatically. ' + $errorOutput.GetAwaiter().GetResult()) }
    } finally { $process.Dispose() }
}
Invoke-RustRollbackCommand -Arguments @('--prepare-rollback', $RustStateDirectory, $exportPath)
Invoke-RustRollbackCommand -Arguments @('--apply-rollback', $RustStateDirectory, $exportPath, $CSharpSettingsDirectory)
# Credentials were applied from the current Rust state. This backup contains only binaries.
foreach ($entry in $files) {
    $destination = [IO.Path]::GetFullPath((Join-Path $installedPath $entry.path))
    if (-not $destination.StartsWith($installedPath + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) { throw 'Restore target escaped the installation.' }
    New-Item -ItemType Directory -Path ([IO.Path]::GetDirectoryName($destination)) -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $backupPath $entry.path) -Destination $destination -Force
    if ((Get-FileHash -LiteralPath $destination).Hash -ne $entry.sha256) { throw 'Restored binary failed verification. Keep the host stopped.' }
}
Write-Output "Restored C# $($proof.productVersion) binaries with current clients/permissions. Transport compatibility may leave Connections paused; review local settings before enabling it."
if ($Launch) { Start-Process -FilePath $installedExe -WindowStyle Hidden }

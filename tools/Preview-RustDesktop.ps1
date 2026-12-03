param([string]$PackageDirectory = (Join-Path $PSScriptRoot '../artifacts/publish/TapMyPC-next'))
$ErrorActionPreference = 'Stop'
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$packagePath = (Resolve-Path -LiteralPath $PackageDirectory).ProviderPath
. (Join-Path $PSScriptRoot 'Validate-RustPackage.ps1')
$manifest = Read-RustPackageManifest $packagePath
$helper = Join-Path $PSScriptRoot 'TapMyPC.RustTlsCheck/bin/Debug/net10.0-windows/TapMyPC.RustTlsCheck.exe'
if (-not (Test-Path -LiteralPath $helper)) { throw 'Build tools/TapMyPC.RustTlsCheck before opening the isolated development preview.' }
$previewTheme = 'Dark'
$previewAccent = 'Blue'
# Only public appearance choices are read. The fixture owns its settings and identity.
$appearancePath = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'TapMyPC/appearance.json'
if ((Test-Path -LiteralPath $appearancePath) -and (Get-Item -LiteralPath $appearancePath).Length -le 16384) {
    try {
        $appearance = [IO.File]::ReadAllText($appearancePath) | ConvertFrom-Json
        if ($appearance.Theme -in @('Dark','Light','Midnight','Forest','Plum')) { $previewTheme = $appearance.Theme }
        if ($appearance.Accent -in @('Blue','Mint','Purple','Teal','Amber')) { $previewAccent = $appearance.Accent }
    } catch { Write-Verbose 'Using default preview appearance.' }
}
$logBase = Join-Path ([IO.Path]::GetTempPath()) ('TapMyPC-preview-' + [Guid]::NewGuid().ToString('N'))
$previousTheme = $env:TAPMYPC_RUST_PREVIEW_THEME
$previousAccent = $env:TAPMYPC_RUST_PREVIEW_ACCENT
try {
    $env:TAPMYPC_RUST_PREVIEW_THEME = $previewTheme
    $env:TAPMYPC_RUST_PREVIEW_ACCENT = $previewAccent
    $process = Start-Process -FilePath $helper -ArgumentList @('--preview', ('"' + (Join-Path $packagePath 'TapMyPC.exe') + '"')) -WorkingDirectory $projectRoot -WindowStyle Hidden -PassThru -RedirectStandardOutput ($logBase + '.out') -RedirectStandardError ($logBase + '.err')
} finally {
    $env:TAPMYPC_RUST_PREVIEW_THEME = $previousTheme
    $env:TAPMYPC_RUST_PREVIEW_ACCENT = $previousAccent
}
Write-Output "Opening Rust $($manifest.productVersion) in an isolated five-minute preview ($previewTheme / $previewAccent)."
Write-Output 'The installed app and its pairing/settings stay unchanged. Native PC controls, startup, service setup and firewall changes are disabled in this fixture.'
Write-Output "Preview helper PID $($process.Id). Logs: $logBase.out and $logBase.err"

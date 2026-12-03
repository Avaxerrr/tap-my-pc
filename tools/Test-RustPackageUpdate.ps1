param([Parameter(Mandatory)][string]$PackageDirectory)
$ErrorActionPreference = 'Stop'
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
. (Join-Path $PSScriptRoot 'Validate-RustPackage.ps1')
$package = [IO.Path]::GetFullPath($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($PackageDirectory))
$null = Read-RustPackageManifest $package
$ownedParent = Join-Path $projectRoot 'artifacts\migration'
$fixtureRoot = Join-Path $ownedParent ('native-update-check-' + [Guid]::NewGuid().ToString('N'))
$fixtureTools = Join-Path $fixtureRoot 'tools'
$fixtureStaged = Join-Path $fixtureRoot 'artifacts\publish\TapMyPC-next'
$fixtureInstalled = Join-Path $fixtureRoot 'artifacts\publish\TapMyPC'
New-Item -ItemType Directory -Path $fixtureTools, $fixtureStaged, $fixtureInstalled -Force | Out-Null
try {
    foreach ($tool in @('Apply-Update.ps1', 'Validate-RustPackage.ps1')) { Copy-Item -LiteralPath (Join-Path $PSScriptRoot $tool) -Destination $fixtureTools }
    Get-ChildItem -LiteralPath $package | Copy-Item -Destination $fixtureStaged -Recurse
    [IO.File]::WriteAllText((Join-Path $fixtureInstalled 'TapMyPC.exe'), 'old fixture executable; never launched')
    [IO.File]::WriteAllText((Join-Path $fixtureInstalled 'keep.txt'), 'preserve existing files')
    & (Join-Path $fixtureTools 'Apply-Update.ps1')
    $null = Read-RustPackageManifest $fixtureInstalled -AllowExistingFiles
    if ([IO.File]::ReadAllText((Join-Path $fixtureInstalled 'keep.txt')) -ne 'preserve existing files') { throw 'Existing unrelated file was lost.' }
    $backups = @(Get-ChildItem -LiteralPath (Join-Path $fixtureRoot 'artifacts\update-backups') -Directory)
    if ($backups.Count -ne 1 -or [IO.File]::ReadAllText((Join-Path $backups[0].FullName 'TapMyPC.exe')) -ne 'old fixture executable; never launched') { throw 'Previous binary tree was not preserved.' }
    $before = (Get-FileHash -LiteralPath (Join-Path $fixtureInstalled 'TapMyPC.exe')).Hash
    [IO.File]::AppendAllText((Join-Path $fixtureStaged 'LICENSE.txt'), 'tampered fixture')
    $rejected = $false
    try { & (Join-Path $fixtureTools 'Apply-Update.ps1') } catch { $rejected = $true }
    if (-not $rejected -or (Get-FileHash -LiteralPath (Join-Path $fixtureInstalled 'TapMyPC.exe')).Hash -ne $before) { throw 'Tampered package was not rejected before mutation.' }
    Copy-Item -LiteralPath (Join-Path $package 'LICENSE.txt') -Destination $fixtureStaged -Force
    $manifestPath = Join-Path $fixtureStaged 'package.manifest.json'
    $manifest = [IO.File]::ReadAllText($manifestPath) | ConvertFrom-Json
    $manifest.files[0].path = '../outside.bin'
    [IO.File]::WriteAllText($manifestPath, ($manifest | ConvertTo-Json -Depth 10))
    $rejected = $false
    try { & (Join-Path $fixtureTools 'Apply-Update.ps1') } catch { $rejected = $true }
    if (-not $rejected -or (Get-FileHash -LiteralPath (Join-Path $fixtureInstalled 'TapMyPC.exe')).Hash -ne $before) { throw 'Escaping package path was not rejected before mutation.' }
    Write-Output 'PASS: native package hashes/version, recursive copy, previous binary backup, unrelated-file preservation, tamper/path rejection. No installed app or settings changed; no app launched.'
} finally {
    $resolved = [IO.Path]::GetFullPath($fixtureRoot)
    if ([IO.Path]::GetDirectoryName($resolved) -ne $ownedParent -or -not [IO.Path]::GetFileName($resolved).StartsWith('native-update-check-')) { throw 'Refusing cleanup outside the owned update fixture.' }
    Remove-Item -LiteralPath $resolved -Recurse -Force
}

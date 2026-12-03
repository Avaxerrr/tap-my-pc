param([string]$Destination, [switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
[xml]$properties = [IO.File]::ReadAllText((Join-Path $projectRoot 'Directory.Build.props'))
$releaseVersion = [string]$properties.Project.PropertyGroup.Version
$releaseBuild = [int]$properties.Project.PropertyGroup.BuildNumber
$productVersion = "$releaseVersion+$releaseBuild"
$targetName = 'x86_64-pc-windows-msvc'
if (-not $Destination) { $Destination = Join-Path $projectRoot "artifacts\publish\TapMyPC-rust-$releaseVersion-build$releaseBuild-win-x64" }
$destinationPath = [IO.Path]::GetFullPath($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination))
if (Test-Path -LiteralPath $destinationPath) { throw 'Package destination already exists. Use a fresh path; existing packages are never overwritten.' }
$parentPath = [IO.Path]::GetDirectoryName($destinationPath)
New-Item -ItemType Directory -Path $parentPath -Force | Out-Null
$parentPath = (Resolve-Path -LiteralPath $parentPath).ProviderPath
$stagePath = Join-Path $parentPath ('.tapmypc-rust-package-' + [Guid]::NewGuid().ToString('N'))

function Read-NativeImports([string]$Path) {
    $bytes = [IO.File]::ReadAllBytes($Path)
    if ([BitConverter]::ToUInt16($bytes, 0) -ne 0x5A4D) { throw 'Package executable is not a PE file.' }
    $pe = [int][BitConverter]::ToUInt32($bytes, 60)
    if ([BitConverter]::ToUInt32($bytes, $pe) -ne 0x4550 -or [BitConverter]::ToUInt16($bytes, $pe + 4) -ne 0x8664) { throw 'Package executable must target Windows x64.' }
    $sections = [int][BitConverter]::ToUInt16($bytes, $pe + 6)
    $optional = $pe + 24
    if ([BitConverter]::ToUInt16($bytes, $optional) -ne 0x20B) { throw 'Expected PE32+ optional header.' }
    $table = $optional + [int][BitConverter]::ToUInt16($bytes, $pe + 20)
    function Convert-Rva([uint32]$Rva) {
        for ($index = 0; $index -lt $sections; $index++) {
            $section = $table + 40 * $index
            $address = [BitConverter]::ToUInt32($bytes, $section + 12)
            $size = [Math]::Max([BitConverter]::ToUInt32($bytes, $section + 8), [BitConverter]::ToUInt32($bytes, $section + 16))
            if ($Rva -ge $address -and [uint64]$Rva -lt [uint64]$address + $size) {
                return [int]($Rva - $address + [BitConverter]::ToUInt32($bytes, $section + 20))
            }
        }
        throw 'PE directory points outside its sections.'
    }
    $imports = [BitConverter]::ToUInt32($bytes, $optional + 120)
    if ($imports -eq 0) { return @() }
    $offset = Convert-Rva $imports
    $names = @()
    for ($count = 0; $count -lt 4096; $count++) {
        $nameRva = [BitConverter]::ToUInt32($bytes, $offset + 12)
        if ($nameRva -eq 0) { return $names }
        $nameOffset = Convert-Rva $nameRva
        $length = 0
        while ($length -lt 260 -and $bytes[$nameOffset + $length] -ne 0) { $length++ }
        if ($length -eq 260) { throw 'PE import name exceeded its bound.' }
        $names += [Text.Encoding]::ASCII.GetString($bytes, $nameOffset, $length)
        $offset += 20
    }
    throw 'PE import table exceeded its bound.'
}

Push-Location (Join-Path $projectRoot 'rust')
try {
    if (-not $SkipBuild) {
        & cargo build --workspace --release --locked --target $targetName --config 'target.x86_64-pc-windows-msvc.rustflags=["-C","target-feature=+crt-static"]'
        if ($LASTEXITCODE -ne 0) { throw 'Static Rust release build failed.' }
    }
    $metadataText = & cargo metadata --locked --format-version 1 --filter-platform $targetName
    if ($LASTEXITCODE -ne 0) { throw 'Cannot resolve locked dependency metadata.' }
    $metadata = $metadataText | ConvertFrom-Json
} finally { Pop-Location }

New-Item -ItemType Directory -Path $stagePath | Out-Null
try {
    $releasePath = Join-Path $metadata.target_directory "$targetName\release"
    $nativeImports = @{}
    foreach ($binary in @(@('tapmypc-host.exe', 'TapMyPC.exe'), @('tapmypc-desktop.exe', 'tapmypc-desktop.exe'))) {
        $source = Join-Path $releasePath $binary[0]
        if ((Get-Item -LiteralPath $source).VersionInfo.ProductVersion -ne $productVersion) { throw 'Compiled Windows product version does not match the release properties.' }
        $imports = @(Read-NativeImports $source)
        if ($imports | Where-Object { $_ -match '^(vcruntime|msvcp|concrt|libopus|coreclr|hostfxr)' }) { throw 'The native package unexpectedly depends on an external runtime DLL.' }
        $nativeImports[$binary[1]] = $imports
        Copy-Item -LiteralPath $source -Destination (Join-Path $stagePath $binary[1])
    }
    Copy-Item -LiteralPath (Join-Path $projectRoot 'LICENSE') -Destination (Join-Path $stagePath 'LICENSE.txt')
    $notices = Join-Path $stagePath 'third-party-notices'
    New-Item -ItemType Directory -Path $notices | Out-Null
    Copy-Item -LiteralPath (Join-Path $projectRoot 'assets\desktop\fonts\Inter-OFL.txt') -Destination $notices
    $dependencies = @()
    $upstreamDirectory = Join-Path $projectRoot 'rust\third-party-notices'
    $upstreamNotices = [IO.File]::ReadAllText((Join-Path $upstreamDirectory 'upstream.json')) | ConvertFrom-Json
    foreach ($package in $metadata.packages | Where-Object { $_.source }) {
        $packageRoot = [IO.Path]::GetDirectoryName($package.manifest_path)
        $licenseFiles = @(Get-ChildItem -LiteralPath $packageRoot -File | Where-Object { $_.Name -match '^(LICENSE|COPYING|NOTICE)' })
        if ($package.name -eq 'opusic-sys') { $licenseFiles += Get-Item -LiteralPath (Join-Path $packageRoot 'opus\COPYING') }
        if ($package.name -eq 'epaint_default_fonts') { $licenseFiles += Get-ChildItem -LiteralPath (Join-Path $packageRoot 'fonts') -Filter '*.txt' -File }
        $noticeFiles = @()
        foreach ($licenseFile in $licenseFiles) {
            $localName = $licenseFile.FullName.Substring($packageRoot.Length + 1).Replace('\', '-')
            $noticeName = "$($package.name)-$($package.version)-$localName"
            Copy-Item -LiteralPath $licenseFile.FullName -Destination (Join-Path $notices $noticeName)
            $noticeFiles += "third-party-notices/$noticeName"
        }
        $upstream = @($upstreamNotices | Where-Object { @($_.packages | Where-Object { $_.name -eq $package.name -and $_.version -eq $package.version }).Count -gt 0 })
        foreach ($group in $upstream) {
            foreach ($notice in $group.files) {
                $sourceNotice = Join-Path $upstreamDirectory $notice.path
                if ((Get-FileHash -LiteralPath $sourceNotice -Algorithm SHA256).Hash -ne $notice.sha256) { throw 'Pinned upstream license text hash mismatch.' }
                Copy-Item -LiteralPath $sourceNotice -Destination (Join-Path $notices $notice.path) -Force
                $noticeFiles += "third-party-notices/$($notice.path)"
            }
        }
        if ($noticeFiles.Count -eq 0) { throw "No license text collected for $($package.name) $($package.version)." }
        $dependencies += [ordered]@{ name = $package.name; version = $package.version; license = $package.license; repository = $package.repository; notices = $noticeFiles }
    }
    [IO.File]::WriteAllText((Join-Path $stagePath 'dependencies.json'), (ConvertTo-Json -InputObject $dependencies -Depth 8))
    $files = @(Get-ChildItem -LiteralPath $stagePath -Recurse -File | Sort-Object FullName | ForEach-Object {
        [ordered]@{ path = $_.FullName.Substring($stagePath.Length + 1).Replace('\', '/'); length = $_.Length; sha256 = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash }
    })
    $manifest = [ordered]@{
        format = 1; implementation = 'Rust'; version = $releaseVersion; build = $releaseBuild; productVersion = $productVersion
        target = $targetName; staticCrt = $true; nativeImports = $nativeImports; files = $files
        acceptance = 'Development candidate. Physical device regression and extended soak remain pending; this script does not install or launch the app.'
    }
    [IO.File]::WriteAllText((Join-Path $stagePath 'package.manifest.json'), ($manifest | ConvertTo-Json -Depth 10))
    . (Join-Path $PSScriptRoot 'Validate-RustPackage.ps1')
    $null = Read-RustPackageManifest $stagePath
    Move-Item -LiteralPath $stagePath -Destination $destinationPath
    Write-Output "Prepared Rust $productVersion package at $destinationPath"
} finally {
    if (Test-Path -LiteralPath $stagePath) {
        $resolvedStage = [IO.Path]::GetFullPath($stagePath)
        if ([IO.Path]::GetDirectoryName($resolvedStage) -ne $parentPath -or -not [IO.Path]::GetFileName($resolvedStage).StartsWith('.tapmypc-rust-package-')) { throw 'Refusing package cleanup outside its owned staging directory.' }
        Remove-Item -LiteralPath $resolvedStage -Recurse -Force
    }
}

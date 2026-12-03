function Read-RustPackageManifest([string]$PackageDirectory, [switch]$AllowExistingFiles) {
    $packageRoot = [IO.Path]::GetFullPath($PackageDirectory).TrimEnd([char[]]'\/')
    $manifestPath = Join-Path $packageRoot 'package.manifest.json'
    if ((Get-Item -LiteralPath $manifestPath).Length -gt 1048576) { throw 'Package manifest exceeds its bound.' }
    $manifest = [IO.File]::ReadAllText($manifestPath) | ConvertFrom-Json
    if ($manifest.format -ne 1 -or $manifest.implementation -ne 'Rust' -or $manifest.target -ne 'x86_64-pc-windows-msvc' -or $manifest.staticCrt -ne $true -or $manifest.productVersion -ne "$($manifest.version)+$($manifest.build)") { throw 'Unsupported or inconsistent native package manifest.' }
    $entries = @($manifest.files)
    if ($entries.Count -lt 5 -or $entries.Count -gt 2048) { throw 'Invalid package file count.' }
    $paths = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
    foreach ($entry in $entries) {
        $relative = [string]$entry.path
        if ($relative -notmatch '\A[A-Za-z0-9._/+-]+\z' -or $relative.StartsWith('/') -or $relative.Split('/') -contains '..' -or $relative.Split('/') -contains '.' -or $relative.Split('/') -contains '' -or -not $paths.Add($relative)) { throw 'Invalid or duplicate package path.' }
        $path = [IO.Path]::GetFullPath((Join-Path $packageRoot $relative))
        if (-not $path.StartsWith($packageRoot + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) { throw 'Package path escaped its root.' }
        $file = Get-Item -LiteralPath $path
        if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $file.Length -ne $entry.length -or (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $entry.sha256) { throw 'Package file hash, length or type mismatch.' }
    }
    foreach ($required in @('TapMyPC.exe', 'tapmypc-desktop.exe', 'LICENSE.txt', 'dependencies.json', 'third-party-notices/Inter-OFL.txt')) {
        if (-not $paths.Contains($required)) { throw "Required package file missing: $required" }
    }
    foreach ($item in Get-ChildItem -LiteralPath $packageRoot -Recurse -Force) {
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Package links and junctions are not supported.' }
        if (-not $item.PSIsContainer) {
            $relative = $item.FullName.Substring($packageRoot.Length + 1).Replace('\', '/')
            if (-not $AllowExistingFiles -and $relative -ne 'package.manifest.json' -and -not $paths.Contains($relative)) { throw 'Package contains an unlisted file.' }
        }
    }
    foreach ($name in @('TapMyPC.exe', 'tapmypc-desktop.exe')) {
        if ((Get-Item -LiteralPath (Join-Path $packageRoot $name)).VersionInfo.ProductVersion -ne $manifest.productVersion) { throw 'Executable product version differs from package metadata.' }
    }
    return $manifest
}

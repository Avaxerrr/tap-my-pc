param(
    [string]$PackageDirectory = (Join-Path $PSScriptRoot '../artifacts/publish/TapMyPC-next'),
    [string]$OutputDirectory
)
$ErrorActionPreference = 'Stop'
$packagePath = (Resolve-Path -LiteralPath $PackageDirectory).ProviderPath
. (Join-Path $PSScriptRoot 'Validate-RustPackage.ps1')
$manifest = Read-RustPackageManifest $packagePath
if (-not $OutputDirectory) { $OutputDirectory = Join-Path $PSScriptRoot ('../artifacts/migration/ui-parity-' + [Guid]::NewGuid().ToString('N')) }
$outputPath = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $outputPath) { throw 'Choose a fresh output directory; earlier visual evidence is retained.' }
New-Item -ItemType Directory -Path $outputPath | Out-Null
$now = [DateTimeOffset]::UtcNow
$base = @{
    host = @{name='Preview PC'; version=$manifest.productVersion; fixture=$false}
    appearance = @{Theme='Plum'; Accent='Amber'}
    network = @{
        options = @{enabled=$true; selected='auto'; port=45831; tailscale=$true; bluetooth=$true}
        snapshot = @{localAddress='https://192.0.2.10:45831'; tailscaleAddress='https://100.100.1.2:45831'; localAdapterKind='Wi-Fi'}
        addresses = @(@{address='192.0.2.10'; profile='Private'; name='Wi-Fi'})
    }
    address='https://192.0.2.10:45831'
    bluetoothConnection=@{available=$true; message='Bluetooth ready · secondary connection'}
    clients=@(); activity=@(); shortcuts=@()
    startup=@{enabled=$false; available=$true}
    preferences=@{ShowNotifications=$true}
    remoteDesktop=@{configured=$true; installed=$true; running=$true; serviceState='Running'; captureSettings=@{maxFps=25; keepWallpaper=$true}}
    viewerSetup=@{available=$true; running=$false}
    identity=@{keyPin=('0123456789ABCDEF'*4); fingerprint=('ABCDEF0123456789'*4)}
    invitation=@{code='123456'; expiresAt=$now.AddMinutes(5).ToString('O')}
    pairingQr='tapmypc://pair?fixture=visual-only'
    scheduler=@{pending=$null}
    message='Ready. Automatic on your phone tries local network, Tailscale, then Bluetooth.'
    _render=@{now=$now.ToString('O')}
}
$scenarios = @(
    @{name='dashboard'; page=0}, @{name='preview-warning'; page=0; preview=$true}, @{name='narrow'; page=0; width=640; height=560},
    @{name='wide'; page=0; width=1280; height=720}, @{name='light'; page=0; light=$true},
    @{name='connected'; page=0; connected=$true}, @{name='timer'; page=0; timer=$true},
    @{name='pairing'; page=1}, @{name='activity-empty'; page=2}, @{name='activity'; page=2; activity=$true},
    @{name='configure'; page=3}, @{name='phones'; page=3; section='Authorized phones'},
    @{name='connections'; page=3; section='Connections'}, @{name='remote-desktop'; page=3; section='Remote Desktop'},
    @{name='shortcuts'; page=3; section='Quick launch shortcuts'}, @{name='monitoring'; page=3; section='Hardware monitoring'},
    @{name='about'; page=4}, @{name='generated-password'; page=3; password=$true},
    @{name='expanded-connections'; page=3; section='Connections'; expanded=$true},
    @{name='expanded-shortcuts'; page=3; section='Quick launch shortcuts'; expanded=$true},
    @{name='expanded-identity'; page=3; section='Advanced'; expanded=$true},
    @{name='expanded-pairing'; page=1; expanded=$true; height=1100; width=680},
    @{name='expanded-narrow'; page=3; section='Connections'; expanded=$true; width=640; height=560}
)
$previousPage = $env:TAPMYPC_RUST_SMOKE_PAGE
try {
    foreach ($scenario in $scenarios) {
        $fixture = $base | ConvertTo-Json -Depth 15 | ConvertFrom-Json -AsHashtable
        if ($scenario.preview) { $fixture.host.fixture=$true }
        if ($scenario.width) { $fixture._render.width=$scenario.width; $fixture._render.height=$scenario.height }
        if ($scenario.expanded) { $fixture._render.expandAll=$true; $fixture.network.options.enabled=$false }
        if ($scenario.section) { $fixture._render.section=$scenario.section }
        if ($scenario.light) { $fixture.appearance=@{Theme='Light'; Accent='Mint'} }
        if ($scenario.connected) { $fixture.clients=@(@{id='00000000-0000-0000-0000-000000000001'; name='Preview phone'; transport='WiFi'; remoteDesktopEnabled=$true; remoteDesktopAudioEnabled=$false}) }
        if ($scenario.timer) { $fixture.scheduler.pending=@{id='00000000-0000-0000-0000-000000000002'; action='Sleep'; dueAt=$now.AddSeconds(1800).ToString('O')} }
        if ($scenario.activity) { $fixture.activity=@(@{message='Volume set to 50%.'; phase='Succeeded'; at=$now.ToString('O')}) }
        if ($scenario.password) { $fixture.viewerSetup.generatedPassword='Preview1'; $fixture.viewerSetup.id='00000000-0000-0000-0000-000000000003' }
        $inputPath=Join-Path $outputPath ($scenario.name + '.fixture.json')
        $reportPath=Join-Path $outputPath ($scenario.name + '.json')
        [IO.File]::WriteAllText($inputPath, ($fixture | ConvertTo-Json -Depth 15))
        $env:TAPMYPC_RUST_SMOKE_PAGE=[string]$scenario.page
        $process=Start-Process -FilePath (Join-Path $packagePath 'tapmypc-desktop.exe') -ArgumentList @('--render-fixture', ('"'+$inputPath+'"'), ('"'+$reportPath+'"')) -WindowStyle Hidden -PassThru
        if (-not $process.WaitForExit(15000)) {
            $null=$process.CloseMainWindow()
            if (-not $process.WaitForExit(3000)) { $process.Kill(); $process.WaitForExit() }
            throw "Offline render timed out: $($scenario.name)"
        }
        if ($process.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $reportPath)) { throw "Offline render failed: $($scenario.name)" }
        $report=[IO.File]::ReadAllText($reportPath) | ConvertFrom-Json
        if (-not $report.screenshotSaved -or $report.renderedFrames -lt 2) { throw "No rendered evidence: $($scenario.name)" }
    }
} finally { $env:TAPMYPC_RUST_SMOKE_PAGE=$previousPage }
Write-Output "Captured $($scenarios.Count) offline Rust $($manifest.productVersion) UI scenarios at $outputPath"
Write-Output 'Synthetic presentation data only. These runs do not connect to a host or perform Windows operations.'

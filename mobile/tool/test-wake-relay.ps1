param(
    [Parameter(Mandatory = $true)][string]$FixtureFile,
    [Parameter(Mandatory = $true)][string]$Device
)

$ErrorActionPreference = 'Stop'
$fixturePath = (Resolve-Path -LiteralPath $FixtureFile).Path
$previousTestProperty = $env:TAPMYPC_RELAY_DEVICE_TEST
Push-Location (Join-Path $PSScriptRoot '..')
try {
    # Flutter uninstalls integration-test apps during cleanup. The debug-only
    # Gradle suffix gives this runner its own package and encrypted storage.
    $env:TAPMYPC_RELAY_DEVICE_TEST = '1'
    flutter test integration_test/wake_relay_device_test.dart -d $Device --dart-define-from-file $fixturePath --reporter expanded
    if ($LASTEXITCODE -ne 0) { throw 'Relay device test failed.' }
} finally {
    $env:TAPMYPC_RELAY_DEVICE_TEST = $previousTestProperty
    Pop-Location
}

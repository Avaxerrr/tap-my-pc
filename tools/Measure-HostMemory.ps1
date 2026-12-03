param(
    [string]$ProcessName = 'TapMyPC',
    [int]$ProcessId = 0,
    [ValidateRange(2, 3600)][int]$Samples = 15,
    [ValidateRange(1, 60)][int]$IntervalSeconds = 2,
    [string]$Scenario = 'existing-session-uncontrolled',
    [string]$OutputPath = (Join-Path $PSScriptRoot '../artifacts/migration/memory.json')
)
$ErrorActionPreference = 'Stop'
$targetProcess = @(if ($ProcessId -gt 0) { Get-Process -Id $ProcessId } else { Get-Process -Name $ProcessName })
if ($targetProcess.Count -ne 1) { throw 'Expected exactly one matching process.' }
$targetId = $targetProcess[0].Id
$ProcessName = $targetProcess[0].ProcessName
$rows = for ($index = 0; $index -lt $Samples; $index++) {
    $process = Get-Process -Id $targetId
    $counter = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess = $targetId"
    [pscustomobject]@{
        utc = [DateTimeOffset]::UtcNow.ToString('o')
        workingSetBytes = [long]$process.WorkingSet64
        privateWorkingSetBytes = [long]$counter.WorkingSetPrivate
        privateCommittedBytes = [long]$process.PrivateMemorySize64
        cpuSeconds = $process.TotalProcessorTime.TotalSeconds
        threads = $process.Threads.Count
        handles = $process.HandleCount
        windowHandlePresent = ($process.MainWindowHandle -ne 0)
    }
    if ($index -lt ($Samples - 1)) { Start-Sleep -Seconds $IntervalSeconds }
}
$destination = [IO.Path]::GetFullPath($OutputPath)
[IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($destination)) | Out-Null
[pscustomobject]@{
    scenario = $Scenario
    processName = $ProcessName
    processId = $targetId
    logicalProcessors = [Environment]::ProcessorCount
    intervalSeconds = $IntervalSeconds
    notes = 'Observational only. No restart, GC, working-set trimming, or controlled client workload.'
    samples = @($rows)
} | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $destination
Write-Output "Recorded $Samples samples to $destination"

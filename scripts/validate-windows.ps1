[CmdletBinding()]
param(
    [string]$ExePath = (Join-Path $PSScriptRoot "..\primus.exe"),
    [string]$ReportPath = (Join-Path (Get-Location).Path "primus-local-validation.json"),
    [ValidateRange(1, 200)]
    [int]$RecordCount = 25
)

$ErrorActionPreference = "Stop"

$resolvedExe = Resolve-Path -LiteralPath $ExePath
$script:PrimusExe = $resolvedExe.Path

function Invoke-PrimusCommand {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Label,
        [Parameter(Mandatory = $true)]
        [string[]]$Arguments
    )

    $timer = [System.Diagnostics.Stopwatch]::StartNew()
    $commandOutput = @(& $script:PrimusExe @Arguments 2>&1 | ForEach-Object { [string]$_ })
    $exitCode = $LASTEXITCODE
    $timer.Stop()

    if ($exitCode -ne 0) {
        $details = $commandOutput -join [Environment]::NewLine
        throw "PRIMUS command '$Label' failed with exit code $exitCode. $details"
    }

    return [PSCustomObject]@{
        Label = $Label
        DurationMs = [Math]::Round($timer.Elapsed.TotalMilliseconds, 2)
        Output = $commandOutput
    }
}

function Get-AverageMs {
    param([double[]]$Values)
    if ($Values.Count -eq 0) { return 0 }
    return [Math]::Round((($Values | Measure-Object -Average).Average), 2)
}

$runId = [Guid]::NewGuid().ToString("N")
$tempRoot = Join-Path $env:TEMP "PRIMUS-validation-$runId"
New-Item -ItemType Directory -Path $tempRoot -Force | Out-Null

# Validate the Windows default path without touching the user's real app-data database.
$previousLocalAppData = $env:LOCALAPPDATA
$isolatedLocalAppData = Join-Path $tempRoot "localappdata"
$env:LOCALAPPDATA = $isolatedLocalAppData
try {
    $defaultInit = Invoke-PrimusCommand -Label "default-path-init" -Arguments @("init")
}
finally {
    if ($null -eq $previousLocalAppData) {
        Remove-Item Env:LOCALAPPDATA -ErrorAction SilentlyContinue
    }
    else {
        $env:LOCALAPPDATA = $previousLocalAppData
    }
}

$defaultDatabase = Join-Path $isolatedLocalAppData "PRIMUS\primus.db"
if (-not (Test-Path -LiteralPath $defaultDatabase)) {
    throw "PRIMUS did not create the default database under LOCALAPPDATA."
}

# Run CRUD/search/doctor against an isolated, explicit database.
$dbDirectory = Join-Path $tempRoot "explicit-db"
$dbPath = Join-Path $dbDirectory "validation.db"
$dbArguments = @("--db", $dbPath)

$initResult = Invoke-PrimusCommand -Label "explicit-path-init" -Arguments ($dbArguments + @("init"))

$addTimes = @()
for ($index = 1; $index -le $RecordCount; $index++) {
    $recordText = "Validation record $index with conocimiento persistente from PRIMUS."
    $addResult = Invoke-PrimusCommand -Label "add-$index" -Arguments (
        $dbArguments + @(
            "add",
            "--kind", "fact",
            "--status", "provisional",
            "--source", "local-validation-script",
            $recordText
        )
    )
    $addTimes += $addResult.DurationMs
}

$searchTimes = @()
$lastSearch = $null
for ($attempt = 1; $attempt -le 5; $attempt++) {
    $lastSearch = Invoke-PrimusCommand -Label "search-$attempt" -Arguments (
        $dbArguments + @("search", "conocimiento persistente")
    )
    $searchTimes += $lastSearch.DurationMs
}

$matchingLines = @(
    $lastSearch.Output | Where-Object { $_ -match "conocimiento persistente" }
)
if ($matchingLines.Count -ne $RecordCount) {
    throw "Expected $RecordCount search results, received $($matchingLines.Count)."
}

$doctorResult = Invoke-PrimusCommand -Label "doctor" -Arguments ($dbArguments + @("doctor"))
$doctorText = $doctorResult.Output -join [Environment]::NewLine
if ($doctorText -notmatch "sqlite_integrity=ok") {
    throw "SQLite integrity check did not report ok. Output: $doctorText"
}

# Collect hardware details when WMI/CIM is available.
$cpuInfo = @()
$gpuInfo = @()
$osInfo = $null
try {
    $cpuInfo = @(
        Get-CimInstance -ClassName Win32_Processor |
            Select-Object -First 1 Name, NumberOfCores, NumberOfLogicalProcessors
    )
    $osInfo = Get-CimInstance -ClassName Win32_OperatingSystem
    $gpuInfo = @(
        Get-CimInstance -ClassName Win32_VideoController |
            ForEach-Object {
                [PSCustomObject]@{
                    Name = $_.Name
                    AdapterRamBytes = $_.AdapterRAM
                }
            }
    )
}
catch {
    # Keep the functional validation useful even when CIM access is restricted.
}

$ramGb = $null
$osName = $null
if ($null -ne $osInfo) {
    $ramGb = [Math]::Round(($osInfo.TotalVisibleMemorySize / 1048576), 2)
    $osName = "$($osInfo.Caption) $($osInfo.Version)"
}

$dbSizeBytes = (Get-Item -LiteralPath $dbPath).Length
$exeSizeBytes = (Get-Item -LiteralPath $script:PrimusExe).Length

$report = [ordered]@{
    GeneratedAtUtc = [DateTime]::UtcNow.ToString("o")
    ComputerName = $env:COMPUTERNAME
    OperatingSystem = $osName
    CPU = $cpuInfo
    TotalRamGb = $ramGb
    GPUs = $gpuInfo
    ExecutablePath = $script:PrimusExe
    ExecutableSizeBytes = $exeSizeBytes
    DefaultDatabasePathTest = [ordered]@{
        Passed = $true
        DatabasePath = $defaultDatabase
        InitDurationMs = $defaultInit.DurationMs
    }
    ExplicitDatabaseTest = [ordered]@{
        Passed = $true
        DatabasePath = $dbPath
        RecordsInserted = $RecordCount
        AddAverageMs = Get-AverageMs -Values $addTimes
        SearchAverageMs = Get-AverageMs -Values $searchTimes
        SearchMinMs = [Math]::Round(($searchTimes | Measure-Object -Minimum).Minimum, 2)
        SearchMaxMs = [Math]::Round(($searchTimes | Measure-Object -Maximum).Maximum, 2)
        DoctorDurationMs = $doctorResult.DurationMs
        DatabaseSizeBytes = $dbSizeBytes
        SearchMatches = $matchingLines.Count
        SqliteIntegrity = "ok"
    }
    ProcessPeakWorkingSetSampled = $false
    CpuUtilizationSampled = $false
    TemporaryTestDataDirectory = $tempRoot
}

$fullReportPath = [System.IO.Path]::GetFullPath($ReportPath)
$reportDirectory = [System.IO.Path]::GetDirectoryName($fullReportPath)
if (-not (Test-Path -LiteralPath $reportDirectory)) {
    New-Item -ItemType Directory -Path $reportDirectory -Force | Out-Null
}
$report | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $fullReportPath -Encoding UTF8

Write-Host "PRIMUS validation: PASSED"
Write-Host "Executable size: $exeSizeBytes bytes"
Write-Host "CPU: $(if ($cpuInfo.Count -gt 0) { $cpuInfo[0].Name } else { 'unavailable' })"
Write-Host "RAM: $(if ($null -ne $ramGb) { "$ramGb GB" } else { 'unavailable' })"
Write-Host "Records: $RecordCount"
Write-Host "Average search: $(Get-AverageMs -Values $searchTimes) ms"
Write-Host "Database size: $dbSizeBytes bytes"
Write-Host "SQLite integrity: ok"
Write-Host "Report: $fullReportPath"
Write-Host "Temporary test data: $tempRoot"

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

# Exercise evidence-gated retrieval: candidate -> supported -> contested -> refuted.
$answerText = "The evidence-gated workflow verifies answer retrieval only after source review."
$answerAdd = Invoke-PrimusCommand -Label "add-evidence-gated-claim" -Arguments (
    $dbArguments + @(
        "add",
        "--kind", "fact",
        "--legacy-status", "verified",
        "--source", "ci:legacy-label-is-not-proof",
        $answerText
    )
)
$claimMatch = [regex]::Match(($answerAdd.Output -join [Environment]::NewLine), "Saved ([0-9a-fA-F-]{36})")
if (-not $claimMatch.Success) { throw "Could not parse the evidence-gated claim ID." }
$claimId = $claimMatch.Groups[1].Value

$beforeReview = Invoke-PrimusCommand -Label "answer-search-before-evidence" -Arguments (
    $dbArguments + @("answer-search", "evidence-gated workflow verifies")
)
if (($beforeReview.Output -join [Environment]::NewLine) -notmatch "ABSTAIN") {
    throw "PRIMUS must abstain before admissible evidence is reviewed."
}

$evidenceA = Invoke-PrimusCommand -Label "add-supporting-evidence" -Arguments (
    $dbArguments + @(
        "evidence-add",
        "--origin", "document",
        "--source-family", "ci-primary-source",
        "--locator", "local:ci-primary-source",
        "--title", "CI primary supporting source",
        "--excerpt", "Supporting evidence for the controlled CI workflow."
    )
)
$evidenceAMatch = [regex]::Match(($evidenceA.Output -join [Environment]::NewLine), "Evidence saved: ([0-9a-fA-F-]{36})")
if (-not $evidenceAMatch.Success) { throw "Could not parse supporting evidence ID." }
$evidenceAId = $evidenceAMatch.Groups[1].Value

Invoke-PrimusCommand -Label "link-supporting-evidence" -Arguments (
    $dbArguments + @("evidence-link", $claimId, $evidenceAId, "--relation", "supports")
) | Out-Null

$stillUntrusted = Invoke-PrimusCommand -Label "answer-search-with-untrusted-evidence" -Arguments (
    $dbArguments + @("answer-search", "evidence-gated workflow verifies")
)
if (($stillUntrusted.Output -join [Environment]::NewLine) -notmatch "ABSTAIN") {
    throw "Untrusted evidence must not make a claim answerable."
}

Invoke-PrimusCommand -Label "review-supporting-evidence" -Arguments (
    $dbArguments + @(
        "evidence-review", $evidenceAId,
        "--trust-zone", "curated",
        "--reason", "Controlled CI review of the primary source."
    )
) | Out-Null

$supportedSearch = Invoke-PrimusCommand -Label "answer-search-after-review" -Arguments (
    $dbArguments + @("answer-search", "evidence-gated workflow verifies")
)
if (($supportedSearch.Output -join [Environment]::NewLine) -notmatch [regex]::Escape($answerText)) {
    throw "Curated supporting evidence should make the claim answerable."
}

$evidenceB = Invoke-PrimusCommand -Label "add-contradictory-evidence" -Arguments (
    $dbArguments + @(
        "evidence-add",
        "--origin", "document",
        "--source-family", "ci-independent-counter-source",
        "--locator", "local:ci-counter-source",
        "--title", "CI independent counter source",
        "--excerpt", "Contradictory evidence for the controlled CI workflow."
    )
)
$evidenceBMatch = [regex]::Match(($evidenceB.Output -join [Environment]::NewLine), "Evidence saved: ([0-9a-fA-F-]{36})")
if (-not $evidenceBMatch.Success) { throw "Could not parse contradictory evidence ID." }
$evidenceBId = $evidenceBMatch.Groups[1].Value

Invoke-PrimusCommand -Label "link-contradictory-evidence" -Arguments (
    $dbArguments + @("evidence-link", $claimId, $evidenceBId, "--relation", "contradicts")
) | Out-Null
Invoke-PrimusCommand -Label "review-contradictory-evidence" -Arguments (
    $dbArguments + @(
        "evidence-review", $evidenceBId,
        "--trust-zone", "curated",
        "--reason", "Controlled CI review of independent contradictory evidence."
    )
) | Out-Null

$contestedSearch = Invoke-PrimusCommand -Label "answer-search-after-conflict" -Arguments (
    $dbArguments + @("answer-search", "evidence-gated workflow verifies")
)
if (($contestedSearch.Output -join [Environment]::NewLine) -notmatch "ABSTAIN") {
    throw "PRIMUS must abstain when curated contradictory evidence makes a claim contested."
}

$adminSearch = Invoke-PrimusCommand -Label "admin-search-contested-record" -Arguments (
    $dbArguments + @("search", "evidence-gated workflow verifies")
)
if (($adminSearch.Output -join [Environment]::NewLine) -notmatch "support=contested") {
    throw "Administrative search must expose the contested state."
}

Invoke-PrimusCommand -Label "refute-contested-claim" -Arguments (
    $dbArguments + @(
        "claim-refute", $claimId,
        "--reason", "CI test explicitly accepts the curated counter-evidence."
    )
) | Out-Null

$refutedRecord = Invoke-PrimusCommand -Label "show-refuted-claim" -Arguments (
    $dbArguments + @("show", $claimId)
)
if (($refutedRecord.Output -join [Environment]::NewLine) -notmatch "support_state: Refuted") {
    throw "The refuted state should remain inspectable in record history."
}

$doctorResult = Invoke-PrimusCommand -Label "doctor" -Arguments ($dbArguments + @("doctor"))
$doctorText = $doctorResult.Output -join [Environment]::NewLine
if ($doctorText -notmatch "sqlite_integrity=ok") {
    throw "SQLite integrity check did not report ok. Output: $doctorText"
}
if ($doctorText -notmatch "schema_version=2") {
    throw "Schema v2 was not active. Output: $doctorText"
}
if ($doctorText -notmatch "evidence_records=2") {
    throw "Expected two evidence records. Output: $doctorText"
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
        EvidenceWorkflow = "candidate_abstains_supported_answers_conflict_abstains_refuted_preserved"
        ClaimId = $claimId
        EvidenceRecords = 2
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

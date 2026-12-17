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
if (($refutedRecord.Output -join [Environment]::NewLine) -notmatch "support=refuted") {
    throw "The refuted state should remain inspectable in record history."
}

# Verify an online backup is a standalone point-in-time snapshot.
$backupDirectory = Join-Path $tempRoot "backups"
$backupPath = Join-Path $backupDirectory "primus-verified-backup.db"
Invoke-PrimusCommand -Label "create-verified-backup" -Arguments (
    $dbArguments + @("backup", $backupPath)
) | Out-Null
if (-not (Test-Path -LiteralPath $backupPath)) {
    throw "The backup command did not create its destination."
}

# A write made after the backup must not be visible in that snapshot.
$afterBackupText = "Post backup mutation marker must not enter the saved snapshot."
Invoke-PrimusCommand -Label "write-after-backup" -Arguments (
    $dbArguments + @(
        "add",
        "--kind", "fact",
        "--source", "local-validation-after-backup",
        $afterBackupText
    )
) | Out-Null

$backupDoctor = Invoke-PrimusCommand -Label "doctor-verified-backup" -Arguments (
    @("--db", $backupPath, "doctor")
)
$backupDoctorText = $backupDoctor.Output -join [Environment]::NewLine
if ($backupDoctorText -notmatch "sqlite_integrity=ok" -or
    $backupDoctorText -notmatch "schema_version=2" -or
    $backupDoctorText -notmatch "evidence_records=2") {
    throw "Backup integrity, schema, or evidence counts did not validate. Output: $backupDoctorText"
}

$backupClaim = Invoke-PrimusCommand -Label "show-claim-in-backup" -Arguments (
    @("--db", $backupPath, "show", $claimId)
)
if (($backupClaim.Output -join [Environment]::NewLine) -notmatch "support=refuted") {
    throw "Backup did not preserve the refuted claim and its state."
}

$backupSearch = Invoke-PrimusCommand -Label "search-backup-for-later-write" -Arguments (
    @("--db", $backupPath, "search", "post backup mutation marker")
)
if (($backupSearch.Output -join [Environment]::NewLine) -match "Post backup mutation marker") {
    throw "The backup contains a record created after the snapshot."
}

# The backup API must never overwrite a pre-existing destination.
$protectedDestination = Join-Path $tempRoot "protected-existing-destination.db"
Set-Content -LiteralPath $protectedDestination -Value "preserve-this-file" -NoNewline
$overwriteArguments = $dbArguments + @("backup", $protectedDestination)
$overwriteOutput = @(
    & $script:PrimusExe @overwriteArguments 2>&1 |
        ForEach-Object { [string]$_ }
)
$overwriteExitCode = $LASTEXITCODE
if ($overwriteExitCode -eq 0) {
    throw "PRIMUS unexpectedly overwrote an existing backup destination."
}
if ((Get-Content -LiteralPath $protectedDestination -Raw) -ne "preserve-this-file") {
    throw "A refused backup attempt modified the existing destination."
}
# Restore the validated snapshot into a new file and verify it independently.
$restoreDirectory = Join-Path $tempRoot "restored"
$restorePath = Join-Path $restoreDirectory "primus-restored.db"
Invoke-PrimusCommand -Label "restore-verified-backup" -Arguments @(
    "restore", $backupPath, $restorePath
) | Out-Null
if (-not (Test-Path -LiteralPath $restorePath)) {
    throw "Restore did not create its new destination."
}

$restoreDoctor = Invoke-PrimusCommand -Label "doctor-restored-database" -Arguments (
    @("--db", $restorePath, "doctor")
)
$restoreDoctorText = $restoreDoctor.Output -join [Environment]::NewLine
if ($restoreDoctorText -notmatch "sqlite_integrity=ok" -or
    $restoreDoctorText -notmatch "schema_version=2" -or
    $restoreDoctorText -notmatch "evidence_records=2") {
    throw "Restored database failed doctor validation. Output: $restoreDoctorText"
}

$restoredClaim = Invoke-PrimusCommand -Label "show-restored-refuted-claim" -Arguments (
    @("--db", $restorePath, "show", $claimId)
)
if (($restoredClaim.Output -join [Environment]::NewLine) -notmatch "support=refuted") {
    throw "Restored database did not preserve the refuted claim state."
}

$restoredLateSearch = Invoke-PrimusCommand -Label "search-restored-for-later-write" -Arguments (
    @("--db", $restorePath, "search", "post backup mutation marker")
)
if (($restoredLateSearch.Output -join [Environment]::NewLine) -match "Post backup mutation marker") {
    throw "Restored database contains a record created after the original backup."
}

$restoreOverwriteArguments = @("restore", $backupPath, $protectedDestination)
$restoreOverwriteOutput = @(
    & $script:PrimusExe @restoreOverwriteArguments 2>&1 |
        ForEach-Object { [string]$_ }
)
$restoreOverwriteExitCode = $LASTEXITCODE
if ($restoreOverwriteExitCode -eq 0) {
    throw "PRIMUS unexpectedly overwrote an existing restore destination."
}
if ((Get-Content -LiteralPath $protectedDestination -Raw) -ne "preserve-this-file") {
    throw "A refused restore attempt modified the existing destination."
}

$restoreWithDbPath = Join-Path $tempRoot "restore-with-db-must-fail.db"
$restoreWithDbArguments = $dbArguments + @(
    "restore", $backupPath, $restoreWithDbPath
)
$restoreWithDbOutput = @(
    & $script:PrimusExe @restoreWithDbArguments 2>&1 |
        ForEach-Object { [string]$_ }
)
$restoreWithDbExitCode = $LASTEXITCODE
if ($restoreWithDbExitCode -eq 0) {
    throw "PRIMUS unexpectedly accepted --db with the restore command."
}
if (Test-Path -LiteralPath $restoreWithDbPath) {
    throw "Invalid restore invocation with --db created a destination."
}

# Export the complete live memory to a portable JSONL file, then import it
# into a new database and compare epistemic retrieval and preserved history.
$jsonlDirectory = Join-Path $tempRoot "jsonl"
$jsonlExportPath = Join-Path $jsonlDirectory "primus-export.jsonl"
$jsonlImportPath = Join-Path $jsonlDirectory "primus-imported.db"
Invoke-PrimusCommand -Label "export-jsonl" -Arguments (
    $dbArguments + @("export-jsonl", $jsonlExportPath)
) | Out-Null
if (-not (Test-Path -LiteralPath $jsonlExportPath)) {
    throw "JSONL export did not create its destination."
}

Invoke-PrimusCommand -Label "import-jsonl" -Arguments @(
    "import-jsonl", $jsonlExportPath, $jsonlImportPath
) | Out-Null
if (-not (Test-Path -LiteralPath $jsonlImportPath)) {
    throw "JSONL import did not create its new database destination."
}

$jsonlDoctor = Invoke-PrimusCommand -Label "doctor-jsonl-import" -Arguments (
    @("--db", $jsonlImportPath, "doctor")
)
$jsonlDoctorText = $jsonlDoctor.Output -join [Environment]::NewLine
if ($jsonlDoctorText -notmatch "sqlite_integrity=ok" -or
    $jsonlDoctorText -notmatch "schema_version=2" -or
    $jsonlDoctorText -notmatch "evidence_records=2") {
    throw "Imported JSONL database failed doctor validation. Output: $jsonlDoctorText"
}

$jsonlClaim = Invoke-PrimusCommand -Label "show-jsonl-refuted-claim" -Arguments (
    @("--db", $jsonlImportPath, "show", $claimId)
)
if (($jsonlClaim.Output -join [Environment]::NewLine) -notmatch "support=refuted") {
    throw "JSONL import did not preserve refuted claim history."
}

$jsonlLateSearch = Invoke-PrimusCommand -Label "search-jsonl-post-backup-write" -Arguments (
    @("--db", $jsonlImportPath, "search", "post backup mutation marker")
)
if (($jsonlLateSearch.Output -join [Environment]::NewLine) -notmatch "Post backup mutation marker") {
    throw "JSONL export did not include current source records written after the backup."
}

$jsonlAnswerSearch = Invoke-PrimusCommand -Label "answer-search-jsonl-refuted-claim" -Arguments (
    @("--db", $jsonlImportPath, "answer-search", "evidence-gated workflow verifies")
)
if (($jsonlAnswerSearch.Output -join [Environment]::NewLine) -notmatch "ABSTAIN") {
    throw "JSONL import changed answer-safe abstention behavior."
}

# A modified entity line must fail the footer digest and must not create a DB.
$jsonlTamperedPath = Join-Path $jsonlDirectory "primus-export-tampered.jsonl"
$jsonlTamperedDestination = Join-Path $jsonlDirectory "must-not-import-tampered.db"
$jsonlText = [System.IO.File]::ReadAllText($jsonlExportPath)
$jsonlTamperedText = $jsonlText.Replace(
    "The evidence-gated workflow verifies answer retrieval only after source review.",
    "The evidence-gated workflow verifies answer retrieval only after source tampering."
)
if ($jsonlTamperedText -eq $jsonlText) {
    throw "Could not locate the expected JSONL claim text for the tamper test."
}
$utf8NoBom = [System.Text.UTF8Encoding]::new($false)
[System.IO.File]::WriteAllText($jsonlTamperedPath, $jsonlTamperedText, $utf8NoBom)

$tamperedImportOutput = @(
    & $script:PrimusExe @(
        "import-jsonl", $jsonlTamperedPath, $jsonlTamperedDestination
    ) 2>&1 | ForEach-Object { [string]$_ }
)
$tamperedImportExitCode = $LASTEXITCODE
if ($tamperedImportExitCode -eq 0 -or (Test-Path -LiteralPath $jsonlTamperedDestination)) {
    throw "Tampered JSONL was accepted or created an import destination."
}

# Import must also refuse a path that already exists and never overwrite it.
$importOverwriteOutput = @(
    & $script:PrimusExe @(
        "import-jsonl", $jsonlExportPath, $protectedDestination
    ) 2>&1 | ForEach-Object { [string]$_ }
)
$importOverwriteExitCode = $LASTEXITCODE
if ($importOverwriteExitCode -eq 0) {
    throw "PRIMUS unexpectedly overwrote an existing JSONL import destination."
}
if ((Get-Content -LiteralPath $protectedDestination -Raw) -ne "preserve-this-file") {
    throw "A refused JSONL import modified the existing destination."
}

$jsonlWithDbPath = Join-Path $jsonlDirectory "import-with-db-must-fail.db"
$jsonlWithDbArguments = $dbArguments + @(
    "import-jsonl", $jsonlExportPath, $jsonlWithDbPath
)
$jsonlWithDbOutput = @(
    & $script:PrimusExe @jsonlWithDbArguments 2>&1 |
        ForEach-Object { [string]$_ }
)
$jsonlWithDbExitCode = $LASTEXITCODE
if ($jsonlWithDbExitCode -eq 0 -or (Test-Path -LiteralPath $jsonlWithDbPath)) {
    throw "PRIMUS unexpectedly accepted --db with import-jsonl."
}
Invoke-PrimusCommand -Label "rebuild-fts-index" -Arguments (
    $dbArguments + @("rebuild-fts")
) | Out-Null
$doctorResult = Invoke-PrimusCommand -Label "doctor" -Arguments ($dbArguments + @("doctor"))
$doctorText = $doctorResult.Output -join [Environment]::NewLine
if ($doctorText -notmatch "sqlite_integrity=ok") {
    throw "SQLite integrity check did not report ok. Output: $doctorText"
}
if ($doctorText -notmatch "fts5_integrity=ok") {
    throw "FTS5 integrity check did not report ok. Output: $doctorText"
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
        VerifiedBackupSizeBytes = (Get-Item -LiteralPath $backupPath).Length
        BackupVerified = $true
        BackupSnapshotExcludesLaterWrites = $true
        ExistingBackupDestinationPreserved = $true
        RestoreVerified = $true
        RestorePreservesHistory = $true
        ExistingRestoreDestinationPreserved = $true
        RestoreRejectsGlobalDbOption = $true
        RestoredDatabaseSizeBytes = (Get-Item -LiteralPath $restorePath).Length
        JsonlExportVerified = $true
        JsonlImportVerified = $true
        JsonlPreservesRefutedHistory = $true
        JsonlPreservesAnswerAbstention = $true
        JsonlTamperRejected = $true
        JsonlExistingDestinationPreserved = $true
        JsonlImportRejectsGlobalDbOption = $true
        Fts5RebuildAndIntegrityVerified = $true
        JsonlExportSizeBytes = (Get-Item -LiteralPath $jsonlExportPath).Length
        JsonlImportedDatabaseSizeBytes = (Get-Item -LiteralPath $jsonlImportPath).Length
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

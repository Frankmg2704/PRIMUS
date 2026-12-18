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


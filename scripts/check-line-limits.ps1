$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$extensions = @(".rs", ".cs", ".ps1", ".py")
$excluded = @("target", "dist", ".git", "vendor", "node_modules")
$violations = @()
$files = Get-ChildItem -LiteralPath $root -Recurse -File |
    Where-Object {
        $extensions -contains $_.Extension.ToLowerInvariant() -and
        -not ($_.FullName -split '[\\/]' | Where-Object { $excluded -contains $_ })
    }
foreach ($file in $files) {
    $count = (Get-Content -LiteralPath $file.FullName | Measure-Object -Line).Lines
    if ($count -gt 500) {
        $violations += [PSCustomObject]@{
            Path = $file.FullName.Substring($root.Length + 1)
            Lines = $count
        }
    }
}
if ($violations.Count -gt 0) {
    $violations | Format-Table -AutoSize | Out-String | Write-Error
    throw "Source files must not exceed 500 lines."
}
Write-Host "500-line source rule: PASS ($($files.Count) files checked)."

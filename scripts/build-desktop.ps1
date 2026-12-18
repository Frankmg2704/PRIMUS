$ErrorActionPreference = "Stop"
$desktopDir = Join-Path $PSScriptRoot "..\desktop"
$sources = @(
    (Join-Path $desktopDir "PrimusDesktop.cs"),
    (Join-Path $desktopDir "MainWindow.cs"),
    (Join-Path $desktopDir "MainWindow.Process.cs"),
    (Join-Path $desktopDir "MainWindow.Chat.cs")
)
$outDir = Join-Path $PSScriptRoot "..\dist\desktop"
New-Item -ItemType Directory -Force -Path $outDir | Out-Null
$csc = Join-Path $env:WINDIR "Microsoft.NET\Framework64\v4.0.30319\csc.exe"
if (!(Test-Path $csc)) { throw "64-bit .NET Framework C# compiler not found: $csc" }
& $csc /nologo /target:winexe /platform:x64 /optimize+ /out:"$outDir\PRIMUS.exe" /reference:System.Windows.Forms.dll /reference:System.Drawing.dll $sources
if ($LASTEXITCODE -ne 0) { throw "Desktop GUI compilation failed." }
Write-Host "Built $outDir\PRIMUS.exe"

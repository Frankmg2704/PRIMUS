param(
    [string]$Destination = (Join-Path $PSScriptRoot "models")
)

$ErrorActionPreference = "Stop"
$modelName = "Qwen3.5-0.8B-Q4_K_M.gguf"
$modelUrl = "https://huggingface.co/axteam/Qwen3.5-0.8B-GGUF/resolve/main/Qwen3.5-0.8B-Q4_K_M.gguf?download=true"
New-Item -ItemType Directory -Path $Destination -Force | Out-Null
$target = Join-Path $Destination $modelName
$partial = "$target.partial"

if ((Test-Path -LiteralPath $target) -and (Get-Item -LiteralPath $target).Length -ge 500MB) {
    $stream = [System.IO.File]::OpenRead($target)
    try {
        $magic = New-Object byte[] 4
        [void]$stream.Read($magic, 0, 4)
    }
    finally { $stream.Dispose() }
    if ([System.Text.Encoding]::ASCII.GetString($magic) -eq "GGUF") {
        Write-Host "Modelo ya descargado y con cabecera GGUF válida: $target"
        exit 0
    }
    throw "El archivo existente no tiene una cabecera GGUF válida: $target"
}

Write-Host "Descargando Qwen3.5-0.8B Q4_K_M (~542 MB)..."
Write-Host "Destino: $target"
& curl.exe --location --fail --show-error --retry 5 --retry-delay 3 --continue-at - --output $partial $modelUrl
if ($LASTEXITCODE -ne 0) {
    throw "La descarga falló. Vuelve a ejecutar el script; intentará continuar desde el archivo parcial."
}

$info = Get-Item -LiteralPath $partial
if ($info.Length -lt 500MB) {
    throw "La descarga parece incompleta: $($info.Length) bytes."
}
$stream = [System.IO.File]::OpenRead($partial)
try {
    $magic = New-Object byte[] 4
    [void]$stream.Read($magic, 0, 4)
}
finally { $stream.Dispose() }
if ([System.Text.Encoding]::ASCII.GetString($magic) -ne "GGUF") {
    throw "La descarga no contiene un encabezado GGUF válido."
}
Move-Item -LiteralPath $partial -Destination $target -Force
Write-Host "Modelo listo: $target"

# Baixa o friendo-stream.exe (transmissão do jogo) que vai dentro do instalador oficial.
# O arquivo vem de uma release fixa deste repositório e só é aceito se o SHA-256 bater com
# src-tauri/stream-component.json. Para compilar o launcher sem transmissão, ele não é preciso.
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$tauriDir = Join-Path (Split-Path -Parent $PSScriptRoot) "src-tauri"
$component = Get-Content -Raw (Join-Path $tauriDir "stream-component.json") | ConvertFrom-Json
$outDir = Join-Path $tauriDir "binaries"
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

foreach ($file in $component.files) {
    $target = Join-Path $outDir $file.asset
    if ((Test-Path $target) -and (Get-FileHash $target -Algorithm SHA256).Hash -eq $file.sha256) {
        Write-Host "ok (já baixado): $($file.asset)"
        continue
    }
    $partial = "$target.part"
    $url = "https://github.com/creachec/friendo-launcher/releases/download/$($component.tag)/$($file.asset)"
    Invoke-WebRequest -Uri $url -OutFile $partial -UseBasicParsing
    $hash = (Get-FileHash $partial -Algorithm SHA256).Hash
    if ($hash -ne $file.sha256) {
        Remove-Item $partial -Force
        throw "SHA-256 inesperado em $($file.asset): $hash"
    }
    Move-Item $partial $target -Force
    Write-Host "ok: $($file.asset)"
}

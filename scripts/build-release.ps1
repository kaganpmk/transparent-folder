param(
    [string]$Version = "v2.0.0",
    [string]$Target = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    if ($Target) {
        cargo build --release --target $Target
        $exePath = Join-Path $root "target\$Target\release\TransparentFolder.exe"
    } else {
        cargo build --release
        $exePath = Join-Path $root "target\release\TransparentFolder.exe"
    }

    if (-not (Test-Path $exePath)) {
        throw "Built executable not found at $exePath"
    }

    $releaseDir = Join-Path $root "release"
    $stageDir = Join-Path $releaseDir "stage"
    New-Item -ItemType Directory -Force -Path $releaseDir | Out-Null
    if (Test-Path $stageDir) { Remove-Item -Recurse -Force $stageDir }
    New-Item -ItemType Directory -Force -Path $stageDir | Out-Null

    Copy-Item -Force $exePath (Join-Path $stageDir "TransparentFolder.exe")

    $uninstallContent = @"
@echo off
echo TransparentFolder kaldiriliyor / Uninstalling TransparentFolder...
"%~dp0TransparentFolder.exe" --uninstall
echo Tamamlandi / Done. Files in %%LocalAppData%%\TransparentFolder\vault are preserved.
pause
"@
    Set-Content -Path (Join-Path $stageDir "Uninstall.bat") -Value $uninstallContent -Encoding Ascii

    $zipName = "TransparentFolder-$Version-win-x64.zip"
    $zipPath = Join-Path $releaseDir $zipName
    if (Test-Path $zipPath) { Remove-Item -Force $zipPath }
    Compress-Archive -Path "$stageDir\*" -DestinationPath $zipPath -CompressionLevel Optimal
    Remove-Item -Recurse -Force $stageDir

    $hash = (Get-FileHash -Algorithm SHA256 $zipPath).Hash.ToLower()
    Set-Content -Path (Join-Path $releaseDir "SHA256SUMS.txt") -Value "$hash  $zipName" -Encoding Ascii

    $sizeMb = [math]::Round((Get-Item $zipPath).Length / 1MB, 2)
    Write-Host "Packaged $zipName ($sizeMb MB) SHA256=$hash"
} finally {
    Pop-Location
}

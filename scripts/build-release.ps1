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

    $uninstallContent = @'
@echo off
setlocal
set "DIR=%~dp0"
set "EXE=%~dp0TransparentFolder.exe"
set "SELF=%~f0"
set "DIR_CLEAN=%DIR:~0,-1%"

echo TransparentFolder kaldiriliyor / Uninstalling TransparentFolder...
if exist "%EXE%" (
    start "" /wait "%EXE%" --uninstall
)

for /l %%i in (1,1,10) do (
    if exist "%EXE%" (
        del /f /q "%EXE%" >nul 2>&1
        if exist "%EXE%" timeout /t 1 /nobreak >nul
    )
)
if exist "%EXE%" (
    taskkill /f /im TransparentFolder.exe >nul 2>&1
    timeout /t 1 /nobreak >nul
    del /f /q "%EXE%" >nul 2>&1
)

echo.
echo Tamamlandi / Done!
echo TransparentFolder.exe ve Uninstall.bat siliniyor / Removing files...
echo Klasor icindeki dosyalariniz korundu / Your files were preserved:
echo   %LocalAppData%\TransparentFolder\vault
echo.
pause

cd /d "%TEMP%"
(goto) 2>nul & del /f /q "%SELF%" >nul 2>&1 & rmdir "%DIR_CLEAN%" >nul 2>&1
'@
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

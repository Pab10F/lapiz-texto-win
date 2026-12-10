<#
.SYNOPSIS
  Instala Lápiz a Texto (Rust + Tauri v2) en Windows para el usuario actual.
#>
param(
    [switch]$NoAutostart
)

$ErrorActionPreference = 'Stop'
$srcExe = Join-Path $PSScriptRoot 'src-tauri\target\release\lapiz-texto-win.exe'
if (-not (Test-Path $srcExe)) {
    throw "No se encontró el binario compilado en $srcExe. Ejecuta primero: npm run build"
}

$installDir = Join-Path $env:LOCALAPPDATA 'LapizTexto'
$destExe = Join-Path $installDir 'lapiz-texto-win.exe'

Get-Process 'lapiz-texto-win' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 300

New-Item -ItemType Directory -Force -Path $installDir | Out-Null
Copy-Item -LiteralPath $srcExe -Destination $destExe -Force

$shell = New-Object -ComObject WScript.Shell
$programs = [Environment]::GetFolderPath('Programs')
$startShortcut = $shell.CreateShortcut((Join-Path $programs 'Lápiz a Texto.lnk'))
$startShortcut.TargetPath = $destExe
$startShortcut.WorkingDirectory = $installDir
$startShortcut.Description = 'Lápiz a Texto (Ctrl+Alt+W)'
$startShortcut.Save()

$startup = [Environment]::GetFolderPath('Startup')
$autoShortcutPath = Join-Path $startup 'Lápiz a Texto.lnk'
if ($NoAutostart) {
    Remove-Item -LiteralPath $autoShortcutPath -Force -ErrorAction SilentlyContinue
} else {
    $autoShortcut = $shell.CreateShortcut($autoShortcutPath)
    $autoShortcut.TargetPath = $destExe
    $autoShortcut.WorkingDirectory = $installDir
    $autoShortcut.Description = 'Lápiz a Texto (Ctrl+Alt+W)'
    $autoShortcut.Save()
}

Write-Host "OK: Lápiz a Texto instalado en $destExe" -ForegroundColor Green
Write-Host "    Acceso directo creado en el Menú Inicio (y arranque automático)." -ForegroundColor Cyan
Write-Host "    Atajo global: Ctrl + Alt + W" -ForegroundColor Cyan

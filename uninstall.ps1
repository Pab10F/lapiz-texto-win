$ErrorActionPreference = 'SilentlyContinue'
Get-Process 'lapiz-texto-win' | Stop-Process -Force
Start-Sleep -Milliseconds 300

Remove-Item -LiteralPath (Join-Path ([Environment]::GetFolderPath('Programs')) 'Lápiz a Texto.lnk') -Force
Remove-Item -LiteralPath (Join-Path ([Environment]::GetFolderPath('Startup')) 'Lápiz a Texto.lnk') -Force
Remove-Item -LiteralPath (Join-Path $env:LOCALAPPDATA 'LapizTexto') -Recurse -Force

Write-Host "Lápiz a Texto desinstalado. (Tus plantillas e historial en $env:APPDATA\LapizTexto se conservaron.)" -ForegroundColor Yellow

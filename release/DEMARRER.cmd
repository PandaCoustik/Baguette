@echo off
setlocal
set "BAGUETTE_LAUNCHER=%~dp0Baguette.exe"
powershell.exe -NoProfile -Command "$url='http://127.0.0.1:47931'; $ready=$false; try { $ready=(Invoke-WebRequest -UseBasicParsing $url -TimeoutSec 1).StatusCode -eq 200 } catch {}; if(-not $ready) { $bot=Start-Process -FilePath $env:BAGUETTE_LAUNCHER -WindowStyle Hidden -PassThru; for($i=0;$i -lt 30 -and -not $bot.HasExited;$i++){ try { $ready=(Invoke-WebRequest -UseBasicParsing $url -TimeoutSec 1).StatusCode -eq 200; if($ready){break} } catch {}; Start-Sleep -Milliseconds 200 } }; if(-not $ready){Write-Error 'Baguette failed to start.';exit 1}; Start-Process $url"
if errorlevel 1 pause

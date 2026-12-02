$url = 'http://127.0.0.1:47931/'
try { $running = (Invoke-WebRequest -UseBasicParsing $url -TimeoutSec 1).StatusCode -eq 200 }
catch { $running = $false }
if (-not $running) {
    $bot = Join-Path $PSScriptRoot 'Baguette.exe'
    if (-not (Test-Path -LiteralPath $bot)) { $bot = Join-Path $PSScriptRoot 'pandora-discord.exe' }
    Start-Process -FilePath $bot -WindowStyle Hidden
    for ($attempt = 0; $attempt -lt 30; $attempt++) {
        try { if ((Invoke-WebRequest -UseBasicParsing $url -TimeoutSec 1).StatusCode -eq 200) { break } }
        catch { Start-Sleep -Milliseconds 200 }
    }
}
Start-Process $url

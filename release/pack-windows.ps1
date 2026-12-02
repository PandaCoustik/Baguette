param(
    [string]$Executable = 'target/release/pandora-discord.exe',
    [string]$Output = 'dist'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $root
try {
    $binary = (Resolve-Path -LiteralPath $Executable).Path
    $out = (New-Item -ItemType Directory -Path $Output -Force).FullName
    $asset = Join-Path $out 'Baguette-Windows-x64.exe'
    $archive = Join-Path $out 'Baguette-Windows-x64.zip'
    Copy-Item -LiteralPath $binary -Destination $asset -Force

    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $files = [ordered]@{
        'Baguette.exe' = $asset
        'DEMARRER.cmd' = (Join-Path $PSScriptRoot 'DEMARRER.cmd')
        'PREMIER-DEMARRAGE.txt' = (Join-Path $PSScriptRoot 'PREMIER-DEMARRAGE.txt')
    }
    $temp = Join-Path $out ("package-" + [guid]::NewGuid().ToString() + ".zip")
    try {
        $zip = [IO.Compression.ZipFile]::Open($temp, [IO.Compression.ZipArchiveMode]::Create)
        try {
            foreach ($name in $files.Keys) {
                [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $files[$name], $name)
            }
        } finally { $zip.Dispose() }
        $check = [IO.Compression.ZipFile]::OpenRead($temp)
        try {
            if (($check.Entries.Name -join '|') -ne ($files.Keys -join '|')) {
                throw 'Unexpected content in release ZIP'
            }
        } finally { $check.Dispose() }
        Move-Item -LiteralPath $temp -Destination $archive -Force
    } finally {
        if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp }
    }
    Get-FileHash -LiteralPath $asset,$archive -Algorithm SHA256 |
        ForEach-Object { "$($_.Hash.ToLowerInvariant())  $([IO.Path]::GetFileName($_.Path))" } |
        Set-Content -LiteralPath (Join-Path $out 'SHA256SUMS.txt') -Encoding ascii
} finally { Pop-Location }

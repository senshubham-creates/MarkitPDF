# Downloads the reading voice, Supertonic 3 by Supertone (about 130 MB), into
# desktop\voice\. MarkitPDF reads aloud with it offline.
# Usage (PowerShell, from the desktop folder): .\scripts\fetch-voice.ps1
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")
$Name = "sherpa-onnx-supertonic-3-tts-int8-2026-05-11"
# The engine that speaks with it, which the build takes from desktop\voice-engine.
$Engine = "sherpa-onnx-v2.0.4-win-x64-static-MT-Release-lib.tar.bz2"

# The expected SHA-256 of a download.
function Get-Sum($Name) {
    $Line = Get-Content scripts\checksums.txt | Where-Object { $_ -like "*  $Name" }
    if (-not $Line) { throw "$Name isn't in scripts\checksums.txt" }
    return ($Line -split " ")[0]
}

$Tmp = Join-Path $env:TEMP "markitpdf-voice-$([guid]::NewGuid())"
New-Item -ItemType Directory $Tmp | Out-Null
try {
    Write-Host "Downloading the Supertonic 3 voice"
    $Archive = Join-Path $Tmp "voice.tar.bz2"
    Invoke-WebRequest -UseBasicParsing -OutFile $Archive "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/$Name.tar.bz2"
    if ((Get-FileHash $Archive -Algorithm SHA256).Hash -ne (Get-Sum "$Name.tar.bz2")) { Remove-Item $Archive; throw "The download isn't the expected file" }
    & "$env:SystemRoot\System32\tar.exe" -xjf $Archive -C $Tmp
    if ($LASTEXITCODE -ne 0) { throw "Unpacking the voice failed" }
    if (Test-Path voice) { Remove-Item -Recurse -Force voice }
    New-Item -ItemType Directory voice | Out-Null
    foreach ($f in "*.onnx", "*.bin", "tts.json") { Move-Item (Join-Path $Tmp "$Name\$f") voice }
    Copy-Item packaging\voice\LICENSE, packaging\voice\NOTICE.txt voice
    Write-Host "The voice is in $(Resolve-Path voice)"

    Write-Host "Downloading the voice engine"
    $Archive = Join-Path $Tmp $Engine
    Invoke-WebRequest -UseBasicParsing -OutFile $Archive "https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.4/$Engine"
    if ((Get-FileHash $Archive -Algorithm SHA256).Hash -ne (Get-Sum "$Engine")) { Remove-Item $Archive; throw "The download isn't the expected file" }
    New-Item -ItemType Directory -Force voice-engine | Out-Null
    Move-Item -Force $Archive voice-engine
} finally {
    Remove-Item -Recurse -Force $Tmp
}

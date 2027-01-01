# Downloads the reading voice, Supertonic 3 by Supertone (about 130 MB), into
# desktop\voice\. MarkitPDF reads aloud with it offline.
# Usage (PowerShell, from the desktop folder): .\scripts\fetch-voice.ps1
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")
$Name = "sherpa-onnx-supertonic-3-tts-int8-2026-05-11"
$Sha256 = "82fa96f91c4ef8abaae3a14a3f4153facf88bed821d1f7331cec2700f432c427"

$Tmp = Join-Path $env:TEMP "markitpdf-voice-$([guid]::NewGuid())"
New-Item -ItemType Directory $Tmp | Out-Null
try {
    Write-Host "Downloading the Supertonic 3 voice"
    $Archive = Join-Path $Tmp "voice.tar.bz2"
    Invoke-WebRequest -UseBasicParsing -OutFile $Archive "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models/$Name.tar.bz2"
    if ((Get-FileHash $Archive -Algorithm SHA256).Hash -ne $Sha256) { throw "The download isn't the expected file" }
    & "$env:SystemRoot\System32\tar.exe" -xjf $Archive -C $Tmp
    if ($LASTEXITCODE -ne 0) { throw "Unpacking the voice failed" }
    if (Test-Path voice) { Remove-Item -Recurse -Force voice }
    New-Item -ItemType Directory voice | Out-Null
    foreach ($f in "*.onnx", "*.bin", "tts.json") { Move-Item (Join-Path $Tmp "$Name\$f") voice }
    Copy-Item packaging\voice\LICENSE, packaging\voice\NOTICE.txt voice
    Write-Host "The voice is in $(Resolve-Path voice)"
} finally {
    Remove-Item -Recurse -Force $Tmp
}

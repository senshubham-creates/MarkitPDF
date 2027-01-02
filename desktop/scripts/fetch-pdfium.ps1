# Downloads the PDFium library for Windows into desktop\pdfium\.
# MarkitPDF finds it there when you run `cargo run` from the desktop folder.
# Usage (PowerShell, from the desktop folder): .\scripts\fetch-pdfium.ps1 [-Platform win-x64|win-arm64]
param([string]$Platform = "win-x64")
$ErrorActionPreference = "Stop"

$Tag = if ($env:PDFIUM_TAG) { $env:PDFIUM_TAG } else { "chromium/8218" }
Set-Location (Join-Path $PSScriptRoot "..")

# The expected SHA-256 of a download.
function Get-Sum($Name) {
    $Line = Get-Content scripts\checksums.txt | Where-Object { $_ -like "*  $Name" }
    if (-not $Line) { throw "$Name isn't in scripts\checksums.txt" }
    return ($Line -split " ")[0]
}

$Url = "https://github.com/bblanchon/pdfium-binaries/releases/download/$($Tag -replace '/', '%2F')/pdfium-$Platform.tgz"
Write-Host "Downloading $Url"
$Archive = Join-Path $env:TEMP "pdfium-$Platform.tgz"
Invoke-WebRequest -UseBasicParsing -Uri $Url -OutFile $Archive
if ((Get-FileHash $Archive -Algorithm SHA256).Hash -ne (Get-Sum "$($Tag -replace '/', '-')/pdfium-$Platform.tgz")) { Remove-Item $Archive; throw "The download isn't the expected file" }
if (Test-Path pdfium) { Remove-Item -Recurse -Force pdfium }
New-Item -ItemType Directory pdfium | Out-Null
tar -xzf $Archive -C pdfium
Write-Host "PDFium is in $(Resolve-Path pdfium)\bin"

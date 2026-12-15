# Downloads the PDFium library for Windows into desktop\pdfium\.
# MarkitPDF finds it there when you run `cargo run` from the desktop folder.
# Usage (PowerShell, from the desktop folder): .\scripts\fetch-pdfium.ps1 [-Platform win-x64|win-arm64]
param([string]$Platform = "win-x64")
$ErrorActionPreference = "Stop"

$Tag = if ($env:PDFIUM_TAG) { $env:PDFIUM_TAG } else { "chromium/8206" }
Set-Location (Join-Path $PSScriptRoot "..")

$Url = "https://github.com/bblanchon/pdfium-binaries/releases/download/$($Tag -replace '/', '%2F')/pdfium-$Platform.tgz"
Write-Host "Downloading $Url"
if (Test-Path pdfium) { Remove-Item -Recurse -Force pdfium }
New-Item -ItemType Directory pdfium | Out-Null
$Archive = Join-Path $env:TEMP "pdfium-$Platform.tgz"
Invoke-WebRequest -Uri $Url -OutFile $Archive
tar -xzf $Archive -C pdfium
Write-Host "PDFium is in $(Resolve-Path pdfium)\bin"

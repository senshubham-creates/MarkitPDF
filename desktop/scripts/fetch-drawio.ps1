# Downloads the draw.io diagram editor (Apache-2.0, https://github.com/jgraph/drawio)
# into desktop\drawio\. MarkitPDF runs it offline from there for the "Diagram"
# button on notes. Needs git.
# Usage (PowerShell, from the desktop folder): .\scripts\fetch-drawio.ps1
$ErrorActionPreference = "Stop"
$Tag = "v33.0.3"
# What that version is: a tag can be moved, a commit can't change.
$Commit = "a8eacfb7a481caaafceef5ab7dd7453d12bb1c50"
Set-Location (Join-Path $PSScriptRoot "..")

$Tmp = Join-Path $env:TEMP "markitpdf-drawio-$([guid]::NewGuid())"
Write-Host "Downloading draw.io $Tag"
git -c advice.detachedHead=false clone --quiet --depth 1 --branch $Tag https://github.com/jgraph/drawio $Tmp
if ($LASTEXITCODE -ne 0) { throw "git clone failed" }
try {
    if ((git -C $Tmp rev-parse HEAD) -ne $Commit) { throw "draw.io $Tag isn't the expected commit" }
    $Web = Join-Path $Tmp "src\main\webapp"
    # Left out: the server side, the unminified sources (only used with dev=1),
    # the cloud-storage pages, the offline web-app worker and source maps.
    $Drop = @("WEB-INF", "META-INF", "connect", "js\diagramly", "js\grapheditor", "mxgraph\src",
              "js\integrate.min.js", "js\embed.dev.js", "teams.html", "onedrive3.html",
              "monday-app-association.json")
    foreach ($d in $Drop) { $p = Join-Path $Web $d; if (Test-Path $p) { Remove-Item -Recurse -Force $p } }
    Get-ChildItem $Web -Filter "service-worker.js*" | Remove-Item -Force
    Get-ChildItem $Web -Filter "workbox-*.js*" | Remove-Item -Force
    Get-ChildItem $Web -Recurse -Filter "*.map" | Remove-Item -Force

    if (Test-Path drawio) { Remove-Item -Recurse -Force drawio }
    Move-Item $Web drawio
    Copy-Item (Join-Path $Tmp "LICENSE") drawio\LICENSE
    Copy-Item (Join-Path $Tmp "VERSION") drawio\VERSION
    Set-Content drawio\TAG $Tag
    Write-Host "draw.io $(Get-Content drawio\VERSION) is in $(Resolve-Path drawio)"
} finally {
    if (Test-Path $Tmp) { Remove-Item -Recurse -Force $Tmp }
}

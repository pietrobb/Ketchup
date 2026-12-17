[CmdletBinding()]
param(
    # The release folder; Ketchup-Viewer-<version>-Web.zip is written into it.
    [Parameter(Mandatory = $true)][string]$OutputDir,
    [Parameter(Mandatory = $true)][string]$Version,
    # The sample package the zip carries as model.ketchup-view.
    [Parameter(Mandatory = $true)][string]$Model
)

# Builds Ketchup-Viewer-<version>-Web.zip: the web Viewer as a static site a
# manufacturer unzips onto their web server, with the sample package, the
# notices and a README on hosting, shared links and embedding. Then checks the
# zip as a host gets it (viewer/web/tests/web_zip_check.py): unzipped, served
# and opened in a headless browser, it shows the sample and refuses a cut-short
# package. Nothing is uploaded or published.
$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest
$root = Resolve-Path (Join-Path $PSScriptRoot "..\..")

$zipPath = Join-Path $OutputDir "Ketchup-Viewer-$Version-Web.zip"
if (Test-Path -LiteralPath $zipPath) {
    throw "$zipPath already exists; refusing to overwrite it."
}
$stageDir = Join-Path ([IO.Path]::GetTempPath()) ("ketchup-web-viewer-" + [Guid]::NewGuid().ToString("N"))
try {
    & (Join-Path $PSScriptRoot "build-web-viewer.ps1") -OutputDir $stageDir -Model $Model
    $readme = @"
Ketchup Viewer $Version
Web (static site)

The web Ketchup Viewer shows a .ketchup-view package exported from Ketchup
(File > Viewer > Export package) in the customer's browser. It needs no
installation or account, and nothing is uploaded: the customer's comments stay in
the browser until they save them as a .ketchup-comments file for the author.

Hosting
1. Unzip this folder into a folder of your web site, e.g. /viewer/.
2. Serve it over HTTPS, .wasm as application/wasm and .ketchup-view as
   application/octet-stream. There is no server-side code; any static hosting works.
3. Put your .ketchup-view packages beside it, e.g. /viewer/designs/kitchen.ketchup-view.
   model.ketchup-view here is a sample kitchen; delete it or keep it for a test.

Shared link
    https://example.com/viewer/index.html?model=designs/kitchen.ketchup-view
model is a path relative to index.html, or an https address on an origin listed
in the ketchup-viewer-allowed-origins meta tag of index.html (served with CORS).
Other addresses are refused.

Embedding in a page
    <iframe src="https://example.com/viewer/index.html?model=designs/kitchen.ketchup-view"
            title="Ketchup Viewer" allow="fullscreen" width="960" height="600"
            sandbox="allow-scripts allow-same-origin allow-downloads"></iframe>
embed-test.html is a working example with the sample package.

Anyone who has the link can open and download the model. For a confidential
design, restrict access to the folder on your server (login, expiring links).

Content-Security-Policy, CORS and browser support: viewer/web/HOSTING.md in the
Ketchup repository. THIRD_PARTY_NOTICES.txt must be served with the Viewer.
"@
    [IO.File]::WriteAllText((Join-Path $stageDir "README.txt"), ($readme.TrimStart() -replace "`r?`n", "`r`n") + "`r`n", [Text.UTF8Encoding]::new($false))
    Compress-Archive -Path (Join-Path $stageDir "*") -DestinationPath $zipPath -CompressionLevel Optimal
} finally {
    if (Test-Path -LiteralPath $stageDir) { Remove-Item -LiteralPath $stageDir -Recurse -Force }
}

& python (Join-Path $root "viewer\web\tests\web_zip_check.py") $zipPath
if ($LASTEXITCODE -ne 0) {
    Remove-Item -LiteralPath $zipPath -Force
    throw "The web Viewer from $zipPath did not open the sample or did not refuse a damaged package; the zip was removed."
}
Write-Host "Web Viewer: $zipPath"

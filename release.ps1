# Publishes a GitHub release from the local build (no cloud compile).
# Usage: run build.bat, then: .\release.ps1 v1.2.3   (notes come from docs\release-notes.md)
param([Parameter(Mandatory)][string]$Tag)
$ErrorActionPreference = "Stop"
$exe = Join-Path $PSScriptRoot "dist\Relay.exe"
if (-not (Test-Path $exe)) { throw "Run build.bat first: $exe is missing" }
$sha = (Get-FileHash $exe -Algorithm SHA256).Hash.ToLower()
$changes = Get-Content (Join-Path $PSScriptRoot "docs\release-notes.md") -Raw
$notes = "$changes`n`n**SHA-256 (``Relay.exe``):** ``$sha``"
git tag $Tag
git push origin $Tag
gh release create $Tag $exe --title "Relay $Tag" --notes $notes --latest

# Builds every plugin for x64 and ARM64 into plugins\dist and writes catalog-v2.json.
# Relay downloads both from the main branch, so commit them together.
$ErrorActionPreference = "Stop"
$root = $PSScriptRoot
$dist = Join-Path $root "dist"
$archs = @(
    @{ Key = "x64"; Target = "x86_64-pc-windows-msvc"; Dir = Join-Path $root "target-x64" },
    @{ Key = "arm64"; Target = "aarch64-pc-windows-msvc"; Dir = Join-Path $root "target-arm64" }
)
New-Item -ItemType Directory -Force $dist | Out-Null

$jobs = foreach ($a in $archs) {
    Start-Job -ArgumentList $root, $a.Target, $a.Dir -ScriptBlock {
        param($root, $target, $dir)
        Set-Location $root
        $out = & cargo build --release --target $target --target-dir $dir 2>&1
        [pscustomobject]@{ Target = $target; Code = $LASTEXITCODE; Out = ($out -join [Environment]::NewLine) }
    }
}
$results = $jobs | Wait-Job | Receive-Job
$jobs | Remove-Job -Force
foreach ($r in $results) {
    if ($r.Code -ne 0) { throw "$($r.Target) build failed:`n$($r.Out)" }
}

$plugins = foreach ($id in "screen_trigger", "floating_bar", "multi_spot", "humanize", "themes", "scheduler") {
    $source = Get-Content (Join-Path $root "$id\src\lib.rs") -Raw
    $toml = Get-Content (Join-Path $root "$id\Cargo.toml") -Raw
    $sdk = Get-Content (Join-Path $root "relay-plugin-sdk\src\lib.rs") -Raw
    $assets = [ordered]@{}
    foreach ($a in $archs) {
        $file = "relay_$id-$($a.Key).dll"
        $path = Join-Path $dist $file
        Copy-Item (Join-Path $a.Dir "$($a.Target)\release\relay_$id.dll") $path -Force
        $assets[$a.Key] = [ordered]@{
            url        = "https://raw.githubusercontent.com/SanderNL10/Relay/main/plugins/dist/$file"
            sha256     = (Get-FileHash $path -Algorithm SHA256).Hash.ToLower()
            size_bytes = (Get-Item $path).Length
        }
    }
    [ordered]@{
        id          = $id
        name        = [regex]::Match($source, '(?m)^\s+name: "([^"]+)"').Groups[1].Value
        version     = [regex]::Match($toml, '(?m)^version = "([^"]+)"').Groups[1].Value
        description = [regex]::Match($source, '(?m)^\s+description: "([^"]+)"').Groups[1].Value
        author      = "Relay"
        abi_version = [int][regex]::Match($sdk, 'RELAY_PLUGIN_ABI_VERSION: u32 = (\d+)').Groups[1].Value
        assets      = $assets
    }
}
$json = [ordered]@{ schema_version = 2; plugins = @($plugins) } | ConvertTo-Json -Depth 6
[IO.File]::WriteAllText((Join-Path $root "catalog-v2.json"), ($json -replace "`r`n", "`n") + "`n")
Write-Host "Built $(@($plugins).Count) plugins into $dist"

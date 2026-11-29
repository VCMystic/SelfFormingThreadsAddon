param(
    [string]$WasmTools = 'wasm-tools',
    [switch]$Offline
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

Push-Location $PSScriptRoot
try {
    $package = 'self-forming-threads'
    $manifestPath = "$package/plugin.json"
    $componentPath = "$package/$package.wasm"
    $manifest = Get-Content -Raw -LiteralPath $manifestPath | ConvertFrom-Json
    $cargoArgs = @('build', '--locked', '--release', '--target', 'wasm32-unknown-unknown')
    if ($Offline) { $cargoArgs += '--offline' }

    cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) { throw 'Cargo build failed.' }
    & $WasmTools component new 'target/wasm32-unknown-unknown/release/self_forming_threads.wasm' -o $componentPath
    if ($LASTEXITCODE -ne 0) { throw 'Component build failed.' }

    foreach ($fixture in 'stock', 'stack', 'patterned-stack', 'named-features') {
        solidcraft-cli run "$package/tests/fixtures/$fixture.json" --param-check strict --save "$package/tests/$fixture.sc" --quiet
        if ($LASTEXITCODE -ne 0) { throw "Test design build failed for $fixture." }
    }
    solidcraft-cli plugin test $package --require-cases
    if ($LASTEXITCODE -ne 0) { throw 'Plugin tests failed.' }

    New-Item -ItemType Directory -Path 'dist' -Force | Out-Null
    $archive = "dist/$package-$($manifest.version).zip"
    Compress-Archive -LiteralPath $manifestPath, $componentPath -DestinationPath $archive -Force
    solidcraft-cli plugin check $archive
    if ($LASTEXITCODE -ne 0) { throw 'Plugin archive check failed.' }
    Get-Item -LiteralPath $archive
} finally {
    Pop-Location
}

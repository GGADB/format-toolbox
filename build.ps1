$ErrorActionPreference = 'Stop'
$env:PATH = "$(Join-Path $HOME '.cargo\bin');$env:PATH"
if ($env:W64DEVKIT_BIN) {
    $env:PATH = "$env:W64DEVKIT_BIN;$env:PATH"
}
if (!$env:CARGO_TARGET_DIR) {
    $env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'rsf-build'
}
Set-Location $PSScriptRoot
cargo @args
exit $LASTEXITCODE

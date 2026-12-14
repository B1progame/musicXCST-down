# Builds the release exe. The target folder lives outside OneDrive to avoid sync locks.
$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA "MusicXCST-Rust\target"
Get-Process musicxcst -ErrorAction SilentlyContinue | Stop-Process -Force
cargo build --release
Write-Host "Built: $env:CARGO_TARGET_DIR\release\musicxcst.exe"

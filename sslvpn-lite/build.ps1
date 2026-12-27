#!/usr/bin/env pwsh
# Build SSL VPN Lite from source on Windows x64 with Rust's GNU target.
# Prerequisites: rustup with default host x86_64-pc-windows-gnu and MinGW GCC.
# W64DEVKIT_BIN may point to the folder containing gcc.exe; the bundled layout is auto-detected.
$root = $PSScriptRoot
if (-not $env:W64DEVKIT_BIN) {
    $candidate = Join-Path (Split-Path $root -Parent) 'tools\w64\w64devkit\bin'
    if (Test-Path (Join-Path $candidate 'gcc.exe')) { $env:W64DEVKIT_BIN = $candidate }
}
if ($env:W64DEVKIT_BIN) { $env:PATH = "$env:W64DEVKIT_BIN;$env:PATH" }
if (Test-Path "$env:USERPROFILE\.cargo\bin") { $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH" }
Push-Location $root
try { & cargo build --release --workspace; exit $LASTEXITCODE } finally { Pop-Location }

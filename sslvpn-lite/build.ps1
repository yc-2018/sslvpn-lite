#!/usr/bin/env pwsh
# Build SSL VPN Lite from source on Windows x64 (Rust + C toolchain).
# The only distributable file is dist/sslvpn-lite.exe: build.rs embeds the
# helper and wintun.dll into the GUI, so nothing needs to sit beside it.
$ErrorActionPreference = 'Continue'
$root = $PSScriptRoot
if (-not $env:W64DEVKIT_BIN) {
    $candidate = Join-Path (Split-Path $root -Parent) 'tools\w64\w64devkit\bin'
    if (Test-Path (Join-Path $candidate 'gcc.exe')) { $env:W64DEVKIT_BIN = $candidate }
}
if ($env:W64DEVKIT_BIN) { $env:PATH = "$env:W64DEVKIT_BIN;$env:PATH" }
if (Test-Path "$env:USERPROFILE\.cargo\bin") { $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH" }

Push-Location $root
try {
    & cargo build --release -p vpnconnect-helper --bin vpnconnect-helper
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $wintunDir = Join-Path $root 'target\wintun'
    New-Item -ItemType Directory -Force -Path $wintunDir | Out-Null
    if (-not (Test-Path (Join-Path $wintunDir 'wintun.dll'))) {
        $zip = Join-Path $env:TEMP 'wintun-0.14.1.zip'
        $dst = Join-Path $env:TEMP 'wintun-0.14.1'
        Invoke-WebRequest -Uri 'https://www.wintun.net/builds/wintun-0.14.1.zip' -OutFile $zip
        $hash = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLower()
        if ($hash -ne '07c256185d6ee3652e09fa55c0b673e2624b565e02c4b9091c79ca7d2f24ef51') {
            throw "Wintun zip SHA-256 mismatch: $hash"
        }
        Expand-Archive -Path $zip -DestinationPath $dst -Force
        Copy-Item (Join-Path $dst 'wintun/bin/amd64/wintun.dll') (Join-Path $wintunDir 'wintun.dll') -Force
        Copy-Item (Join-Path $dst 'wintun/LICENSE.txt') (Join-Path $root 'licenses\wintun-LICENSE.txt') -Force
    }

    $env:SSLVPN_LITE_HELPER_BIN = (Resolve-Path (Join-Path $root 'target\release\vpnconnect-helper.exe')).Path
    $env:SSLVPN_LITE_WINTUN_DLL = (Resolve-Path (Join-Path $wintunDir 'wintun.dll')).Path
    & cargo build --release -p sslvpn-lite-gui
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    $dist = Join-Path $root 'dist'
    if (Test-Path $dist) {
        Get-ChildItem -LiteralPath $dist -Force | Remove-Item -Recurse -Force
    } else {
        New-Item -ItemType Directory -Force -Path $dist | Out-Null
    }
    Copy-Item (Join-Path $root 'target\release\sslvpn-lite-gui.exe') (Join-Path $dist 'sslvpn-lite.exe') -Force
    Write-Host "Single-file output: $(Join-Path $dist 'sslvpn-lite.exe')"
} finally {
    Pop-Location
}

# SPDX-License-Identifier: GPL-3.0-or-later
$ErrorActionPreference = 'Stop'

function Invoke-Linux([string]$Command) {
    & orca-linux bash -lc $Command
    if ($LASTEXITCODE -ne 0) {
        throw "orca-linux command failed with exit code ${LASTEXITCODE}: $Command"
    }
}

Write-Host 'Faderry smoke checks (orca-linux):'
Invoke-Linux 'CARGO_TARGET_DIR=/root/faderry-target cargo fmt --all -- --check'
Invoke-Linux 'CARGO_TARGET_DIR=/root/faderry-target cargo build --release'
Invoke-Linux 'CARGO_TARGET_DIR=/root/faderry-target cargo run --release -p faderry-engine -- --list-devices'
Invoke-Linux 'CARGO_TARGET_DIR=/root/faderry-target cargo run --release -p faderry-engine -- --selftest-dsp'
Invoke-Linux 'CARGO_TARGET_DIR=/root/faderry-target cargo run --release -p faderry-engine -- --selftest-null'
Invoke-Linux 'find /workspace -type f -name test.wav -print -quit | xargs -r env CARGO_TARGET_DIR=/root/faderry-target cargo run --release -p faderry-engine -- --selftest-graph --out /tmp/faderry-out.wav --in'
Invoke-Linux 'corepack pnpm --config.minimum-release-age=0 --config.verify-deps-before-run=false --dir apps/web-ui build'
Write-Host 'Manual GUI smoke: run corepack pnpm --dir apps/desktop tauri dev on Windows.'

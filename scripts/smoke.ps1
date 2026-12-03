# SPDX-License-Identifier: GPL-3.0-or-later
$ErrorActionPreference = 'Stop'

function Invoke-Check([string]$Program, [string[]]$Arguments) {
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program failed ($LASTEXITCODE): $Arguments" }
}

Push-Location (Join-Path $PSScriptRoot '..')
try {
    Invoke-Check cargo @('fmt', '--all', '--', '--check')
    Invoke-Check cargo @('fmt', '--manifest-path', 'apps/desktop/src-tauri/Cargo.toml', '--', '--check')
    Invoke-Check cargo @('test', '--workspace', '--locked')
    Invoke-Check cargo @('test', '--manifest-path', 'apps/desktop/src-tauri/Cargo.toml', '--locked')
    Invoke-Check corepack @('pnpm', '--dir', 'apps/web-ui', 'test')
    Invoke-Check corepack @('pnpm', '--dir', 'apps/web-ui', 'build')
    Invoke-Check cargo @('run', '--locked', '-p', 'faderry-engine', '--', '--selftest-dsp')
    Invoke-Check cargo @('run', '--locked', '-p', 'faderry-engine', '--', '--selftest-null')
    Invoke-Check cargo @('run', '--locked', '-p', 'faderry-engine', '--', '--selftest-graph', '--in', 'tests/fixtures/test.wav', '--out', 'target/selftest-output.wav')
} finally {
    Pop-Location
}

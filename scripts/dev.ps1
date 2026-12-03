# SPDX-License-Identifier: GPL-3.0-or-later
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    & corepack pnpm --dir apps/desktop tauri dev
    if ($LASTEXITCODE -ne 0) { throw "Desktop development failed ($LASTEXITCODE)." }
} finally {
    Pop-Location
}

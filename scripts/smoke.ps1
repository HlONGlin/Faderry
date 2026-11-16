# SPDX-License-Identifier: GPL-3.0-or-later
# Manual smoke checklist; this intentionally does not install a test framework.
Write-Host 'Faderry smoke checklist:'
Write-Host '1. Build faderry-engine in the orca-linux container.'
Write-Host '2. Run --selftest-null and --selftest-dsp; inspect the reported values.'
Write-Host '3. Start the desktop UI, change a channel control, and check for errors.'

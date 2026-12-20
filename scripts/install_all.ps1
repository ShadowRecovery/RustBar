#Requires -Version 5.1
<#
.SYNOPSIS
    Registers or restores the unified Win-Lite suite (QuickSearch + Rust Start Menu, Rust Explorer,
    and Rust Taskbar) under bin\ (HKCU-only, zero admin, zero WSL changes).
#>
[CmdletBinding()]
param(
    [switch]$Restore,
    [switch]$SkipTaskbar
)

$ErrorActionPreference = 'Stop'
$SuiteDir = Split-Path -Parent $PSScriptRoot
$QsScript = Join-Path $SuiteDir 'quicksearch\scripts\integrate_windows.ps1'
$ReScript = Join-Path $SuiteDir 'rust-explorer\scripts\set_default_explorer.ps1'
$TbScript = Join-Path $SuiteDir 'rust-taskbar\scripts\integrate_taskbar.ps1'

if ($Restore) {
    if (Test-Path -LiteralPath $TbScript) { & $TbScript -Restore }
    & $QsScript -Restore
    & $ReScript -Restore
} else {
    & $QsScript
    & $ReScript
    if (-not $SkipTaskbar -and (Test-Path -LiteralPath $TbScript)) {
        & $TbScript
    }
}

#Requires -Version 5.1
[CmdletBinding()]
param(
    [switch]$Uninstall
)

$ErrorActionPreference = 'Stop'

$RunKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$ValueName = 'QuickSearch'
$SuiteDir = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$ExePath = Join-Path $SuiteDir 'bin\quicksearch.exe'

if ($Uninstall) {
    Remove-ItemProperty -Path $RunKey -Name $ValueName -ErrorAction SilentlyContinue
    Write-Host "Removed $ValueName from Windows startup."
    exit 0
}

if (-not (Test-Path -LiteralPath $ExePath)) {
    throw "Missing binary at $ExePath. Run scripts/build.sh first."
}

New-Item -Path $RunKey -Force | Out-Null
Set-ItemProperty -Path $RunKey -Name $ValueName -Value "`"$ExePath`""
Write-Host "Enabled $ValueName on login -> $ExePath"

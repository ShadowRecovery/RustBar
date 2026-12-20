#Requires -Version 5.1
<#
.SYNOPSIS
    Stops Windows Search from spawning Edge WebView2 (~340 MB RAM) and optionally disables WSearch indexing & Widgets.
    Fully reversible with -Restore.
#>
[CmdletBinding()]
param(
    [switch]$DisableWSearch,
    [switch]$Restore
)

$ErrorActionPreference = 'Stop'

$SearchKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Search'
$ExplorerPolicyKey = 'HKCU:\Software\Policies\Microsoft\Windows\Explorer'

if ($Restore) {
    Remove-ItemProperty -Path $ExplorerPolicyKey -Name 'DisableSearchBoxSuggestions' -ErrorAction SilentlyContinue
    Remove-ItemProperty -Path $SearchKey -Name 'IsDynamicSearchBoxEnabled' -ErrorAction SilentlyContinue

    if ($DisableWSearch) {
        $principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
        if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
            Start-Process powershell.exe -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"", '-DisableWSearch', '-Restore') -Verb RunAs -Wait
            exit 0
        }
        Set-Service -Name 'WSearch' -StartupType Automatic -ErrorAction SilentlyContinue
        Start-Service -Name 'WSearch' -ErrorAction SilentlyContinue
    }
    Write-Host "Restored Windows Search registry defaults. Sign out or restart Explorer to apply."
    exit 0
}

New-Item -Path $SearchKey -Force | Out-Null
New-Item -Path $ExplorerPolicyKey -Force | Out-Null

# Stops SearchHost.exe from loading Bing/Search Highlights WebView2 (msedgewebview2.exe)
Set-ItemProperty -Path $SearchKey -Name 'BingSearchEnabled' -Type DWord -Value 0
Set-ItemProperty -Path $SearchKey -Name 'CortanaConsent' -Type DWord -Value 0
Set-ItemProperty -Path $SearchKey -Name 'IsDynamicSearchBoxEnabled' -Type DWord -Value 0
Set-ItemProperty -Path $ExplorerPolicyKey -Name 'DisableSearchBoxSuggestions' -Type DWord -Value 1

# Restart SearchHost so it drops its existing msedgewebview2.exe child processes immediately
Get-Process -Name 'SearchHost' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Get-Process -Name 'WidgetService' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue

Write-Host "Disabled Windows Search WebView2 suggestions and recycled SearchHost.exe."

if ($DisableWSearch) {
    $principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
    if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        Start-Process powershell.exe -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"", '-DisableWSearch') -Verb RunAs -Wait
        exit 0
    }
    Stop-Service -Name 'WSearch' -Force -ErrorAction SilentlyContinue
    Set-Service -Name 'WSearch' -StartupType Disabled -ErrorAction SilentlyContinue
    Write-Host "Stopped and disabled Windows Search indexer service (WSearch)."
}

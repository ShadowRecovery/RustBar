#Requires -Version 5.1
<#
.SYNOPSIS
    Integrates QuickSearch + Rust Start Menu system-wide (HKCU only, zero WSL changes, zero admin):
      - Adds QuickSearch auto-start on login
      - Creates Start Menu shortcut with custom icon
      - Adds "Search with QuickSearch" right-click menu on folders & folder backgrounds
      - Sets SearchboxTaskbarMode=0 & DisableSearchBoxSuggestions=1
    Fully reversible with -Restore.
#>
[CmdletBinding()]
param(
    [switch]$Restore
)

$ErrorActionPreference = 'Stop'

$RootDir = Split-Path -Parent $PSScriptRoot
$SuiteDir = Split-Path -Parent $RootDir
$ExePath = Join-Path $SuiteDir 'bin\quicksearch.exe'
$BackupDir = Join-Path $SuiteDir 'backup'
$StartMenuLnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'QuickSearch.lnk'

$RunKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$SearchKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Search'
$AdvKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced'
$ExplorerPolicyKey = 'HKCU:\Software\Policies\Microsoft\Windows\Explorer'
$DirShellKey = 'HKCU:\Software\Classes\Directory\shell\QuickSearch'
$BgShellKey = 'HKCU:\Software\Classes\Directory\Background\shell\QuickSearch'
$StartupLnk = Join-Path ([Environment]::GetFolderPath('Startup')) 'QuickSearch.lnk'
$TaskName = 'QuickSearchAutoStart'

if ($Restore) {
    Remove-ItemProperty -Path $RunKey -Name 'QuickSearch' -ErrorAction SilentlyContinue
    Remove-Item -Path $DirShellKey -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -Path $BgShellKey -Recurse -Force -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath $StartMenuLnk) {
        Remove-Item -LiteralPath $StartMenuLnk -Force -ErrorAction SilentlyContinue
    }
    if (Test-Path -LiteralPath $StartupLnk) {
        Remove-Item -LiteralPath $StartupLnk -Force -ErrorAction SilentlyContinue
    }
    try {
        Unregister-ScheduledTask -TaskName $TaskName -Confirm:$false -ErrorAction SilentlyContinue
    } catch {}

    Remove-ItemProperty -Path $ExplorerPolicyKey -Name 'DisableSearchBoxSuggestions' -ErrorAction SilentlyContinue
    Remove-ItemProperty -Path $SearchKey -Name 'IsDynamicSearchBoxEnabled' -ErrorAction SilentlyContinue
    Remove-ItemProperty -Path $SearchKey -Name 'SearchboxTaskbarMode' -ErrorAction SilentlyContinue
    Remove-ItemProperty -Path $SearchKey -Name 'SearchboxTaskbarModeCache' -ErrorAction SilentlyContinue

    $searchBak = Join-Path $BackupDir 'hkcu_search.reg'
    if (Test-Path -LiteralPath $searchBak) {
        & reg.exe import $searchBak | Out-Null
    }
    Write-Host "Restored Windows Search defaults and removed QuickSearch integration."
    exit 0
}

if (-not (Test-Path -LiteralPath $ExePath)) {
    throw "Missing binary: $ExePath. Run scripts/build.sh first."
}

New-Item -ItemType Directory -Path $BackupDir -Force | Out-Null
$searchBakOut = Join-Path $BackupDir 'hkcu_search.reg'
if ((-not (Test-Path -LiteralPath $searchBakOut)) -and (Test-Path $SearchKey)) {
    & reg.exe export 'HKCU\Software\Microsoft\Windows\CurrentVersion\Search' $searchBakOut /y 2>$null | Out-Null
}

# 1. Auto-start on login (HKCU Run + Startup folder shortcut + best-effort per-user Scheduled Task)
New-Item -Path $RunKey -Force | Out-Null
Set-ItemProperty -Path $RunKey -Name 'QuickSearch' -Value "`"$ExePath`""

# 2. Start Menu & Startup Folder shortcuts with embedded custom icon
$wsh = New-Object -ComObject WScript.Shell
foreach ($lnkPath in @($StartMenuLnk, $StartupLnk)) {
    $sc = $wsh.CreateShortcut($lnkPath)
    $sc.TargetPath = $ExePath
    $sc.WorkingDirectory = Split-Path -Parent $ExePath
    $sc.Description = 'QuickSearch & Rust Start Menu'
    $sc.IconLocation = "$ExePath,0"
    $sc.Save()
}

try {
    $action = New-ScheduledTaskAction -Execute $ExePath -WorkingDirectory (Split-Path -Parent $ExePath)
    $trigger = New-ScheduledTaskTrigger -AtLogOn -User "$env:USERDOMAIN\$env:USERNAME"
    $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1)
    $principal = New-ScheduledTaskPrincipal -UserId "$env:USERDOMAIN\$env:USERNAME" -LogonType Interactive -RunLevel Limited
    Register-ScheduledTask -TaskName $TaskName -Action $action -Trigger $trigger -Settings $settings -Principal $principal -Force -ErrorAction Stop | Out-Null
} catch {}

# 3. Folder & Folder Background right-click context menu ("Search with QuickSearch")
foreach ($k in @($DirShellKey, $BgShellKey)) {
    New-Item -Path "$k\command" -Force | Out-Null
    Set-ItemProperty -Path $k -Name '(Default)' -Value 'Search with QuickSearch'
    Set-ItemProperty -Path $k -Name 'Icon' -Value "`"$ExePath`",0"
    Set-ItemProperty -Path "$k\command" -Name '(Default)' -Value "`"$ExePath`" --dir `"%V`""
}

# 4. Suppress Windows Search WebView2 suggestions, Widgets, & hide taskbar search box
if (-not (Test-Path $SearchKey)) { New-Item -Path $SearchKey -Force | Out-Null }
if (-not (Test-Path $AdvKey)) { New-Item -Path $AdvKey -Force | Out-Null }
if (-not (Test-Path $ExplorerPolicyKey)) { New-Item -Path $ExplorerPolicyKey -Force | Out-Null }
Set-ItemProperty -Path $SearchKey -Name 'BingSearchEnabled' -Type DWord -Value 0
Set-ItemProperty -Path $SearchKey -Name 'CortanaConsent' -Type DWord -Value 0
Set-ItemProperty -Path $SearchKey -Name 'IsDynamicSearchBoxEnabled' -Type DWord -Value 0
Set-ItemProperty -Path $SearchKey -Name 'SearchboxTaskbarMode' -Type DWord -Value 0
Set-ItemProperty -Path $SearchKey -Name 'SearchboxTaskbarModeCache' -Type DWord -Value 0
Set-ItemProperty -Path $AdvKey -Name 'TaskbarDa' -Type DWord -Value 0 -ErrorAction SilentlyContinue
Set-ItemProperty -Path $ExplorerPolicyKey -Name 'DisableSearchBoxSuggestions' -Type DWord -Value 1 -ErrorAction SilentlyContinue

Write-Host "QuickSearch integrated cleanly (HKCU-only, backup saved to $BackupDir)."

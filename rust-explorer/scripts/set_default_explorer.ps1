#Requires -Version 5.1
<#
.SYNOPSIS
    Sets Rust Explorer as the default folder & drive handler under HKCU (scoped strictly to
    Directory and Drive — never Folder, preserving Control Panel and virtual shell folders)
    and creates a Start Menu shortcut ("Rust Explorer") so you can pin it to the Taskbar.
    Fully reversible with -Restore.
#>
[CmdletBinding()]
param(
    [switch]$Restore
)

$ErrorActionPreference = 'Stop'

$RootDir = Split-Path -Parent $PSScriptRoot
$SuiteDir = Split-Path -Parent $RootDir
$ExePath = Join-Path $SuiteDir 'bin\rust-explorer.exe'
$BackupDir = Join-Path $SuiteDir 'backup'
$StartMenuLnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'Rust Explorer.lnk'

function Notify-ShellChange {
    Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class RustExplorerShellNotify {
    [DllImport("shell32.dll")]
    public static extern void SHChangeNotify(uint wEventId, uint uFlags, IntPtr dwItem1, IntPtr dwItem2);
}
"@ -ErrorAction SilentlyContinue
    [RustExplorerShellNotify]::SHChangeNotify(0x08000000, 0x0000, [IntPtr]::Zero, [IntPtr]::Zero)
}

function Test-RegFilePoisoned {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path)) { return $false }
    $raw = Get-Content -LiteralPath $Path -Raw -ErrorAction SilentlyContinue
    if ([string]::IsNullOrEmpty($raw)) { return $false }
    if ($raw -match '(?i)rust-explorer') { return $true }

    $inFolderOpen = $false
    foreach ($line in ($raw -split "`r?`n")) {
        $trimmed = $line.Trim()
        if ($trimmed -match '^\[.*\]$') {
            $inFolderOpen = $trimmed -match '(?i)\\classes\\folder\\shell\\open'
            continue
        }
        if ($inFolderOpen) {
            $compact = ($trimmed -replace '\s+', '').ToLowerInvariant()
            if ($compact -eq '"delegateexecute"=""') { return $true }
        }
    }
    return $false
}

function Remove-EmptyRegistryKey {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path)) { return }
    $key = Get-Item -LiteralPath $Path -ErrorAction SilentlyContinue
    if ($null -eq $key) { return }
    if ($key.SubKeyCount -eq 0 -and $key.ValueCount -eq 0) {
        Remove-Item -LiteralPath $Path -Force -ErrorAction SilentlyContinue
    }
}

function Remove-LegacyFolderHijack {
    $cmdKey = 'HKCU:\Software\Classes\Folder\shell\open\command'
    if (Test-Path -LiteralPath $cmdKey) {
        $props = Get-ItemProperty -LiteralPath $cmdKey -ErrorAction SilentlyContinue
        $defVal = $props.'(default)'
        $delegate = $props.DelegateExecute
        $isWinLite = ($null -ne $defVal) -and ($defVal -match '(?i)rust-explorer')
        $isEmptyDelegateBroken = ($null -ne $delegate) -and ($delegate -eq '') -and ([string]::IsNullOrWhiteSpace($defVal))
        if ($isWinLite -or $isEmptyDelegateBroken) {
            Remove-Item -Path 'HKCU:\Software\Classes\Folder\shell\open' -Recurse -Force -ErrorAction SilentlyContinue
            Remove-EmptyRegistryKey 'HKCU:\Software\Classes\Folder\shell'
            Remove-EmptyRegistryKey 'HKCU:\Software\Classes\Folder'
        }
    }
}

function Backup-CleanHkcuKey {
    param([string]$RegKey, [string]$DestFile)
    if (Test-Path -LiteralPath $DestFile) {
        if (Test-RegFilePoisoned $DestFile) {
            Remove-Item -LiteralPath $DestFile -Force -ErrorAction SilentlyContinue
        } else {
            return
        }
    }
    if (-not (Test-Path -LiteralPath "HKCU:\$($RegKey -replace '^HKCU\\','')")) {
        return
    }
    $tmp = "$DestFile.tmp"
    Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
    & reg.exe export $RegKey $tmp /y 2>$null | Out-Null
    if ((Test-Path -LiteralPath $tmp)) {
        if (Test-RegFilePoisoned $tmp) {
            Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
        } else {
            Move-Item -LiteralPath $tmp -Destination $DestFile -Force
        }
    }
}

function Remove-DefaultVerbIfOpen {
    param([string]$ShellKey)
    if (-not (Test-Path -LiteralPath $ShellKey)) { return }
    $props = Get-ItemProperty -LiteralPath $ShellKey -ErrorAction SilentlyContinue
    if ($null -ne $props -and $props.'(default)' -ieq 'open') {
        $regPath = $ShellKey -replace '^HKCU:\\', 'HKCU\'
        & reg.exe delete $regPath /ve /f 2>$null | Out-Null
    }
}

if ($Restore) {
    Remove-LegacyFolderHijack
    Remove-Item -Path 'HKCU:\Software\Classes\Directory\shell\open' -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item -Path 'HKCU:\Software\Classes\Drive\shell\open' -Recurse -Force -ErrorAction SilentlyContinue
    Remove-DefaultVerbIfOpen 'HKCU:\Software\Classes\Directory\shell'
    Remove-DefaultVerbIfOpen 'HKCU:\Software\Classes\Drive\shell'
    Remove-EmptyRegistryKey 'HKCU:\Software\Classes\Drive\shell'
    Remove-EmptyRegistryKey 'HKCU:\Software\Classes\Drive'
    if (Test-Path -LiteralPath $StartMenuLnk) {
        Remove-Item -LiteralPath $StartMenuLnk -Force -ErrorAction SilentlyContinue
    }
    foreach ($f in @('hkcu_directory.reg', 'hkcu_drive.reg')) {
        $bak = Join-Path $BackupDir $f
        if ((Test-Path -LiteralPath $bak) -and (-not (Test-RegFilePoisoned $bak))) {
            & reg.exe import $bak | Out-Null
        }
    }
    # Safety belt: ensure no legacy hijack survives backup restore
    Remove-LegacyFolderHijack
    Notify-ShellChange
    Write-Host "Restored default Windows File Explorer folder and drive associations."
    exit 0
}

if (-not (Test-Path -LiteralPath $ExePath)) {
    throw "Missing binary: $ExePath. Run scripts/build.sh first."
}

Remove-LegacyFolderHijack

New-Item -ItemType Directory -Path $BackupDir -Force | Out-Null
$bakFolder = Join-Path $BackupDir 'hkcu_folder.reg'
if (Test-RegFilePoisoned $bakFolder) {
    Remove-Item -LiteralPath $bakFolder -Force -ErrorAction SilentlyContinue
}
Backup-CleanHkcuKey 'HKCU\Software\Classes\Directory' (Join-Path $BackupDir 'hkcu_directory.reg')
Backup-CleanHkcuKey 'HKCU\Software\Classes\Drive' (Join-Path $BackupDir 'hkcu_drive.reg')

$cmdVal = "`"$ExePath`" `"%1`""
foreach ($pair in @(
    @{ Shell = 'HKCU:\Software\Classes\Directory\shell'; Cmd = 'HKCU:\Software\Classes\Directory\shell\open\command' },
    @{ Shell = 'HKCU:\Software\Classes\Drive\shell';     Cmd = 'HKCU:\Software\Classes\Drive\shell\open\command' }
)) {
    New-Item -Path $pair.Shell -Force | Out-Null
    Set-ItemProperty -Path $pair.Shell -Name '(Default)' -Value 'open'
    New-Item -Path $pair.Cmd -Force | Out-Null
    Set-ItemProperty -Path $pair.Cmd -Name '(Default)' -Value $cmdVal
    Remove-ItemProperty -Path $pair.Cmd -Name 'DelegateExecute' -ErrorAction SilentlyContinue
}

$wsh = New-Object -ComObject WScript.Shell
$sc = $wsh.CreateShortcut($StartMenuLnk)
$sc.TargetPath = $ExePath
$sc.WorkingDirectory = Split-Path -Parent $ExePath
$sc.Description = 'Rust Explorer - Lightweight Windows 10/11 File Explorer'
$sc.IconLocation = "$ExePath,0"
$sc.Save()

Notify-ShellChange
Write-Host "Registered Rust Explorer as HKCU Directory/Drive handler (Control Panel preserved) and created Start Menu shortcut."
Write-Host "Pin 'Rust Explorer' to your Taskbar or run: Start-Process '$ExePath'"

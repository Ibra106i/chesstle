#requires -Version 5.1
<#
.SYNOPSIS
    Clean-VM test helper for the Chesstle Windows installer.

.DESCRIPTION
    Automates the filesystem/registry checks around a clean Windows 10/11 VM
    run of docs/CLEAN_VM_TEST.md:

      1. preflight (Windows version, existing install/data checks)
      2. silent per-user install and verification of files/shortcuts/registry
      3. launch and pause for the manual UI checklist (welcome, guest profile,
         full bot game, review, piece set, sound)
      4. persistence check (close, verify database, reopen)
      5. interactive uninstall -> choose the default "No" and verify data kept
      6. reinstall, interactive uninstall -> choose "Yes" and verify data gone

    The script never deletes user data on its own; deletion happens only when
    the tester chooses Yes in the installer's own uninstaller prompt. Run only
    in a disposable test VM.

.PARAMETER InstallerPath
    Path to Chesstle-<version>-windows-x86-64-setup.exe.

.PARAMETER PortableZipPath
    Optional path to the portable ZIP; if given, the script extracts it to a
    temp folder, launches it, and asks the tester to confirm it starts.

.PARAMETER SkipManualPauses
    Do not wait for Enter at manual checkpoints (filesystem checks still run;
    uninstall prompts still need the tester unless /S is used, so this is only
    useful for scripted smoke runs of install/launch steps).
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$InstallerPath,

    [string]$PortableZipPath = "",

    [switch]$SkipManualPauses
)

$ErrorActionPreference = "Stop"

$InstallDir = Join-Path $env:LOCALAPPDATA "Programs\Chesstle"
$ExePath = Join-Path $InstallDir "chess-trainer.exe"
$Uninstaller = Join-Path $InstallDir "Uninstall.exe"
$DataDir = Join-Path $env:APPDATA "chesstrainer\ChessTrainer"
$DbPath = Join-Path $DataDir "data\chess-trainer.sqlite"
$StartMenuLnk = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\Chesstle.lnk"
$DesktopLnk = Join-Path ([Environment]::GetFolderPath("Desktop")) "Chesstle.lnk"
$UninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Chesstle"
$AppKey = "HKCU:\Software\Chesstle"

$script:Failures = 0

function Write-Section([string]$title) {
    Write-Host ""
    Write-Host ("=" * 72)
    Write-Host "  $title"
    Write-Host ("=" * 72)
}

function Write-Result([bool]$ok, [string]$message) {
    if ($ok) {
        Write-Host "[PASS] $message" -ForegroundColor Green
    } else {
        Write-Host "[FAIL] $message" -ForegroundColor Red
        $script:Failures++
    }
}

function Pause-Manual([string]$message) {
    if ($SkipManualPauses) {
        Write-Host "[SKIP PAUSE] $message"
        return
    }
    Write-Host ""
    Write-Host "[MANUAL] $message" -ForegroundColor Yellow
    Read-Host "Complete the manual checks, then press Enter to continue" | Out-Null
}

function Get-ChesstleProcess {
    Get-Process -Name "chess-trainer" -ErrorAction SilentlyContinue
}

function Close-Chesstle {
    $procs = @(Get-ChesstleProcess)
    if ($procs.Count -gt 0) {
        $procs | ForEach-Object {
            try { $_.CloseMainWindow() | Out-Null } catch {}
        }
        Start-Sleep -Seconds 2
        $left = @(Get-ChesstleProcess)
        if ($left.Count -gt 0) {
            $left | Stop-Process -Force -ErrorAction SilentlyContinue
            Start-Sleep -Seconds 1
        }
    }
}

function Assert-ChesstleClosed {
    $procs = @(Get-ChesstleProcess)
    if ($procs.Count -gt 0) {
        throw "Chesstle is already running. Close it before starting the test."
    }
}

function Invoke-UninstallInteractive([string]$instruction) {
    if (-not (Test-Path $Uninstaller)) {
        throw "Uninstaller not found at $Uninstaller"
    }
    Write-Host ""
    Write-Host $instruction -ForegroundColor Yellow
    Write-Host "The uninstaller window will open. Click through it and answer its user-data prompt as instructed."
    Start-Process -FilePath $Uninstaller -Wait
    Start-Sleep -Seconds 2
}

# ---------------------------------------------------------------------------
Write-Section "1. Preflight"
# ---------------------------------------------------------------------------

if (-not (Test-Path -LiteralPath $InstallerPath)) {
    throw "Installer not found: $InstallerPath"
}
$InstallerPath = (Resolve-Path -LiteralPath $InstallerPath).Path
$os = Get-CimInstance Win32_OperatingSystem
Write-Host "OS: $($os.Caption) $($os.Version) ($($os.OSArchitecture))"
Write-Host "User: $env:USERNAME (local admin: $(([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)))"
Write-Host "Installer: $InstallerPath"

Assert-ChesstleClosed
Write-Result (-not (Test-Path $InstallDir)) "No previous install at $InstallDir"
Write-Result (-not (Test-Path $DataDir)) "No previous user data at $DataDir (clean-VM expectation)"
Write-Result (-not (Test-Path $UninstallKey)) "No previous uninstall registry entry"
$sig = Get-AuthenticodeSignature -FilePath $InstallerPath
Write-Host "Installer signature status: $($sig.Status) (unsigned is expected unless signing is configured)"
Pause-Manual "Confirm VM snapshot is in place and test user is a standard user."

# ---------------------------------------------------------------------------
Write-Section "2. Install (silent per-user install)"
# ---------------------------------------------------------------------------

$installProc = Start-Process -FilePath $InstallerPath -ArgumentList "/S" -PassThru -Wait
Write-Result ($installProc.ExitCode -eq 0) "Installer exited with code $($installProc.ExitCode)"
Start-Sleep -Seconds 2

Write-Result (Test-Path $ExePath) "Executable installed at $ExePath"
Write-Result (Test-Path (Join-Path $InstallDir "assets\engine\windows-x86-64\stockfish-avx2.exe")) "Bundled Stockfish AVX2 variant present"
Write-Result (Test-Path (Join-Path $InstallDir "assets\engine\windows-x86-64\stockfish-sse41-popcnt.exe")) "Bundled Stockfish SSE4.1 variant present"
Write-Result (Test-Path (Join-Path $InstallDir "assets\engine\windows-x86-64\stockfish-x86-64.exe")) "Bundled Stockfish generic variant present"
Write-Result (Test-Path (Join-Path $InstallDir "assets\engine\windows-x86-64\Copying.txt")) "Stockfish licence present"
Write-Result (Test-Path $StartMenuLnk) "Start Menu shortcut exists"
Write-Result (-not (Test-Path $DesktopLnk)) "Desktop shortcut was not created by default"
Write-Result (Test-Path $Uninstaller) "Uninstaller exists"
if (Test-Path $UninstallKey) {
    $displayName = (Get-ItemProperty $UninstallKey).DisplayName
    Write-Result ($displayName -match "Chesstle" -and $displayName -match "Beta") "Apps & Features shows '$displayName'"
} else {
    Write-Result $false "Uninstall registry entry missing"
}
if (Test-Path $ExePath) {
    $ver = (Get-Item $ExePath).VersionInfo
    Write-Host "File version: $($ver.FileVersion) | Product: $($ver.ProductName) $($ver.ProductVersion) | Publisher: $($ver.CompanyName)"
}

# ---------------------------------------------------------------------------
Write-Section "3. First launch and manual UI checks"
# ---------------------------------------------------------------------------

Pause-Manual @"
Launch Chesstle from the Start Menu (or the installer finish page) and complete
docs/CLEAN_VM_TEST.md sections 2-4:
  - welcome screen and configured links; guest profile
  - play a FULL bot game to completion
  - review the game
  - change the piece set
  - verify sound (or silent without errors)
Then close Chesstle completely.
"@

Write-Result (Test-Path $DbPath) "Database created at $DbPath"
if (Test-Path $DbPath) {
    $size = (Get-Item $DbPath).Length
    Write-Result ($size -gt 1024) "Database is non-trivial ($size bytes)"
}

# ---------------------------------------------------------------------------
Write-Section "4. Reopen persistence"
# ---------------------------------------------------------------------------

Pause-Manual @"
Reopen Chesstle and confirm the guest profile, the finished game, its review and
the changed piece set are still there. Close Chesstle completely again.
"@
Close-Chesstle
Write-Result ($true) "Persistence checked manually"

# ---------------------------------------------------------------------------
Write-Section "5. Uninstall - keep user data (default)"
# ---------------------------------------------------------------------------

Invoke-UninstallInteractive "In the uninstaller prompt, do NOT change the default: choose No (keep user data) / press Enter."
Write-Result (-not (Test-Path $InstallDir)) "Install directory removed"
Write-Result (-not (Test-Path $StartMenuLnk)) "Start Menu shortcut removed"
Write-Result (-not (Test-Path $DesktopLnk)) "Desktop shortcut absent"
Write-Result (-not (Test-Path $UninstallKey)) "Uninstall registry entry removed"
Write-Result (Test-Path $DataDir) "User data kept at $DataDir (expected with default No)"
Write-Result (Test-Path $DbPath) "Database kept at $DbPath"

# ---------------------------------------------------------------------------
Write-Section "6. Reinstall, then uninstall - delete user data (Yes)"
# ---------------------------------------------------------------------------

Write-Host "Reinstalling to test the Yes branch..."
Start-Process -FilePath $InstallerPath -ArgumentList "/S" -Wait
Start-Sleep -Seconds 2
Write-Result (Test-Path $ExePath) "Reinstalled executable exists"
Write-Result (Test-Path $DbPath) "Existing data still present before second uninstall"

Invoke-UninstallInteractive "In the uninstaller prompt, explicitly choose Yes (delete user data)."
Write-Result (-not (Test-Path $InstallDir)) "Install directory removed after delete-uninstall"
Write-Result (-not (Test-Path $DataDir)) "User data directory removed after choosing Yes"
Write-Result (-not (Test-Path $AppKey)) "HKCU Chesstle settings key removed"

# ---------------------------------------------------------------------------
Write-Section "7. Optional portable ZIP"
# ---------------------------------------------------------------------------

if ($PortableZipPath) {
    if (-not (Test-Path -LiteralPath $PortableZipPath)) {
        Write-Result $false "Portable ZIP not found: $PortableZipPath"
    } else {
        $extract = Join-Path $env:TEMP ("chesstle-portable-" + [guid]::NewGuid().ToString("N"))
        Expand-Archive -LiteralPath $PortableZipPath -DestinationPath $extract -Force
        $portableExe = Get-ChildItem -Path $extract -Recurse -Filter "chess-trainer.exe" | Select-Object -First 1
        if ($portableExe) {
            Start-Process -FilePath $portableExe.FullName
            Start-Sleep -Seconds 4
            $running = @(Get-ChesstleProcess)
            Write-Result ($running.Count -gt 0) "Portable executable started from $($portableExe.DirectoryName)"
        } else {
            Write-Result $false "chess-trainer.exe not found inside portable ZIP"
        }
        Pause-Manual "In the running portable app, confirm the welcome screen and assets load, then close it."
        Close-Chesstle
        Remove-Item -Recurse -Force -LiteralPath $extract -ErrorAction SilentlyContinue
    }
} else {
    Write-Host "No -PortableZipPath supplied; test the portable ZIP manually (docs/CLEAN_VM_TEST.md section 8)."
}

# ---------------------------------------------------------------------------
Write-Section "Summary"
# ---------------------------------------------------------------------------

if ($script:Failures -eq 0) {
    Write-Host "All automated checks passed. Remember to record Windows version, results and any notes in the release notes." -ForegroundColor Green
    exit 0
} else {
    Write-Host "$($script:Failures) automated check(s) failed. Review the [FAIL] lines and record details in the release notes." -ForegroundColor Red
    exit 1
}

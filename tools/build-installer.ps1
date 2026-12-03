# AI ToolPlus Build & Package Script
# Builds release binary and creates Inno Setup installer (use -Nsis for legacy NSIS).

param (
    [switch]$SkipBuild = $false,
    [switch]$Inno = $false,
    [switch]$Nsis = $false
)

$ErrorActionPreference = "Stop"

$RootDir = Split-Path -Parent $PSScriptRoot
Set-Location $RootDir

Write-Host "=========================================" -ForegroundColor Cyan
Write-Host "   AI ToolPlus Windows Packaging Tool   " -ForegroundColor Cyan
Write-Host "=========================================" -ForegroundColor Cyan

# 1. Build release binary if not skipped
if (-not $SkipBuild) {
    Write-Host "`n[1/2] Building release binary with cargo..." -ForegroundColor Yellow
    cargo build --release
    if ($LASTEXITCODE -ne 0) {
        Write-Error "Cargo build failed!"
        exit $LASTEXITCODE
    }
} else {
    Write-Host "`n[1/2] Skipping cargo build as requested..." -ForegroundColor Gray
}

$ExePath = Join-Path $RootDir "target\release\aitoolplus.exe"
if (-not (Test-Path $ExePath)) {
    Write-Error "Binary not found at $ExePath"
    exit 1
}

$DistDir = Join-Path $RootDir "target\dist"
if (-not (Test-Path $DistDir)) {
    New-Item -ItemType Directory -Path $DistDir | Out-Null
}

# 2. Build Installer
if (-not $Nsis -or $Inno) {
    Write-Host "`n[2/2] Creating Inno Setup Installer..." -ForegroundColor Yellow
    $isccCandidates = @(
        (Get-Command iscc.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -ErrorAction SilentlyContinue),
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
        "$env:LOCALAPPDATA\Programs\Inno Setup 7\ISCC.exe",
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "${env:ProgramFiles}\Inno Setup 6\ISCC.exe",
        "${env:ProgramFiles(x86)}\Inno Setup 7\ISCC.exe",
        "${env:ProgramFiles}\Inno Setup 7\ISCC.exe"
    )

    $Iscc = $null
    foreach ($path in $isccCandidates) {
        if ($path -and (Test-Path $path)) {
            $Iscc = $path
            break
        }
    }

    if (-not $Iscc) {
        Write-Error "Inno Setup compiler (ISCC.exe) not found!"
        exit 1
    }

    Write-Host "Using Inno Setup compiler: $Iscc" -ForegroundColor Cyan
    $IssFile = Join-Path $RootDir "tools\installer.iss"
    & $Iscc $IssFile
    if ($LASTEXITCODE -eq 0) {
        $SetupExe = Join-Path $DistDir "aitoolplus-windows-x64-setup.exe"
        $ExeSizeMB = [math]::Round((Get-Item $SetupExe).Length / 1MB, 2)
        Write-Host "Inno Setup Installer created: $SetupExe ($ExeSizeMB MB)" -ForegroundColor Green
    } else {
        Write-Error "ISCC failed with exit code $LASTEXITCODE"
        exit $LASTEXITCODE
    }
} else {
    Write-Host "`n[2/2] Creating NSIS Setup Installer..." -ForegroundColor Yellow
    $Makensis = Get-Command makensis.exe -ErrorAction SilentlyContinue
    if (-not $Makensis) {
        $ScoopMakensis = "$env:USERPROFILE\scoop\shims\makensis.exe"
        if (Test-Path $ScoopMakensis) {
            $Makensis = $ScoopMakensis
        } else {
            $ProgramFilesMakensis = "${env:ProgramFiles(x86)}\NSIS\makensis.exe"
            if (Test-Path $ProgramFilesMakensis) {
                $Makensis = $ProgramFilesMakensis
            }
        }
    }

    if (-not $Makensis) {
        Write-Error "makensis.exe not found! Please install NSIS (e.g. via 'scoop install nsis')."
        exit 1
    }

    Write-Host "Using NSIS compiler: $Makensis" -ForegroundColor Cyan
    $NsiFile = Join-Path $RootDir "tools\installer.nsi"
    & $Makensis /INPUTCHARSET UTF8 $NsiFile
    if ($LASTEXITCODE -eq 0) {
        $SetupExe = Join-Path $DistDir "aitoolplus-windows-x64-setup.exe"
        $ExeSizeMB = [math]::Round((Get-Item $SetupExe).Length / 1MB, 2)
        Write-Host "NSIS Setup Installer created: $SetupExe ($ExeSizeMB MB)" -ForegroundColor Green
    } else {
        Write-Error "makensis failed with exit code $LASTEXITCODE"
        exit $LASTEXITCODE
    }
}

Write-Host "`nAll packaging tasks completed successfully!" -ForegroundColor Cyan

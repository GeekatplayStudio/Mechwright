# Mechwright Studio installer for Windows, started by install.bat.
#
# Most people do not need this file: download Mechwright-Setup.exe from
# https://github.com/GeekatplayStudio/Mechwright/releases/latest and
# double-click it.
#
# This script fetches that same setup program and runs it. When there is no
# release to fetch, or with -Build, it builds the program from this folder
# instead: then it also installs Rust and the Microsoft C++ build tools.
#
# Options:
#     -Build          build from this folder, do not fetch the ready program
#     -NoShortcut     with -Build: no Start menu and desktop shortcuts
#     -Uninstall      remove the program and its shortcuts

param(
    [switch]$Build,
    [switch]$NoShortcut,
    [switch]$Uninstall
)

$ErrorActionPreference = 'Stop'
# Windows PowerShell shows its progress bar at the cost of a slow download.
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

$source = Split-Path -Parent $MyInvocation.MyCommand.Path
$target = Join-Path $env:LOCALAPPDATA 'Programs\Mechwright'
$startMenu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Mechwright Studio.lnk'
$desktop = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Mechwright Studio.lnk'
$setupUrl = 'https://github.com/GeekatplayStudio/Mechwright/releases/latest/download/Mechwright-Setup.exe'

function Write-Step($text) { Write-Host "`n==> $text" -ForegroundColor Yellow }
function Test-Command($name) { [bool](Get-Command $name -ErrorAction SilentlyContinue) }

# A sentence is of more use here than a PowerShell error report.
trap {
    Write-Host "`nIt did not work: $($_.Exception.Message)" -ForegroundColor Red
    Write-Host 'Help: https://github.com/GeekatplayStudio/Mechwright/issues'
    exit 1
}

if ($Uninstall) {
    Write-Step 'Removing Mechwright Studio'
    $own = Join-Path $target 'unins000.exe'
    if (Test-Path $own) { Start-Process $own -ArgumentList '/SILENT' -Wait }
    foreach ($item in @($target, $startMenu, $desktop)) {
        if (Test-Path $item) { Remove-Item $item -Recurse -Force; Write-Host "removed $item" }
    }
    Write-Host "`nYour projects and settings were not touched."
    Write-Host "Settings are in $env:APPDATA\Geekatplay\Mechwright if you want to remove them too."
    exit 0
}

# ---- The ready program ------------------------------------------------------
if (-not $Build) {
    Write-Step 'Getting Mechwright Studio'
    $setup = Join-Path $env:TEMP 'Mechwright-Setup.exe'
    $have = $false
    try {
        Invoke-WebRequest $setupUrl -OutFile $setup -UseBasicParsing
        $have = $true
    } catch {
        Write-Host 'There is no ready program to fetch right now. It will be built on this computer instead,'
        Write-Host 'which takes a while. You can leave it alone until it says Done.'
    }
    if ($have) {
        Write-Step 'Installing'
        $run = Start-Process $setup -ArgumentList '/SILENT' -Wait -PassThru
        Remove-Item $setup -Force -ErrorAction SilentlyContinue
        if ($run.ExitCode -ne 0) { throw "the setup program stopped (code $($run.ExitCode)). Close Mechwright Studio if it is running, then try again." }
        Write-Step 'Done'
        Write-Host 'Mechwright Studio is on your desktop and in the Start menu.'
        exit 0
    }
}

if (-not (Test-Path (Join-Path $source 'Cargo.toml'))) {
    throw "the program can only be built in the Mechwright project folder, and $source is not that folder."
}

# ---- 1. Rust --------------------------------------------------------------
Write-Step 'Step 1 of 4: Rust, the compiler'
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if (-not (Test-Command cargo) -and (Test-Path (Join-Path $cargoBin 'cargo.exe'))) {
    $env:Path = "$cargoBin;$env:Path"
}
if (Test-Command cargo) {
    Write-Host "found: $(cargo --version)"
} else {
    if (-not (Test-Command winget)) {
        throw 'Rust is missing and winget is not available to install it. Install Rust from https://rustup.rs and start this again.'
    }
    Write-Host 'Installing Rust with winget...'
    winget install --id Rustlang.Rustup -e --accept-source-agreements --accept-package-agreements
    $env:Path = "$cargoBin;$env:Path"
    if (-not (Test-Command cargo)) {
        throw 'Rust was installed but this window does not know it yet. Close it and start install.bat again.'
    }
}

# ---- 2. Microsoft C++ build tools (the linker Rust needs on Windows) -------
Write-Step 'Step 2 of 4: Microsoft C++ build tools'
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$haveTools = $false
if (Test-Path $vswhere) {
    $found = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    $haveTools = [bool]$found
}
if ($haveTools) {
    Write-Host 'found'
} else {
    if (-not (Test-Command winget)) {
        throw "the Microsoft C++ build tools are missing and winget is not available to install them. Install 'Build Tools for Visual Studio' with 'Desktop development with C++', then start this again."
    }
    Write-Host 'Installing the build tools with winget. This is a large download...'
    winget install --id Microsoft.VisualStudio.2022.BuildTools -e --accept-source-agreements --accept-package-agreements `
        --override '--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended'
}

# ---- 3. Build --------------------------------------------------------------
Write-Step 'Step 3 of 4: building the program'
Push-Location $source
try {
    # The compiler reports on the error stream, which is no failure.
    $ErrorActionPreference = 'Continue'
    cargo build --release -p mechwright
    $code = $LASTEXITCODE
} finally {
    $ErrorActionPreference = 'Stop'
    Pop-Location
}
if ($code -ne 0) { throw 'the build failed. The messages above say why.' }

# ---- 4. Install ------------------------------------------------------------
Write-Step 'Step 4 of 4: installing'
New-Item -ItemType Directory -Force $target | Out-Null
$exe = Join-Path $target 'mechwright.exe'
try {
    Copy-Item (Join-Path $source 'target\release\mechwright.exe') $exe -Force
} catch {
    throw "$exe could not be replaced. Close Mechwright Studio if it is running, then start this again."
}
$icon = Join-Path $target 'mechwright.ico'
Copy-Item (Join-Path $source 'crates\app\assets\icon\mechwright.ico') $icon -Force
foreach ($name in 'LICENSE', 'COMMERCIAL-LICENSE.md', 'THIRD-PARTY.txt') { Copy-Item (Join-Path $source $name) $target -Force }
New-Item -ItemType Directory -Force (Join-Path $target 'samples') | Out-Null
Copy-Item (Join-Path $source 'samples\*') (Join-Path $target 'samples') -Recurse -Force

if (-not $NoShortcut) {
    $shell = New-Object -ComObject WScript.Shell
    foreach ($link in @($startMenu, $desktop)) {
        $s = $shell.CreateShortcut($link)
        $s.TargetPath = $exe
        $s.WorkingDirectory = $target
        $s.IconLocation = $icon
        $s.Description = 'Mechwright Studio: engineering design for 3D printing'
        $s.Save()
    }
}

Write-Step 'Done'
if ($NoShortcut) { Write-Host "Start it with:  `"$exe`"" } else { Write-Host 'Mechwright Studio is on your desktop and in the Start menu.' }

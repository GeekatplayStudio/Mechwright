# Mechwright Studio installer for Windows.
#
# Installs what is needed to build the program (Rust and the Microsoft C++
# build tools), builds it, and puts it in your user profile with a Start menu
# shortcut. Nothing is installed system-wide by this script itself; winget may
# ask for permission when it installs the build tools.
#
# Run it from the project folder:
#     powershell -ExecutionPolicy Bypass -File install.ps1
# or double-click install.bat.
#
# Options:
#     -NoShortcut     do not create Start menu and desktop shortcuts
#     -Uninstall      remove the installed program and shortcuts

param(
    [switch]$NoShortcut,
    [switch]$Uninstall
)

$ErrorActionPreference = 'Stop'
$source = Split-Path -Parent $MyInvocation.MyCommand.Path
$target = Join-Path $env:LOCALAPPDATA 'Programs\Mechwright'
$startMenu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Mechwright Studio.lnk'
$desktop = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Mechwright Studio.lnk'

function Write-Step($text) { Write-Host "`n==> $text" -ForegroundColor Yellow }
function Test-Command($name) { [bool](Get-Command $name -ErrorAction SilentlyContinue) }

if ($Uninstall) {
    Write-Step 'Removing Mechwright Studio'
    foreach ($item in @($target, $startMenu, $desktop)) {
        if (Test-Path $item) { Remove-Item $item -Recurse -Force; Write-Host "removed $item" }
    }
    Write-Host "`nYour projects and settings were not touched."
    Write-Host "Settings are in $env:APPDATA\Geekatplay\Mechwright if you want to remove them too."
    exit 0
}

if (-not (Test-Path (Join-Path $source 'Cargo.toml'))) {
    throw "Run this script from the Mechwright project folder (Cargo.toml was not found in $source)."
}

# ---- 1. Rust --------------------------------------------------------------
Write-Step 'Checking for Rust'
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if (-not (Test-Command cargo) -and (Test-Path (Join-Path $cargoBin 'cargo.exe'))) {
    $env:Path = "$cargoBin;$env:Path"
}
if (Test-Command cargo) {
    Write-Host "found: $(cargo --version)"
} else {
    if (-not (Test-Command winget)) {
        throw "Rust is not installed and winget is not available. Install Rust from https://rustup.rs and run this script again."
    }
    Write-Host 'Installing Rust with winget...'
    winget install --id Rustlang.Rustup -e --accept-source-agreements --accept-package-agreements
    $env:Path = "$cargoBin;$env:Path"
    if (-not (Test-Command cargo)) {
        throw "Rust was installed but is not on the PATH yet. Close this window, open a new one and run the script again."
    }
}

# ---- 2. Microsoft C++ build tools (the linker Rust needs on Windows) -------
Write-Step 'Checking for the Microsoft C++ build tools'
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
        throw "The Microsoft C++ build tools are missing and winget is not available. Install 'Build Tools for Visual Studio' with the 'Desktop development with C++' workload, then run this script again."
    }
    Write-Host 'Installing the build tools with winget. This is a large download and may take a while...'
    winget install --id Microsoft.VisualStudio.2022.BuildTools -e --accept-source-agreements --accept-package-agreements `
        --override '--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended'
}

# ---- 3. Build --------------------------------------------------------------
Write-Step 'Building Mechwright Studio (the first build takes several minutes)'
Push-Location $source
try {
    cargo build --release -p mechwright
    if ($LASTEXITCODE -ne 0) { throw 'The build failed. The messages above say why.' }
} finally {
    Pop-Location
}

# ---- 4. Install ------------------------------------------------------------
Write-Step "Installing to $target"
New-Item -ItemType Directory -Force $target | Out-Null
$exe = Join-Path $target 'mechwright.exe'
try {
    Copy-Item (Join-Path $source 'target\release\mechwright.exe') $exe -Force
} catch {
    throw "Could not replace $exe. Close Mechwright Studio if it is running, then run the script again."
}
foreach ($extra in @('LICENSE', 'README.md')) {
    Copy-Item (Join-Path $source $extra) $target -Force
}
New-Item -ItemType Directory -Force (Join-Path $target 'docs'), (Join-Path $target 'samples') | Out-Null
Copy-Item (Join-Path $source 'docs\*.md') (Join-Path $target 'docs') -Force
Copy-Item (Join-Path $source 'samples\*') (Join-Path $target 'samples') -Force

if (-not $NoShortcut) {
    Write-Step 'Creating shortcuts'
    $shell = New-Object -ComObject WScript.Shell
    foreach ($link in @($startMenu, $desktop)) {
        $s = $shell.CreateShortcut($link)
        $s.TargetPath = $exe
        $s.WorkingDirectory = $target
        $s.Description = 'Mechwright Studio: engineering design for 3D printing'
        $s.Save()
        Write-Host "created $link"
    }
}

Write-Step 'Done'
Write-Host "Mechwright Studio $(& $exe --version) is installed."
Write-Host "Start it from the Start menu, or run:  `"$exe`""
Write-Host "Try the sample:  `"$exe`" `"$target\samples\demo.gpb`""

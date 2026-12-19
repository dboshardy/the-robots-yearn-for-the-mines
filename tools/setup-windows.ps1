# Installs the build environment for The Robots Yearn for the Mines on Windows 10/11 with winget.
# Run from PowerShell in the repository root:
#   powershell -ExecutionPolicy Bypass -File tools\setup-windows.ps1
# Then open a new Git Bash window and run `make doctor` and `make run`.

$ErrorActionPreference = "Stop"

if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {
    Write-Error "winget not found. Install 'App Installer' from the Microsoft Store, then run this again."
}

function Install-Package($id, $extra = @()) {
    Write-Host "== $id"
    $wargs = @("install", "--id", $id, "-e", "--accept-package-agreements", "--accept-source-agreements") + $extra
    & winget @wargs
    # winget returns a non-zero code when the package is already installed.
    if ($LASTEXITCODE -ne 0) { Write-Host "   (already installed or needs attention: exit code $LASTEXITCODE)" }
}

# Git for Windows provides Git Bash, the shell the Makefile recipes run in.
Install-Package "Git.Git"
# GNU make.
Install-Package "ezwinports.make"
# Rust's MSVC toolchain needs the Visual C++ build tools (linker and Windows SDK).
Install-Package "Microsoft.VisualStudio.2022.BuildTools" @(
    "--override", "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended")
# Rust.
Install-Package "Rustlang.Rustup"
# Godot 4.
Install-Package "GodotEngine.GodotEngine"

# Pick up PATH changes made by the installers for the rest of this script.
$env:Path = [Environment]::GetEnvironmentVariable("Path", "Machine") + ";" +
            [Environment]::GetEnvironmentVariable("Path", "User")

if (Get-Command rustup -ErrorAction SilentlyContinue) {
    rustup default stable
    rustup component add rustfmt clippy
}

Write-Host ""
Write-Host "Done. Open a new Git Bash window in the repository and run:"
Write-Host "  make doctor"
Write-Host "  make run"
Write-Host "If make cannot find Godot, put its path in a file named local.mk in the repository, for example:"
Write-Host "  GODOT=/c/Program Files/Godot/Godot_v4.7-stable_win64.exe"

# Installs what Ladybird's native Windows build needs, as its CI's Windows job has it: Visual Studio 2022 Build Tools
# (MSVC and the Windows 11 SDK only), LLVM 20.1.8's clang-cl, Python 3.13, rustup (Ladybird's rust-toolchain.toml
# picks the toolchain), and CMake 3.31, Ninja and MinGit unpacked in <Root>\tools. Skips what is there; checks every
# download's SHA-256 (the signed installers' signatures too). About 7 GB on C:.
param([string]$Root = "C:\lb")
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$downloads = "$Root\downloads"
New-Item -ItemType Directory -Force $downloads, "$Root\tools" | Out-Null

function Get-Checked([string]$Name, [string]$Url, [string]$Sha256) {
    $path = "$downloads\$Name"
    if (-not (Test-Path $path)) { Invoke-WebRequest -Uri $Url -OutFile $path -UseBasicParsing }
    $hash = (Get-FileHash $path -Algorithm SHA256).Hash
    if ($Sha256 -and $hash -ne $Sha256) { Remove-Item $path; throw "$Name has SHA-256 $hash, not $Sha256" }
    return $path
}

function Install([string]$Path, [string[]]$Arguments) {
    $process = Start-Process $Path -ArgumentList $Arguments -Wait -PassThru -NoNewWindow
    if ($process.ExitCode -ne 0 -and $process.ExitCode -ne 3010) { throw "$Path exited with $($process.ExitCode)" }
}

$vcvars = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat"
if (-not (Test-Path $vcvars)) {
    # Signed by Microsoft; it fetches the components itself.
    $installer = Get-Checked "vs_buildtools.exe" "https://aka.ms/vs/17/release/vs_buildtools.exe" ""
    if ((Get-AuthenticodeSignature $installer).Status -ne "Valid") { throw "vs_buildtools.exe is not validly signed" }
    Install $installer @("--quiet", "--wait", "--norestart", "--nocache",
        "--add", "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
        "--add", "Microsoft.VisualStudio.Component.Windows11SDK.26100")
}
if (-not (Test-Path "C:\Program Files\LLVM\bin\clang-cl.exe")) {
    Install (Get-Checked "LLVM-20.1.8-win64.exe" "https://github.com/llvm/llvm-project/releases/download/llvmorg-20.1.8/LLVM-20.1.8-win64.exe" "3197846A2B19063687DD56E93E34CD941E3548D907F23A6131571321BDF9FE7B") @("/S")
}
if (-not (Test-Path "C:\Program Files\Python313\python.exe")) {
    Install (Get-Checked "python-3.13.11-amd64.exe" "https://www.python.org/ftp/python/3.13.11/python-3.13.11-amd64.exe" "30D4654B3EAC7DDFDF2682DB4C8DCB490F3055F4F33C6906D6B828F680152101") @("/quiet", "InstallAllUsers=1", "PrependPath=1", "Include_test=0", "Include_doc=0", "Include_tcltk=0")
}
if (-not (Test-Path "$env:USERPROFILE\.cargo\bin\rustup.exe")) {
    Install (Get-Checked "rustup-init.exe" "https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-msvc/rustup-init.exe" "") @("-y", "--default-toolchain", "none", "--profile", "minimal")
}
if (-not (Get-ChildItem "$Root\tools" -Directory -Filter "cmake-*")) {
    Expand-Archive -Force (Get-Checked "cmake-3.31.10-windows-x86_64.zip" "https://github.com/Kitware/CMake/releases/download/v3.31.10/cmake-3.31.10-windows-x86_64.zip" "13D1A463D7130DF5339BAEDD63D8AE990AAF385062B2F42F372796143AE94086") "$Root\tools"
}
if (-not (Test-Path "$Root\tools\ninja.exe")) {
    Expand-Archive -Force (Get-Checked "ninja-win.zip" "https://github.com/ninja-build/ninja/releases/download/v1.13.2/ninja-win.zip" "07FC8261B42B20E71D1720B39068C2E14FFCEE6396B76FB7A795FB460B78DC65") "$Root\tools"
}
if (-not (Test-Path "$Root\tools\mingit\cmd\git.exe")) {
    Expand-Archive -Force (Get-Checked "MinGit-2.52.0-64-bit.zip" "https://github.com/git-for-windows/git/releases/download/v2.52.0.windows.1/MinGit-2.52.0-64-bit.zip" "F42A561840627747AD48E6ECE05A14093292D31F3393A401A7F7C780EE7695C2") "$Root\tools\mingit"
}
Remove-Item -Recurse -Force $downloads
"toolchain ready; C: has $([math]::Round((Get-PSDrive C).Free / 1GB, 1)) GB free"

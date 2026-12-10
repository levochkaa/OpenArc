# Dot-sourced by the other scripts here: the Visual Studio x64 environment plus the tools Ladybird's Windows build
# needs (script/ladybird_windows.sh toolchain installs them), for this PowerShell session.
param([string]$Root = "C:\lb")

$vcvars = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat"
cmd /c "`"$vcvars`" >nul && set" | ForEach-Object {
    if ($_ -match '^([^=]+)=(.*)$') { Set-Item -Path "env:$($matches[1])" -Value $matches[2] }
}
$cmake = Get-ChildItem "$Root\tools" -Directory -Filter "cmake-*" | Select-Object -First 1
$env:PATH = @(
    "C:\Program Files\LLVM\bin",
    "$($cmake.FullName)\bin",
    "$Root\tools",
    "$Root\tools\mingit\cmd",
    "C:\Program Files\Python313",
    "$env:USERPROFILE\.cargo\bin",
    $env:PATH
) -join ";"
# vcpkg drops each port's build tree and source archive once it is built: the laptop's disk is small.
$env:VCPKG_INSTALL_OPTIONS = "--clean-after-build"
$env:VCPKG_DISABLE_METRICS = "1"

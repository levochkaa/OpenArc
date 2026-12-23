# Builds OpenArc's Ladybird host for Windows in <Root>\src (script/ladybird_windows.sh build): vcpkg's ports at
# configure time the first time (Ladybird's toolchain file builds them on Windows), then the host and Ladybird's
# helpers with clang-cl. Ends with "== done <exit code>".
param([string]$Root = "C:\lb", [int]$Jobs = 16)
. "$PSScriptRoot\env.ps1" -Root $Root
Set-Location "$Root\src"
$env:VCPKG_MAX_CONCURRENCY = "$Jobs"
"== vcpkg $(Get-Date)"
# Each time: another Ladybird commit may want another vcpkg, and the ports' versions come with it.
python Meta\ladybird.py vcpkg --preset Release
$code = $LASTEXITCODE
if ($code -eq 0 -and -not (Test-Path "Build\release\build.ninja")) {
    "== configure $(Get-Date)"
    # Release without debug information: the laptop's disk holds no PDBs of LibWeb. No Qt: OpenArc's host is the UI.
    cmake --preset Release -B Build\release -DLADYBIRD_BASELINE_CPU_TARGET=ON -DCMAKE_BUILD_TYPE=Release `
        -DBUILD_TESTING=OFF -DLADYBIRD_BUILD_QT=OFF
    $code = $LASTEXITCODE
}
if ($code -eq 0) {
    "== build $(Get-Date)"
    ninja -C Build\release -j $Jobs openarc_ladybird_host
    $code = $LASTEXITCODE
}
"== done $code $(Get-Date) C: free $([math]::Round((Get-PSDrive C).Free / 1GB, 1)) GB"

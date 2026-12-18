# Compiles GPUI's Direct3D shaders (ThirdParty/gpui/gpui_renderer_d3d11/src/shaders.hlsl) into the .cso files an
# optimized Windows build embeds, as GPUI's build script does on Windows (gpui_renderer_d3d11/build.rs). A build
# cross-compiled on Linux has no fxc.exe, so script/release_windows.sh runs this on a Windows machine over ssh and
# hands the folder to the build (GPUI_SHADERS_DIR).
#   powershell -File gpui_shaders.ps1 <shaders.hlsl> <folder for the .cso files>
param([string]$Source, [string]$Output)
$ErrorActionPreference = "Stop"
$fxc = $env:GPUI_FXC_PATH
if (-not $fxc) {
  $kits = Join-Path ${env:ProgramFiles(x86)} "Windows Kits\10\bin"
  $fxc = Get-ChildItem -Path $kits -Filter fxc.exe -Recurse -ErrorAction SilentlyContinue |
    Where-Object { $_.Directory.Name -eq "x64" } | Sort-Object FullName | Select-Object -Last 1 -ExpandProperty FullName
}
if (-not $fxc) { throw "no fxc.exe: install the Windows SDK or set GPUI_FXC_PATH" }
New-Item -ItemType Directory -Force -Path $Output | Out-Null
foreach ($module in "quad", "opaque_quad", "shadow", "path_tile", "underline", "monochrome_sprite", "subpixel_sprite",
  "polychrome_sprite") {
  foreach ($stage in @(@("vertex", "vs"), @("fragment", "ps"))) {
    $object = Join-Path $Output "$($module)_$($stage[1]).cso"
    # fxc's warnings about the shaders' own code show only if it fails.
    $ErrorActionPreference = "Continue"
    $log = & $fxc /nologo /T "$($stage[1])_4_1" /E "$($module)_$($stage[0])" /Fo $object /O3 $Source 2>&1
    $ErrorActionPreference = "Stop"
    if ($LASTEXITCODE -ne 0) { $log; throw "fxc failed on $($module)_$($stage[0])" }
  }
}
"compiled with $fxc"

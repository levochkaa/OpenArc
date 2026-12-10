# Compiles GPUI's Direct3D shaders (ThirdParty/gpui/gpui_windows/src/shaders.hlsl) into the shaders_bytes.rs an
# optimized Windows build embeds, as GPUI's build script does on Windows. A build cross-compiled on Linux has no
# fxc.exe, so script/release_windows.sh runs this on a Windows machine over ssh and hands the file to the build
# (GPUI_SHADERS_BYTES).
#   powershell -File gpui_shaders.ps1 <shaders.hlsl> <shaders_bytes.rs>     (alpha_correction.hlsl beside the first)
param([string]$Source, [string]$Output)
$ErrorActionPreference = "Stop"
$fxc = $env:GPUI_FXC_PATH
if (-not $fxc) {
  $kits = Join-Path ${env:ProgramFiles(x86)} "Windows Kits\10\bin"
  $fxc = Get-ChildItem -Path $kits -Filter fxc.exe -Recurse -ErrorAction SilentlyContinue |
    Where-Object { $_.Directory.Name -eq "x64" } | Sort-Object FullName | Select-Object -Last 1 -ExpandProperty FullName
}
if (-not $fxc) { throw "no fxc.exe: install the Windows SDK or set GPUI_FXC_PATH" }
$work = Join-Path ([IO.Path]::GetTempPath()) ("gpui-shaders-" + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $work | Out-Null
$lines = @()
foreach ($module in "quad", "opaque_quad", "shadow", "path_tile", "underline", "monochrome_sprite", "subpixel_sprite",
  "polychrome_sprite") {
  foreach ($stage in @(@("vertex", "vs_4_1", "VERTEX"), @("fragment", "ps_4_1", "FRAGMENT"))) {
    $name = "$($module.ToUpper())_$($stage[2])_BYTES"
    $header = Join-Path $work "$module-$($stage[0]).h"
    # fxc's warnings about the shaders' own code show only if it fails.
    $ErrorActionPreference = "Continue"
    $log = & $fxc /nologo /T $stage[1] /E "$($module)_$($stage[0])" /Fh $header /Vn $name /O3 $Source 2>&1
    $ErrorActionPreference = "Stop"
    if ($LASTEXITCODE -ne 0) { $log; throw "fxc failed on $($module)_$($stage[0])" }
    $text = Get-Content -Raw $header
    $start = $text.IndexOf("const BYTE")
    $array = $text.Substring($text.IndexOf("=", $start) + 1).Trim()
    $lines += "const $name`: &[u8] = &" + $array.Replace("{", "[").Replace("}", "]")
  }
}
Set-Content -Path $Output -Value $lines -Encoding ASCII
Remove-Item -Recurse -Force $work
"compiled with $fxc"

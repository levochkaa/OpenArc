# Lays OpenArc's Ladybird engine for Windows out in <Root>\dist (script/ladybird_windows.sh package), as Ladybird
# runs on Windows: bin\ with openarc-ladybird.exe, Ladybird's helpers and every DLL they load (Ladybird's and vcpkg's),
# share\Lagom with its resources (Ladybird looks for them at bin\..\share\Lagom), share\licenses.
param([string]$Root = "C:\lb")
$ErrorActionPreference = "Stop"
$release = "$Root\src\Build\release"
$out = "$Root\dist.new"
Remove-Item -Recurse -Force $out -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$out\bin", "$out\share\licenses" | Out-Null

Copy-Item "$release\bin\openarc-ladybird.exe" "$out\bin\"
foreach ($helper in Get-Content "$release\openarc-ladybird-helpers.txt") {
    if ($helper) { Copy-Item "$release\bin\$helper.exe" "$out\bin\" }
}
Copy-Item "$release\bin\*.dll" "$out\bin\"
Copy-Item -Recurse "$release\share\Lagom" "$out\share\Lagom"

Copy-Item "$Root\src\LICENSE" "$out\share\licenses\Ladybird.txt"
foreach ($copyright in Get-ChildItem "$release\vcpkg_installed\x64-windows\share\*\copyright" -ErrorAction SilentlyContinue) {
    Copy-Item $copyright.FullName "$out\share\licenses\$($copyright.Directory.Name).txt"
}
$commit = Get-Content "$Root\src\.ladybird-commit" -ErrorAction SilentlyContinue
if (-not $commit) { $commit = & "$Root\tools\mingit\cmd\git.exe" -C "$Root\src" rev-parse HEAD }
Set-Content "$out\.ladybird-commit" $commit

Remove-Item -Recurse -Force "$Root\dist" -ErrorAction SilentlyContinue
Rename-Item $out "dist"
"{0:N0} MB in $Root\dist" -f ((Get-ChildItem "$Root\dist" -Recurse -File | Measure-Object Length -Sum).Sum / 1MB)

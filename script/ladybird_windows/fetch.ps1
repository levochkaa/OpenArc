# Clones Ladybird into <Root>\src and checks out <Commit> (script/ladybird_windows.sh fetch), a shallow fetch.
param([string]$Root = "C:\lb", [Parameter(Mandatory)][string]$Commit)
. "$PSScriptRoot\env.ps1" -Root $Root
$src = "$Root\src"
if (-not (Test-Path "$src\.git")) {
    git init -q $src
    git -C $src remote add origin https://github.com/LadybirdBrowser/ladybird.git
}
# The Linux build host works in this tree through /mnt/c, where every file looks executable; and upstream renames
# folders by case alone, which this disk doesn't tell apart. Either would stop the checkout.
git -C $src config core.fileMode false
git -C $src config core.ignoreCase true
if ((git -C $src rev-parse HEAD 2>$null) -ne $Commit) {
    git -C $src fetch -q --depth 1 origin $Commit
    if ($LASTEXITCODE -ne 0) { exit 1 }
    Remove-Item -Recurse -Force "$src\.openarc-applied" -ErrorAction SilentlyContinue
    # Drops OpenArc's patches with the old commit; build applies them again.
    git -C $src checkout -q --force FETCH_HEAD
    if ($LASTEXITCODE -ne 0) { exit 1 }
}
"src at $(git -C $src rev-parse HEAD)"

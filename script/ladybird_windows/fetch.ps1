# Clones Ladybird into <Root>\src and checks out <Commit> (script/ladybird_windows.sh fetch), a shallow fetch.
param([string]$Root = "C:\lb", [Parameter(Mandatory)][string]$Commit)
. "$PSScriptRoot\env.ps1" -Root $Root
$src = "$Root\src"
if (-not (Test-Path "$src\.git")) {
    git init -q $src
    git -C $src remote add origin https://github.com/LadybirdBrowser/ladybird.git
}
if ((git -C $src rev-parse HEAD 2>$null) -ne $Commit) {
    git -C $src checkout -q -- . 2>$null
    Remove-Item -Recurse -Force "$src\.openarc-applied" -ErrorAction SilentlyContinue
    git -C $src fetch -q --depth 1 origin $Commit
    git -C $src checkout -q FETCH_HEAD
}
"src at $(git -C $src rev-parse HEAD)"

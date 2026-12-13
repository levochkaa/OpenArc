param([Parameter(Mandatory)][string]$TestExe)
$ErrorActionPreference = 'Stop'
$root = (Get-Item -LiteralPath "$PSScriptRoot\..\..").FullName
$core = "$root\Core\openarc-core"
if (!(Test-Path -LiteralPath "$core\tests\fixtures" -PathType Container)) { throw 'Missing core fixtures' }

# prompts_match_the_mac_app returns early if it cannot read all four files. It joins Swift backslash-LF lines.
$utf8 = [Text.UTF8Encoding]::new($false, $true)
$sources = 'Intelligence\BrowserMaxTasks', 'Intelligence\BrowserBoostWriter', 'BrowserPageTools', 'BrowserPageWatches'
foreach ($name in $sources) {
  $path = "$root\Sources\Browser\$name.swift"
  $source = $utf8.GetString([IO.File]::ReadAllBytes($path))
  if (!$source -or $source.Contains([char]13)) { throw "Expected Swift source with LF line endings: $path" }
}

$start = [Diagnostics.ProcessStartInfo]::new((Get-Item -LiteralPath $TestExe).FullName)
$start.UseShellExecute = $false
$work = Join-Path ([IO.Path]::GetTempPath()) ("oa-" + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work | Out-Null
try {
  $start.WorkingDirectory = $work
  # Give only the child a clean environment. In particular, never inherit OPENARC_STORE_PROFILE or BOOST_DUMP.
  $vars = $start.EnvironmentVariables
  $vars.Clear()
  $vars['SystemRoot'] = $env:SystemRoot
  $vars['PATH'] = "$env:SystemRoot\System32"
  $vars['OPENARC_CORE_DIR'] = $core
  foreach ($key in 'TEMP', 'TMP', 'HOME', 'USERPROFILE', 'APPDATA', 'LOCALAPPDATA') { $vars[$key] = $work }
  $test = [Diagnostics.Process]::Start($start)
  $test.WaitForExit()
  $code = $test.ExitCode
  $test.Dispose()
} finally {
  Remove-Item -LiteralPath $work -Recurse -Force
}
exit $code

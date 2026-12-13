# Offline checks. Load just the functions under test, without invoking the launcher or enumerating real processes.
$ErrorActionPreference = "Stop"
$source = Join-Path $PSScriptRoot "windows_check.ps1"
$errors = $null
$tree = [Management.Automation.Language.Parser]::ParseFile($source, [ref]$null, [ref]$errors)
if ($errors.Count) { throw ($errors -join "; ") }
foreach ($name in @("Shell-Processes", "Shell-Data", "Assert-Idle", "Assert-Owner")) {
  $definition = $tree.Find({ param($node)
    $node -is [Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq $name
  }, $true)
  if (-not $definition) { throw "missing $name" }
  . ([scriptblock]::Create($definition.Extent.Text.Replace('Get-Process ', 'Get-SyntheticProcess ')))
}

function Expect-Refusal([scriptblock]$action) {
  try { & $action } catch { return }
  throw "expected refusal"
}
function Get-SyntheticProcess($Name, $ErrorAction) {
  if ($Name) { return $samples }
  return @()
}

$folder = 'C:\test\shell'
$original = $env:OPENARC_DATA_DIR
try {
  $env:OPENARC_DATA_DIR = $null
  if ((Shell-Data) -ne "$folder\run-data") { throw "smoke data not isolated" }
  $env:OPENARC_DATA_DIR = 'C:\test\installed\OpenArc'
  Expect-Refusal { Shell-Data }
  $env:OPENARC_DATA_DIR = "$folder\check-data"
  $time = [DateTime]::UtcNow
  $samples = @(
    [pscustomobject]@{Id=1; Path="$folder\openarc.exe"; StartTime=$time}
    [pscustomobject]@{Id=2; Path="$folder\chrome-engine\chrome.exe"; StartTime=$time.AddSeconds(1)}
    [pscustomobject]@{Id=3; Path="$folder\other\openarc.exe"; StartTime=$time}
    [pscustomobject]@{Id=4; Path="C:\test\installed\openarc.exe"; StartTime=$time}
  )
  $ours = @(Shell-Processes)
  if ($ours.Count -ne 2 -or $ours[1].Id -ne 2) { throw "wrong layout filter" }
  Expect-Refusal { Assert-Idle }
  $parents = @([pscustomobject]@{ProcessId=2; ParentProcessId=1})
  $record = @("1", $time.ToFileTimeUtc().ToString(), "$folder\check-data")
  Assert-Owner $ours $record $parents
  Expect-Refusal { Assert-Owner $ours $record @() }
  Expect-Refusal { Assert-Owner $samples $record $parents }
  $env:OPENARC_DATA_DIR = "$folder\run-data"
  Expect-Refusal { Assert-Owner $ours $record $parents }
  $env:OPENARC_DATA_DIR = "$folder\check-data"
  $ours[0].StartTime = $time.AddSeconds(2)
  Expect-Refusal { Assert-Owner $ours $record $parents }
  "Windows ownership checks passed"
} finally {
  $env:OPENARC_DATA_DIR = $original
}

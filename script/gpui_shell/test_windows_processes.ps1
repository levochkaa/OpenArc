# Offline checks. Load just the functions under test, without invoking the launcher or enumerating real processes.
$ErrorActionPreference = "Stop"
$source = Join-Path $PSScriptRoot "windows_check.ps1"
$errors = $null
$tree = [Management.Automation.Language.Parser]::ParseFile($source, [ref]$null, [ref]$errors)
if ($errors.Count) { throw ($errors -join "; ") }
foreach ($name in @("Shell-Processes", "Shell-Data", "Assert-Idle", "Assert-Owner", "Owned-Processes")) {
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
  if ($Name) {
    if ($script:rounds) { return $script:rounds.Dequeue() }
    return $samples
  }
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
  $originalSamples = $samples
  $samples += @(
    [pscustomobject]@{Id=5; Path="$folder\check-chat\ChatAgent\pi-1.8.0\pi\pi.exe"; StartTime=$time.AddSeconds(2)}
    [pscustomobject]@{Id=6; Path="$folder\openarc.exe"; StartTime=$time.AddSeconds(3)}
    [pscustomobject]@{Id=7; Path="$folder\other\ChatAgent\pi-1.8.0\pi\pi.exe"; StartTime=$time}
  )
  $withChat = @(Shell-Processes)
  if ($withChat.Count -ne 4) { throw "wrong chat worker filter" }
  $chatParents = $parents + @(
    [pscustomobject]@{ProcessId=5; ParentProcessId=2}
    [pscustomobject]@{ProcessId=6; ParentProcessId=5}
  )
  Assert-Owner $withChat $record $chatParents
  $chatParents[1].ParentProcessId = 7
  Expect-Refusal { Assert-Owner $withChat $record $chatParents }
  $samples = $originalSamples
  Expect-Refusal { Assert-Owner $ours $record @() }
  Expect-Refusal { Assert-Owner $samples $record $parents }
  $env:OPENARC_DATA_DIR = "$folder\run-data"
  Expect-Refusal { Assert-Owner $ours $record $parents }
  $env:OPENARC_DATA_DIR = "$folder\check-data"
  $ours[0].StartTime = $time.AddSeconds(2)
  Expect-Refusal { Assert-Owner $ours $record $parents }
  # Never stop from a stale process list. Re-read parent links, and reject a reused PID or missing live start time.
  function Get-Content($LiteralPath) { $script:reads++; $record }
  function Get-CimInstance($ClassName, $Filter, $Property) { $script:queries++; $parents }
  $receipt = 'test'
  $samples[0].StartTime = $time
  $child = [pscustomobject]@{Id=9; Path="$folder\chrome-engine\chrome.exe"; StartTime=$null; HasExited=$true}
  $stale = @($samples[0], $child)
  $script:rounds = New-Object System.Collections.Queue
  $script:reads = $script:queries = 0
  $script:rounds.Enqueue($stale)
  $script:rounds.Enqueue($ours)
  $verified = @(Owned-Processes)
  if ($verified.Count -ne 2 -or $verified[1].Id -ne 2 -or $script:queries -ne 2 -or $script:reads -ne 1) {
    throw "did not verify fresh processes and parents with the original launch receipt"
  }
  $script:rounds.Enqueue($stale)
  $script:rounds.Enqueue(@($samples[0], [pscustomobject]@{Id=9; Path=$child.Path; StartTime=$time.AddSeconds(3)}))
  Expect-Refusal { Owned-Processes }
  $child.HasExited = $false
  $script:rounds.Enqueue($stale)
  $script:rounds.Enqueue($ours)
  Expect-Refusal { Owned-Processes }
  if ($script:rounds.Count -ne 1) { throw "retried an unknown live process" }
  $script:rounds.Clear()
  $child.HasExited = $true
  1..4 | ForEach-Object { $script:rounds.Enqueue($stale) }
  Expect-Refusal { Owned-Processes }
  if ($script:rounds.Count -ne 1) { throw "retry limit changed" }
  "Windows ownership checks passed"
} finally {
  $env:OPENARC_DATA_DIR = $original
}

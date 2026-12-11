# Runs a script of this folder detached from the ssh session (through WMI, as the signed-in user), at below-normal
# priority, its output in <Log>: a build outlives a dropped connection.
# -Root is taken as every script here takes it (script/ladybird_windows.sh passes it to each).
param([Parameter(Mandatory)][string]$Script, [Parameter(Mandatory)][string]$Log, [string]$Arguments = "",
    [string]$Root = "C:\lb")
$command = "cmd.exe /c powershell -NoProfile -ExecutionPolicy Bypass -File `"$PSScriptRoot\$Script`" $Arguments > `"$Log`" 2>&1"
$result = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = $command; CurrentDirectory = $PSScriptRoot }
if ($result.ReturnValue -ne 0) { throw "could not start $Script ($($result.ReturnValue))" }
Start-Sleep 1
try { (Get-Process -Id $result.ProcessId).PriorityClass = "BelowNormal" } catch {}
"started $Script as $($result.ProcessId)"

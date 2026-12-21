# Windows plugin isolation probe

Windows plugins stay off. The core rejects a launch even with a matching stored approval. The GPUI shell
must keep commands, hooks, themes and other contributions inactive. The probe runs a copy of its own
test executable and a separate copy of the QuickJS host with `--self-test`. Neither takes plugin or REPL
input. The diagnostics cannot enable plugins or agent code execution.

## Run on Windows

Use a disposable standard account in an isolated Windows VM with a local NTFS working directory, the MSVC
Rust toolchain, the Windows SDK and cached Cargo packages. Use a short private local directory for the test
account's TEMP and TMP. Keep the firewall enabled. Do not grant loopback exemptions or relax ACLs. The only
network endpoint is a temporary listener on 127.0.0.1. No browser, real profile, plugin or external server is needed.

From the repository root in PowerShell, run each command separately. Stop on any nonzero exit code.

```powershell
$env:CARGO_TARGET_DIR = Join-Path $env:TEMP ("plugin-check-" + [guid]::NewGuid())
cargo test --offline --locked --manifest-path Core/Cargo.toml -p openarc-core --features bundled-sqlite --lib plugins::tests::
cargo test --offline --locked --manifest-path Desktop/Cargo.toml -p openarc-native --test windows_plugin_sandbox
cargo test --offline --locked --manifest-path Core/Cargo.toml -p openarc-plugin-host
cargo build --offline --locked --manifest-path Core/Cargo.toml -p openarc-plugin-host
$probe = cargo test --offline --locked --manifest-path Desktop/Cargo.toml -p openarc-native --test windows_plugin_sandbox --no-run --message-format=json | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.target.name -eq 'windows_plugin_sandbox' -and $_.executable } | Select-Object -ExpandProperty executable
if ($LASTEXITCODE -ne 0 -or @($probe).Count -ne 1) { throw "Missing or ambiguous probe executable" }
Copy-Item "$env:CARGO_TARGET_DIR/debug/openarc-plugin-host.exe" (Split-Path $probe)
cargo test --offline --locked --manifest-path Desktop/Cargo.toml -p openarc-native --test windows_plugin_sandbox -- --ignored --nocapture --test-threads=1
```

Require both Windows manifest tests, both portable tests, the local pipe round trip, desktop-token
rejection and the host tests. All three live checks must pass (`probe::local_resources`, `probe::quickjs`,
`probe::appcontainer`).
Zero selected tests, an ignored probe, a timeout or an unavailable Windows API leave isolation unverified.
Record the commit, Windows build, `rustc -vV`, architecture, native or emulated execution, exit codes and test
output. Repeat on native x64 and ARM64. Check that no new `openarc-S-1-*` fixture or `probe.exe` process remains.
Dispose of the VM after collecting results.

## What a pass covers

- The parent registers fresh one-use AppContainer profiles and removes them after the child exits.
  Deriving a SID without registering its profile failed with error 2 on build 26300. Only the staged image and its public
  marker receive the test package's inherited read and execute grant. The parent verifies the private markers
  and connects to its listener first.
- Creation requests a less privileged AppContainer (LPAC) with no capabilities, the child-process
  restriction, and a private job limited to one process and 256 MiB, killed on last handle close. The
  parent supplies only `SystemRoot` and a synthetic `LOCALAPPDATA` pointing at the read-only stage.
  Windows derives private package paths for `LOCALAPPDATA`, `TEMP` and `TMP` beneath that stage. The
  child checks these paths. Missing `LOCALAPPDATA` failed with error 203 on build 26300. Both images
  use the Windows subsystem because a console process failed during initialization with 0xc0000142.
  The inheritance list contains the input and diagnostic
  handles. Standard output and error share the diagnostic handle.
- The primary thread stays suspended while the parent checks the token, exact SID, job membership, and
  child policy, and reads back the job flags, process count limit, and memory limit. A mismatched SID
  must close the job and terminate the process before IPC or resume. Only after verification does the
  parent duplicate a non-inheritable reply pipe writer into the child. The input carries its handle
  value and a port. The parent checks that the extra inheritable event is absent before resume. This avoids
  signalling a reused handle index in the child. The original event must remain unsignalled.
- `AccessCheck` evaluates a synthetic descriptor against the actual token. It must grant the restricted
  application package bit alone. The ordinary application package bit must stay clear. An explicit negative
  `TokenIsLessPrivilegedAppContainer` answer also fails. On build 26300 the information query returned
  `ERROR_INVALID_PARAMETER`, so this particular error requires the independent rights check.
- `probe::quickjs` receives no input. It runs the host's embedded SDK command and two successive REPL
  snippets, including an awaited value. Require both zero exit and the corresponding self-test message.
  These checks establish interpreter startup only. They do not exercise a browser channel.
- The child can read its public marker but cannot write it. Reads and writes of synthetic profile,
  other package, and All Application Packages markers must return `ERROR_ACCESS_DENIED`. The separate network
  check repeats these assertions before attempting loopback. TCP connect
  must return `WSAEACCES`. Missing files and refused or timed-out connections fail the test. The
  parent requires a zero exit status and exactly one complete reply followed by EOF on the dedicated
  pipe. Diagnostics cannot satisfy this check. On Windows x64 build 26300 `WSAStartup` returned 10107
  before connect. This leaves network isolation unverified. Keep the capability list empty.

## Before enabling a host

Keep the refusal on every unverified path. Never retry with ordinary AppContainer, a desktop token or a
command line alone. A passing probe covers only the tested resources and machine.

1. Verify the packaged QuickJS host and DLL search path on both architectures. Give every launch a fresh SID.
   Keep the browser profile, environment and plugin tree out of its ACLs. Validate opened files under a trusted
   root, rejecting reparse points, hard links, alternate streams, remote paths and replacement races. A manifest
   name check alone cannot establish containment. Pass only bounded source bytes to the verified process.
2. Replace the Unix descriptor assumption with a Windows channel in the same host. Separate diagnostics from
   RPC. Prevent unrelated concurrent spawns inheriting pipe ends. Bound frames and queues before allocation,
   enforce deadlines, verify the peer before dispatch, and kill the job on disconnect, timeout or reload.
   Check the manifest on every broker operation. Keep network forwarding disabled until separately verified.
3. Test the packaged host against synthetic sibling directories, registry data, named IPC and handle leaks.
   Include resources granted to All Restricted Application Packages. Check child creation, concurrent launches,
   teardown, firewall and exemption changes, IPv4 and IPv6, UDP, DNS and private-network access in an isolated
   lab. A loopback denial cannot establish a general network boundary.
4. Verify local consent, imported approvals, a missing host and failed attestation in the integrated shell.
   A failure must leave no running host or active contributions, including for manifests without a main file.

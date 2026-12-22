# Windows plugin and REPL isolation

The GPUI shell launches the packaged `openarc-plugin-host.exe` through
`openarc_native::plugin_sandbox::spawn`. An argument list alone cannot set up the job, token
and private handles. The core therefore still refuses Windows requests for a raw launch command.
The shell has no fallback to a desktop process. Missing files, an invalid token, unexpected network
access or a failed handshake leave the plugin inactive. Stored approvals from other platforms do
not grant access on Windows.

## Launch and lifetime

1. The parent selects the host beside the launcher, including when the shell is loaded from
   `chrome-engine`. It creates a fresh LPAC profile and checks the suspended process before resume.
   The staged image uses a static CRT. Paths must be on a fixed local NTFS volume. The parent holds
   the path components while opening a file and rejects reparse points, extra hard links and streams. The Microsoft
   Store's package may have a second hard link to its host: Windows shares an unchanged file between the running
   version and a downloaded update, and only Windows writes to that folder.
   Windows adds the package's own capability to every AppContainer started with the package's identity. It opens the
   whole data folder of the package, the profile included, so the parent rejects such a process. From the package the
   host is started with the token of an ordinary process outside it, which is created suspended and never runs.
2. Only bootstrap and diagnostic handles are inherited. The parent duplicates two non-inheritable
   pipe ends into the child and writes their values to the bootstrap handle as little-endian u64s.
   The child checks its own confinement before reading them. Standard output cannot signal readiness.
3. After the exact `openarc-lpac-v1\n` greeting on the private channel, the parent sends a little-endian
   u32 length. Zero selects a session REPL. A plugin receives between one byte and 8 MiB
   of UTF-8 source. No plugin path goes into the child. A declarative plugin completes the same handshake
   and releases the job without executing a main.
4. The normal newline-delimited JSON protocol follows. The shell checks each plugin request against
   its current manifest. REPL requests retain the caller, session and profile checks. The initial
   handshake and startup share a five-second deadline. Pipe writes run off the UI thread with a
   five-second deadline. The queues are bounded and reserve room for ready and exit events.
5. A timeout, failed handshake, disconnect or disable stops the job. The worker waits for termination
   before removing the stage and profile. The quit observer signals all active jobs, including REPLs.
   The operating system closes the job on a crash. Abrupt process termination can still skip file cleanup.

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
$previousFlags = $env:RUSTFLAGS
$env:RUSTFLAGS = "-C target-feature=+crt-static"
cargo build --offline --locked --manifest-path Core/Cargo.toml -p openarc-plugin-host
$env:RUSTFLAGS = $previousFlags
$probe = cargo test --offline --locked --manifest-path Desktop/Cargo.toml -p openarc-native --test windows_plugin_sandbox --no-run --message-format=json | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.target.name -eq 'windows_plugin_sandbox' -and $_.executable } | Select-Object -ExpandProperty executable
if ($LASTEXITCODE -ne 0 -or @($probe).Count -ne 1) { throw "Missing or ambiguous probe executable" }
Copy-Item "$env:CARGO_TARGET_DIR/debug/openarc-plugin-host.exe" (Split-Path $probe)
cargo test --offline --locked --manifest-path Desktop/Cargo.toml -p openarc-native --test windows_plugin_sandbox -- --ignored --nocapture --test-threads=1
```

Require both Windows manifest tests, both portable tests, the local pipe round trip, desktop-token
rejection and the host tests. Run both ordinary and ignored cases. Include `probe::local_resources`, `probe::quickjs`,
`probe::appcontainer`, `probe::source_handle` and `probe::packaged_channel`.
To check the package, install it, put the probe and the host outside its folder and run `packaged_channel` with its
identity: `Invoke-CommandInDesktopPackage -PackageFamilyName <family> -AppId App -Command <probe.exe>
-Args "packaged_channel --ignored --test-threads=1 --logfile <file>"`.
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
  other package, and All Application Packages markers must return `ERROR_ACCESS_DENIED`.
- `probe::source_handle` checks opened files including an alternate stream, a hard link and a junction.
  `probe::packaged_channel` runs a plugin and a REPL concurrently, reuses a call ID on separate channels
  and checks that stopping one leaves the other responsive.

## Network check on Windows 11 build 26300 x64

On the test machine, LPAC denies access before a TCP connection can be attempted.
The parent requires access to the WinSock2 parameters and both catalog keys. It also checks that the
package SID has no loopback exemption. The child requires access denied for querying values and
enumerating subkeys on all three keys. It then requires `WSAStartup` to return 10107 and all four
TCP/UDP socket attempts on IPv4 and IPv6 to fail with `WSANOTINITIALISED`. Any other result rejects
startup on that machine. Error 10107 by itself never permits execution.

The integration test separately verifies the listener from the parent using TCP and WinHTTP.
The child cannot open WinHTTP on this build and no connection reaches the listener. This covers
the tested APIs and host configuration. It does not establish how a different Windows build,
a native ARM64 installation, or every network API behaves. The browser separately handles `net.fetch`
through WinHTTP. A plugin can request only hosts the person approved, including each redirect.
The child receives the result over the private channel and gains no networking capability.

## Browser regression check

Use an isolated profile and a new `OPENARC_SESSION`. Check `openarc repl 'const x=6; display(x*7)'`,
a second call using `x`, a local page open/read and a reset. Verify `typeof x` becomes `undefined`.
Decline a fixture plugin, then explicitly approve it and run its storage command twice. Disable it,
remove the helper from this test copy, and check that both plugin activation and REPL fail. Restore
the same file. List plugins twice and verify the plugin stays off. Explicitly enable it, start
another REPL and close the browser with both hosts active. Compare package hashes before and after
and check the private temp directory for residual stages.

#!/usr/bin/env bash
# Runs on WSL. SimplySign Desktop exposes the cloud key to the same Windows user's certificate store.
set -euo pipefail

sdk='/mnt/c/Program Files (x86)/Windows Kits/10/bin'
signtool="$(find "$sdk" -mindepth 3 -maxdepth 3 -path '*/x64/signtool.exe' -print | sort -V | tail -1)"
if [[ ! -x "$signtool" ]]; then
  echo "error: install Windows SDK signing tools on the Windows host" >&2
  exit 1
fi

if [[ "${1:-}" == --check ]]; then
  # Pin a single certificate across both architectures, all DLLs and both NSIS hooks.
  ps=/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe
  # shellcheck disable=SC2016 # PowerShell expands its own variables.
  "$ps" -NoProfile -NonInteractive -Command '
    $ErrorActionPreference = "Stop"
    $now = Get-Date
    $certs = @(Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert | Where-Object {
      $_.Issuer -match "CN=Certum " -and $_.HasPrivateKey -and $_.NotBefore -le $now -and $_.NotAfter -gt $now
    })
    if ($certs.Count -ne 1) {
      [Console]::Error.WriteLine("Expected one valid Certum code signing certificate, found " + $certs.Count + ". Check SimplySign Desktop.")
      exit 1
    }
    $certs[0].Thumbprint
  ' | tr -d '\r'
  exit 0
fi

thumbprint="${1:?missing certificate thumbprint}"
timestamp="${2:?missing timestamp URL}"
file="${3:?missing file to sign}"
[[ "$thumbprint" =~ ^[a-fA-F0-9]{40}$ && -f "$file" ]] || exit 2

# NSIS supplies an extensionless temporary file for its uninstaller. Keep the original intact until verification.
signed="$(mktemp --tmpdir="$(dirname -- "$file")" --suffix=.exe .sign-XXXXXXXX)"
trap 'rm -f -- "$signed"' EXIT
cp --preserve=mode -- "$file" "$signed"
path="$(wslpath -w "$(realpath -- "$signed")")"
"$signtool" sign /sha1 "$thumbprint" /fd SHA256 /tr "$timestamp" /td SHA256 "$path"
"$signtool" verify /pa /tw "$path"
mv -f -- "$signed" "$file"

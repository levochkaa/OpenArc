"""Write GN settings without passing the build host's API key through shell tracing or argv."""

import os
from pathlib import Path
import re
import stat
import sys
import tempfile


def safe_browsing_key():
    override = os.environ.get("OPENARC_GOOGLE_API_KEY_FILE")
    path = Path(override) if override else Path.home() / ".config/openarc-release/google-api-key"
    try:
        info = path.lstat()
    except FileNotFoundError:
        if override:
            raise SystemExit("error: OPENARC_GOOGLE_API_KEY_FILE does not exist")
        print("Safe Browsing: no build key configured")
        return b""
    if not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o077:
        raise SystemExit("error: use a private Google API key file owned by the build user (mode 600)")
    key = path.read_bytes().rstrip(b"\r\n")
    if not re.fullmatch(rb"[A-Za-z0-9_-]+", key):
        raise SystemExit("error: invalid Google API key file")
    print("Safe Browsing: build key configured")
    return b'google_api_key = "' + key + b'"\n'


def configure(args, generate):
    # Incremental builds keep the target and any EXTRA_GN_ARGS chosen at prepare time.
    old = args.read_bytes() if args.exists() else None
    if generate:
        base = sys.stdin.buffer.read()
        if re.search(rb"(?m)^\s*google_api_key\s*=", base):
            raise SystemExit("error: configure google_api_key through the host key file")
    else:
        base = re.sub(rb"(?m)^google_api_key = [^\n]*\n?", b"", old)
    wanted = base.rstrip(b"\n") + b"\n" + safe_browsing_key()
    if old == wanted:
        args.chmod(0o600)
        return
    # Preserve the mtime on a no-op. GN tracks this file to regenerate the build after a change.
    with tempfile.TemporaryDirectory(dir=args.parent) as directory:
        temporary = Path(directory) / args.name
        temporary.write_bytes(wanted)
        temporary.chmod(0o600)
        temporary.replace(args)


if __name__ == "__main__":
    configure(Path(sys.argv[1]), sys.argv[2] == "gen")

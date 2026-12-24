"""Forward the desktop checks to the shell's control file over one SSH connection."""

import errno
import json
from pathlib import Path
import sys
import time


def serve(control: Path, requests, replies) -> None:
    answers = control.with_suffix(".out")
    for request in requests:
        number, line, timeout = json.loads(request)
        with control.open("a", encoding="utf-8") as stream:
            print(line, file=stream)
        deadline = time.monotonic() + timeout
        prefix = f"{number} ".encode()
        reply = None
        while time.monotonic() < deadline:
            try:
                rows = answers.read_bytes().split(b"\n")
            except OSError as error:
                # Reading through /mnt/c while the Windows shell truncates the file can return ENODATA.
                if error.errno not in (errno.ENOENT, errno.ENODATA):
                    raise
                rows = []
            # The shell rewrites the file. Ignore an incomplete last line and older answers.
            row = next((row for row in reversed(rows[:-1]) if row.startswith(prefix)), None)
            if row is not None:
                reply = row[len(prefix):].rstrip(b"\r").decode()
                break
            time.sleep(0.015)
        print(json.dumps(reply), file=replies, flush=True)


if __name__ == "__main__":
    serve(Path(sys.argv[1]), sys.stdin, sys.stdout)

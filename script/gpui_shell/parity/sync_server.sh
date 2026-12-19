#!/usr/bin/env bash
# OpenArc's own sync server (Backend) for the parity steps, on the Linux build host: PostgreSQL on a tmpfs in Docker,
# a mail sink on this machine that keeps the sign-in codes, and the server on 127.0.0.1:47760. Every start begins
# with an empty database, and `stop` removes all of it. parity.py copies Backend/, Core/openarc-sync-protocol/ and
# this script into one folder on the host and runs it there.
#
#   sync_server.sh start    build the server when needed and start it
#   sync_server.sh code     the last sign-in code the server mailed
#   sync_server.sh stop
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")"
# Another check on the same host (script/gpui_shell/linux_headless_check.py) runs a server of its own beside this one:
# its own folder, and these names and ports from its environment.
DATABASE=${OPENARC_SYNC_SERVER_DATABASE:-openarc-parity-sync-pg}
PORT=${OPENARC_SYNC_SERVER_PORT:-47760}
DATABASE_PORT=${OPENARC_SYNC_SERVER_DATABASE_PORT:-55433}
MAIL_PORT=${OPENARC_SYNC_SERVER_MAIL_PORT:-2526}
MAIL_SINK=${OPENARC_SYNC_SERVER_MAIL_SINK:-openarc-parity-mail-sink}

stop() {
  pkill -f "$PWD/Backend/target/debug/openarc-sync-server" || true
  pkill -f "python3 - $MAIL_SINK " || true
  docker rm --force "$DATABASE" >/dev/null 2>&1 || true
}

case "${1:-start}" in
  stop)
    stop
    ;;
  code)
    grep -oE '\b[0-9]{6}\b' mail.log 2>/dev/null | tail -1
    ;;
  start)
    stop
    export PATH="$HOME/.cargo/bin:$PATH"
    (cd Backend && nice cargo build --quiet --bin openarc-sync-server)
    docker run --detach --rm --name "$DATABASE" --publish "127.0.0.1:$DATABASE_PORT:5432" \
      --tmpfs /var/lib/postgresql/data:rw --env POSTGRES_DB=openarc --env POSTGRES_USER=openarc \
      --env POSTGRES_PASSWORD=disposable-parity-password postgres:17 >/dev/null
    for _ in $(seq 60); do
      docker exec "$DATABASE" pg_isready -U openarc -d openarc >/dev/null 2>&1 && break
      sleep 1
    done
    : >mail.log
    # A mail server that takes every message into mail.log.
    setsid nohup python3 - "$MAIL_SINK" "$MAIL_PORT" >mail-sink.log 2>&1 </dev/null <<'PYTHON' &
import socketserver, sys

class Session(socketserver.StreamRequestHandler):
    def handle(self):
        self.wfile.write(b"220 parity\r\n")
        while line := self.rfile.readline():
            command = line.strip().upper()
            if command == b"DATA":
                self.wfile.write(b"354 go on\r\n")
                lines = []
                while (body := self.rfile.readline()) not in (b".\r\n", b".\n", b""):
                    lines.append(body.decode(errors="replace"))
                with open("mail.log", "a") as log:
                    log.write("".join(lines) + "\n----\n")
                self.wfile.write(b"250 kept\r\n")
            elif command == b"QUIT":
                self.wfile.write(b"221 bye\r\n")
                return
            else:
                self.wfile.write(b"250 ok\r\n")

socketserver.ThreadingTCPServer.allow_reuse_address = True
socketserver.ThreadingTCPServer(("127.0.0.1", int(sys.argv[2])), Session).serve_forever()
PYTHON
    # Only what this script sets: the host's own OPENARC_* settings (a real provider's keys) stay out.
    for name in $(env | grep -o '^\(OPENARC\|APPLE\|JWT\|DATABASE\|PG\)[A-Z_]*='); do
      unset "${name%=}"
    done
    export DATABASE_URL="postgres://openarc:disposable-parity-password@127.0.0.1:$DATABASE_PORT/openarc"
    export HOST=127.0.0.1
    export APPLE_CLIENT_ID=com.openarc.parity JWT_SECRET=parity-only-secret-at-least-thirty-two-bytes-long
    export JWT_ISSUER=openarc-parity JWT_AUDIENCE=openarc-parity-clients
    export OPENARC_SMTP_HOST=127.0.0.1 OPENARC_SMTP_PORT=$MAIL_PORT OPENARC_SMTP_SECURITY=none
    export OPENARC_EMAIL_FROM="OpenArc <login@openarc.test>"
    Backend/target/debug/openarc-sync-server migrate >/dev/null
    PORT=$PORT setsid nohup "$PWD/Backend/target/debug/openarc-sync-server" >server.log 2>&1 </dev/null &
    for _ in $(seq 60); do
      curl -sf "http://127.0.0.1:$PORT/v1/auth/providers" >/dev/null && exit 0
      sleep 0.5
    done
    echo "the sync server did not start; see $PWD/server.log" >&2
    exit 1
    ;;
  *)
    echo "usage: sync_server.sh start|code|stop" >&2
    exit 2
    ;;
esac

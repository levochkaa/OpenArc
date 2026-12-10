"""The check's HTTP sign-in endpoint: every address answers 401 with a Basic challenge until a request carries the
test account below, then a page titled "Signed in by HTTP". Serves only the run's loopback, for the check's own
test account; nothing else signs in here."""

import base64
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

USER = "parity-user"
PASSWORD = "parity-pass"
EXPECTED = "Basic " + base64.b64encode(f"{USER}:{PASSWORD}".encode()).decode()


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.headers.get("Authorization") == EXPECTED:
            body = b"<!doctype html><meta charset=utf-8><title>Signed in by HTTP</title><body>Signed in by HTTP</body>"
            self.send_response(200)
        else:
            body = b"<!doctype html><meta charset=utf-8><title>Sign-in needed</title><body>Sign-in needed</body>"
            self.send_response(401)
            self.send_header("WWW-Authenticate", 'Basic realm="OpenArc check"')
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *arguments):
        pass


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()

"""The check's loopback server serves one attachment and asks for HTTP Basic sign-in on all other paths."""

import base64
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

USER = "parity-user"
PASSWORD = "parity-pass"
EXPECTED = "Basic " + base64.b64encode(f"{USER}:{PASSWORD}".encode()).decode()


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        content_type = "text/html; charset=utf-8"
        if self.path == "/direct.txt":
            body = b"OpenArc direct download test\n"
            self.send_response(200)
            content_type = "application/octet-stream"
            self.send_header("Content-Disposition", 'attachment; filename="direct.txt"')
        elif self.headers.get("Authorization") == EXPECTED:
            body = b"<!doctype html><meta charset=utf-8><title>Signed in by HTTP</title><body>Signed in by HTTP</body>"
            self.send_response(200)
        else:
            body = b"<!doctype html><meta charset=utf-8><title>Sign-in needed</title><body>Sign-in needed</body>"
            self.send_response(401)
            self.send_header("WWW-Authenticate", 'Basic realm="OpenArc check"')
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *arguments):
        pass


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()

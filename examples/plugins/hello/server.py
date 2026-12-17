#!/usr/bin/env python3
"""Minimal dhtrawl out-of-process plugin example (Python standard library only)."""

import json
import os
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT = int(os.environ.get("PLUGIN_PORT", "7000"))


class Handler(BaseHTTPRequestHandler):
    def _send(self, status, payload):
        body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path == "/healthz":
            self._send(200, {"status": "ok"})
            return
        if self.path.startswith("/api/hello"):
            self._send(
                200,
                {
                    "message": "hello from dhtrawl plugin",
                    "path": self.path,
                },
            )
            return
        self._send(404, {"error": {"code": "not_found", "message": "not found"}})

    def log_message(self, fmt, *args):
        print(fmt % args, flush=True)


if __name__ == "__main__":
    server = ThreadingHTTPServer(("0.0.0.0", PORT), Handler)
    print(f"plugin-hello listening on :{PORT}", flush=True)
    server.serve_forever()

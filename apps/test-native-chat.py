"""Verify the packaged GUI and real Rust worker using only a local test server."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
import subprocess
import sys
import threading


class Fixture(BaseHTTPRequestHandler):
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if (self.path != "/v1/chat/completions" or
                body["messages"][-1] != {"role": "user", "content": "Test local chat"}):
            self.send_error(400)
            return
        response = {"choices": [{"message": {"role": "assistant", "content": "Fixture reply"}}]}
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(json.dumps(response).encode())
        self.server.received.set()


if __name__ == "__main__":
    command = (["target/HeyMate.app/Contents/MacOS/HeyMate"] if sys.platform == "darwin"
               else [sys.executable, "target/HeyMate-linux/heymate.py"])
    with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
        server.received = threading.Event()
        threading.Thread(target=server.serve_forever, daemon=True).start()
        env = dict(os.environ, HEYMATE_MULLAMA_PORT=str(server.server_port))
        env.pop("HEYMATE_SESSION_KEY", None)
        subprocess.run(command + ["--smoke"], timeout=35, env=env, check=True)
        if not server.received.wait(2):
            raise RuntimeError("Worker did not send a valid request")
        server.shutdown()

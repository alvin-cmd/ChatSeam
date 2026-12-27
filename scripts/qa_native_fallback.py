"""Verify context injection in an isolated Codex profile with a loopback mock.

This tests model context persistence, including across app-server restarts.
Injected history does not create visible native turns. Requires Codex CLI.
"""
import json
from pathlib import Path
import tempfile
import threading
from http.server import ThreadingHTTPServer

from probe import App, Mock, requests


def main():
    mock = ThreadingHTTPServer(("127.0.0.1", 0), Mock)
    threading.Thread(target=mock.serve_forever, daemon=True).start()
    try:
        with tempfile.TemporaryDirectory(prefix="chatseam-fallback-qa-") as temp:
            root = Path(temp)
            home = root / "home"
            home.mkdir()
            (home / "config.toml").write_text(
                'model = "mock-model"\nmodel_provider = "mock"\n'
                '[analytics]\nenabled = false\n'
                '[model_providers.mock]\nname = "Mock"\n'
                f'base_url = "http://127.0.0.1:{mock.server_port}/v1"\n'
                'wire_api = "responses"\nrequires_openai_auth = false\n',
                encoding="utf8",
            )
            app = App(home, root)
            try:
                tid = app.call("thread/start", {
                    "cwd": str(root), "approvalPolicy": "never", "sandbox": "read-only"
                })["thread"]["id"]
                app.call("thread/inject_items", {"threadId": tid, "items": [
                    {"type": "message", "role": "user", "content": [
                        {"type": "input_text", "text": "Synthetic earlier code ZEBRA-827"}
                    ]},
                    {"type": "message", "role": "assistant", "content": [
                        {"type": "output_text", "text": "Acknowledged"}
                    ]},
                ]})
            finally:
                app.close()
            app = App(home, root)
            try:
                app.call("thread/resume", {
                    "threadId": tid, "cwd": str(root),
                    "approvalPolicy": "never", "sandbox": "read-only"
                })
                app.turn(tid, "What code was provided earlier?")
                assert requests and "ZEBRA-827" in json.dumps(requests[-1])
            finally:
                app.close()
        print("PASS: injected context survives app-server restart and reaches the mock model")
    finally:
        mock.shutdown()
        mock.server_close()


if __name__ == "__main__":
    main()

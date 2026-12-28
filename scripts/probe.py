"""Verify native restore and a follow-on turn using disposable profiles and a local mock model.

Requires Python 3, Rust and Codex CLI 0.180.0-alpha.5.1. No login is required.
Run from the repository root with: python scripts/probe.py
"""
import json
import os
from pathlib import Path
import queue
import shutil
import subprocess
import tempfile
import threading
import time
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

requests = []

class Mock(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def reply(self, number):
        return f"Synthetic reply {number}"

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        requests.append(body)
        n = len(requests)
        msg = {"type": "message", "id": f"msg_{n}", "role": "assistant",
               "content": [{"type": "output_text", "text": self.reply(n), "annotations": []}]}
        events = [
            {"type": "response.created", "response": {"id": f"resp_{n}", "status": "in_progress", "output": []}},
            {"type": "response.output_item.done", "output_index": 0, "item": msg},
            {"type": "response.completed", "response": {
                "id": f"resp_{n}", "status": "completed", "output": [msg],
                "usage": {"input_tokens": 10, "output_tokens": 5, "total_tokens": 15,
                          "input_tokens_details": {"cached_tokens": 0}, "output_tokens_details": {"reasoning_tokens": 0}}}},
        ]
        content = "".join("data: " + json.dumps(e) + "\n\n" for e in events).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(content)))
        self.end_headers()
        self.wfile.write(content)


def isolated_env(home):
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(("OPENAI_", "CODEX_", "CHATGPT_", "CHATSEAM_"))}
    env["CODEX_HOME"] = str(home)
    env["CHATSEAM_CHILD"] = "1"
    return env


class App:
    def __init__(self, home, cwd, plugins=False):
        env = isolated_env(home)
        if plugins:
            env.pop("CHATSEAM_CHILD", None)
            env["CHATSEAM_LOOPBACK"] = "0"
            env["CHATSEAM_DATA"] = str(home.parent / "plugin-cache")
        args = [] if plugins else ["--disable", "plugins"]
        self.p = subprocess.Popen(
            [shutil.which("codex"), *args, "app-server", "--listen", "stdio://"],
            cwd=cwd, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL, text=True, encoding="utf8", bufsize=1)
        self.q = queue.Queue()
        self.seq = 0

        def read():
            for line in self.p.stdout:
                try:
                    self.q.put(json.loads(line))
                except json.JSONDecodeError:
                    pass
        threading.Thread(target=read, daemon=True).start()
        self.call("initialize", {"clientInfo": {"name": "chatseam_probe", "version": "1"},
                                 "capabilities": {"experimentalApi": True}})
        self.send({"method": "initialized", "params": {}})

    def send(self, value):
        self.p.stdin.write(json.dumps(value) + "\n")
        self.p.stdin.flush()

    def call(self, method, params):
        self.seq += 1
        seq = self.seq
        self.send({"id": seq, "method": method, "params": params})
        end = time.monotonic() + 45
        while time.monotonic() < end:
            item = self.q.get(timeout=max(0.01, end - time.monotonic()))
            if item.get("id") == seq:
                if "error" in item:
                    raise RuntimeError(f"{method}: {item['error']}")
                return item["result"]
        raise TimeoutError(method)

    def turn(self, tid, prompt):
        self.call("turn/start", {"threadId": tid, "input": [{"type": "text", "text": prompt}]})
        end = time.monotonic() + 45
        while time.monotonic() < end:
            item = self.q.get(timeout=max(0.01, end - time.monotonic()))
            if item.get("method") == "turn/completed":
                if item["params"]["turn"]["status"] != "completed":
                    raise RuntimeError("Mock turn failed")
                return
        raise TimeoutError("turn/completed")

    def close(self):
        self.p.kill()
        self.p.wait()


def main():
    if not shutil.which("codex") or not shutil.which("cargo"):
        raise SystemExit("Install Codex CLI and Rust first.")
    root = Path(__file__).resolve().parents[1]
    subprocess.run(["cargo", "build", "--locked", "--example", "native_probe"], cwd=root, check=True)
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"], cwd=root))
    target = Path(metadata["target_directory"])
    exe = target / "debug" / "examples" / ("native_probe.exe" if os.name == "nt" else "native_probe")
    mock = ThreadingHTTPServer(("127.0.0.1", 0), Mock)
    threading.Thread(target=mock.serve_forever, daemon=True).start()
    try:
        with tempfile.TemporaryDirectory(prefix="chatseam-probe-") as temp:
            base = Path(temp)
            homes = [base / "source", base / "destination"]
            for home in homes:
                home.mkdir()
                (home / "config.toml").write_text(
                    'model = "mock-model"\nmodel_provider = "mock"\n'
                    '[analytics]\nenabled = false\n'
                    '[model_providers.mock]\nname = "Mock"\n'
                    f'base_url = "http://127.0.0.1:{mock.server_port}/v1"\n'
                    'wire_api = "responses"\nrequires_openai_auth = false\n', encoding="utf8")
            app = App(homes[0], base)
            try:
                tid = app.call("thread/start", {"cwd": str(base), "approvalPolicy": "never",
                                                "sandbox": "read-only"})["thread"]["id"]
                app.turn(tid, "Remember the synthetic code ZEBRA-827. API_KEY=synthetic-secret-value")
                app.call("thread/name/set", {"threadId": tid, "name": "Synthetic native test"})
            finally:
                app.close()
            snapshot = base / "snapshot.json"
            subprocess.run([exe, homes[0], "export", snapshot], cwd=root,
                           env=isolated_env(homes[0]), check=True)
            data = json.loads(snapshot.read_text(encoding="utf8"))
            assert "ZEBRA-827" in json.dumps(data["messages"])
            assert "base_instructions" not in snapshot.read_text(encoding="utf8")
            assert "synthetic-secret-value" not in snapshot.read_text(encoding="utf8")
            assert str(base) not in snapshot.read_text(encoding="utf8")
            subprocess.run([exe, homes[1], "import", snapshot, tid, base], cwd=root,
                           env=isolated_env(homes[1]), check=True)
            duplicate = subprocess.run([exe, homes[1], "import", snapshot, tid, base], cwd=root,
                                       env=isolated_env(homes[1]), capture_output=True)
            assert duplicate.returncode != 0, "Existing session must never be replaced"
            copy_id = str(uuid.uuid4())
            copy_result = subprocess.check_output(
                [exe, homes[1], "recover", snapshot, copy_id, base], cwd=root,
                env=isolated_env(homes[1]), text=True)
            assert copy_result.strip().endswith("false"), "Expected native copy"
            app = App(homes[1], base)
            try:
                copy = app.call("thread/read", {"threadId": copy_id, "includeTurns": True})["thread"]
                assert copy["id"] == copy_id and len(copy["turns"]) == 1
                saved = app.call("thread/read", {"threadId": tid, "includeTurns": True})["thread"]
                assert saved["id"] == tid and len(saved["turns"]) == 1
                app.call("thread/name/set", {"threadId": tid, "name": "Synthetic native test"})
                app.call("thread/resume", {"threadId": tid, "cwd": str(base), "approvalPolicy": "never", "sandbox": "read-only"})
                app.turn(tid, "What code did I give you?")
                copy = app.call("thread/read", {"threadId": copy_id, "includeTurns": True})["thread"]
                assert copy["id"] == copy_id and len(copy["turns"]) == 1
                saved = app.call("thread/read", {"threadId": tid, "includeTurns": True})["thread"]
                assert len(saved["turns"]) == 2
                assert "ZEBRA-827" in json.dumps(requests[-1])
            finally:
                app.close()
            before = len(requests)
            seed_output = base / "seed-id.txt"
            seed_env = isolated_env(homes[1])
            seed_env.update({
                "CHATSEAM_PROBE_HOME": str(homes[1]),
                "CHATSEAM_PROBE_CWD": str(base),
                "CHATSEAM_PROBE_SNAPSHOT": str(snapshot),
                "CHATSEAM_PROBE_ID": str(seed_output),
            })
            subprocess.run(
                ["cargo", "test", "--locked", "--example", "native_probe",
                 "native::tests::seed_context_driver", "--", "--ignored", "--exact"],
                cwd=root, env=seed_env, check=True)
            assert len(requests) == before, "Seeding must not call a model"
            seed_id = seed_output.read_text(encoding="utf8")
            app = App(homes[1], base)
            try:
                resumed = app.call("thread/resume", {"threadId": seed_id, "cwd": str(base)})
                assert len(resumed["thread"]["turns"]) == 0
                assert len(requests) == before, "Resuming must not call a model"
                app.turn(seed_id, "What was the code in the recovered context?")
                assert "ZEBRA-827" in json.dumps(requests[-1])
                assert "synthetic-secret-value" not in json.dumps(requests[-1])
            finally:
                app.close()
            legacy = base / "legacy.json"
            legacy.write_text(json.dumps({"native": None, "messages": [
                {"role": "user", "text": "Remember the code ORCHID-314"},
                {"role": "assistant", "text": "Acknowledged"},
                {"role": "user", "text": "A second question. password=synthetic-secret-value"},
                {"role": "assistant", "text": "A second answer"},
            ]}), encoding="utf8")
            recovered_id = str(uuid.uuid4())
            before = len(requests)
            recovered = subprocess.check_output(
                [exe, homes[1], "recover", legacy, recovered_id, base], cwd=root,
                env=isolated_env(homes[1]), text=True)
            assert recovered.strip().endswith("false"), f"Expected native recovery, got {recovered!r}"
            assert len(requests) == before, "Recovery must not call a model"
            app = App(homes[1], base)
            try:
                listed = app.call("thread/list", {"limit": 100})["data"]
                assert any(t["id"] == recovered_id for t in listed), "Recovery must be discoverable"
                saved = app.call("thread/read", {"threadId": recovered_id, "includeTurns": True})["thread"]
                assert len(saved["turns"]) == 2
                assert "synthetic-secret-value" not in json.dumps(saved)
                app.call("thread/resume", {"threadId": recovered_id, "cwd": str(base)})
                app.turn(recovered_id, "What was the original code?")
                assert "ORCHID-314" in json.dumps(requests[-1])
            finally:
                app.close()

            print("PASS: native restore, safe copy, redaction, title, continuation, legacy recovery, and context seeding")
    finally:
        mock.shutdown()
        mock.server_close()


if __name__ == "__main__":
    main()

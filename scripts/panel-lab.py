"""Disposable profiles for the panel test. All requests use the packaged MCP server."""
from contextlib import redirect_stdout
import json
from pathlib import Path
import sys
import tempfile
import threading
import time

from probe import App, Mock, ThreadingHTTPServer, requests
from qa_switch import init_repos
from simulate import Computer, pair, wait, ROOT


def main():
    model = ThreadingHTTPServer(("127.0.0.1", 0), Mock)
    threading.Thread(target=model.serve_forever, daemon=True).start()
    try:
        (ROOT / "target").mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="chatseam-panel-",
                                         ignore_cleanup_errors=True) as d:
            a = Computer(Path(d), "Studio desktop", model)
            b = Computer(Path(d), "Travel laptop", model)
            try:
                init_repos(a, b)
                tid = a.seed("Harbor release notes", "Remember the release name is Harbor.")
                for c in (a, b):
                    c.call("enable", name=c.name)
                with redirect_stdout(sys.stderr):
                    pair(a, b)
                wait(lambda: b.call().get("count") == 1, "destination receipt", 45)
                wait(lambda: not b.call("open", id="t:"+tid)["conversation"]["pending"], "native import", 45)
                project = b.call()["projects"][0]["id"]
                b.call("project", id=project, path=str(b.folder), files=False)
                wait(lambda: a.call()["status"]["state"]=="online", "ready", 45)
                resource = a.rpc("resources/read", {"uri":"ui://chatseam/dashboard"})
                print(json.dumps(resource["contents"][0]["text"]), flush=True)
                for line in sys.stdin:
                    data = json.loads(line)
                    if data.get("verify"):
                        item = b.call()["handoffs"][0]
                        app = App(b.home, b.folder)
                        try:
                            dest = item["threadId"]
                            thread = app.call("thread/resume", {"threadId":dest})["thread"]
                            assert Path(thread["cwd"]).resolve() == b.folder.resolve()
                            app.turn(dest, "What is the release name?")
                            assert "release name is Harbor" in json.dumps(requests[-1])
                        finally:
                            app.close()
                        print('{"verified":true}', flush=True)
                        continue
                    assert data["name"] == "chatseam_action"
                    data["_meta"] = {"threadId":tid}
                    print(json.dumps(a.rpc("tools/call", data)), flush=True)
            finally:
                a.close()
                b.close()
                time.sleep(1)
    finally:
        model.shutdown()
        model.server_close()


if __name__ == "__main__":
    main()

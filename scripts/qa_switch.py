"""Verify device and offline handoffs with disposable Codex profiles and local Git repos.

Usage: python scripts/qa_switch.py [path-to-chatseam.exe]
No external model, real project, or open_prepared action is used.
"""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading
import time

from simulate import Computer, pair, wait, ROOT
from probe import App, Mock, ThreadingHTTPServer, requests


def git(folder, *args):
    return subprocess.check_output(
        ["git", "-C", str(folder), "-c", "user.name=ChatSeam QA",
         "-c", "user.email=qa@example.invalid", "-c", "core.autocrlf=false", *args],
        text=True, encoding="utf8", stderr=subprocess.PIPE,
    ).strip()


def init_repos(a, b):
    # Both folders are newly created under a temporary test directory.
    git(a.folder, "init", "-b", "main")
    (a.folder / "source.txt").write_text("committed baseline\n", encoding="utf8")
    git(a.folder, "add", "source.txt")
    git(a.folder, "commit", "-m", "Synthetic baseline")
    git(b.folder, "clone", "--no-hardlinks", str(a.folder), ".")
    # The remote is an inert identity string. No command contacts it.
    git(a.folder, "remote", "add", "origin", "https://example.invalid/qa/harbor.git")
    git(b.folder, "remote", "set-url", "origin", "https://example.invalid/qa/harbor.git")
    assert git(a.folder, "rev-parse", "HEAD") == git(b.folder, "rev-parse", "HEAD")


def check(computer, key, target):
    return computer.call("handoff_check", id=key, target=target)["handoff"]


def settled(computer, key, target):
    def poll():
        result = check(computer, key, target)
        status = result.get("status", "")
        return result if status and status not in ("checking", "pending", "queued", "preparing") else False
    return wait(poll, "handoff check", 60)


def ready(computer, key, target):
    return wait(lambda: (r if (r := check(computer, key, target)).get("status") == "ready"
                          and not r.get("dirty") and not r.get("differences") else False),
                "clean handoff ready", 75)


def prepared(computer, key, target):
    computer.call("handoff_prepare", id=key, target=target)
    return wait(lambda: (r if (r := check(computer, key, target)).get("status") == "prepared" else False),
                "handoff prepared", 90)


def exercise(a, b):
    init_repos(a, b)
    tid = a.seed("Switch test", "Remember the synthetic handoff marker SWITCH-741")
    key = "t:" + tid
    for c in (a, b):
        c.call("enable", name=c.name)
    pair(a, b)
    wait(lambda: b.call().get("count") == 1, "received conversation", 60)
    wait(lambda: not b.call("open", id=key)["conversation"]["pending"], "native import", 60)
    mention = a.rpc("tools/call", {"name":"chatseam_mentions", "arguments":{"query":"Laptop"}})
    found = mention["structuredContent"]["items"]
    assert len(found) == 1 and found[0]["name"] == "Laptop"
    target = found[0]["uri"]
    assert target.startswith("chatseam://devices/")
    assert b.call()["device"]["id"] not in json.dumps(found)
    assert a.rpc("resources/read", {"uri":target})["contents"][0]["mimeType"] == "text/plain"

    missing = settled(a, key, target)
    assert missing["status"] != "ready", ("Unmapped project should block handoff", missing)
    project = b.call()["projects"][0]["id"]
    b.call("project", id=project, path=str(b.folder), files=False)
    ready(a, key, target)
    assert not b.call()["settings"]["files"]
    assert not b.call()["projects"][0]["files"]
    print("PASS missing mapping blocked and explicit mapping allowed", flush=True)

    # Worktree changes are reported before a device handoff.
    (a.folder / "source.txt").write_text("uncommitted source change\n", encoding="utf8")
    unshared = a.folder / "unshared-local.txt"
    unshared.write_text("Synthetic local-only file", encoding="utf8")
    dirty = wait(lambda: (r if (r := check(a, key, target)).get("dirty") is True else False),
                 "dirty source warning", 75)
    assert dirty["ready"], dirty
    assert (b.folder / "source.txt").read_text(encoding="utf8").strip() == "committed baseline"
    assert not (b.folder / unshared.name).exists()
    unshared.unlink()
    git(a.folder, "restore", "--", "source.txt")
    # A different committed destination revision must also be detected.
    git(b.folder, "switch", "-c", "qa-diverged")
    (b.folder / "source.txt").write_text("different destination commit\n", encoding="utf8")
    git(b.folder, "add", "source.txt")
    git(b.folder, "commit", "-m", "Synthetic divergence")
    divergent = wait(lambda: (r if (r := check(a, key, target)).get("differences") is True
                               and not r.get("dirty") else False),
                     "different destination revision warning", 75)
    assert divergent["ready"], divergent
    git(b.folder, "switch", "main")
    ready(a, key, target)
    print("PASS dirty worktree and differing revision detected", flush=True)

    result = prepared(a, key, target)
    prepared_id = result["threadId"]
    assert prepared_id
    wait(lambda: any(h.get("threadId") == prepared_id for h in b.call().get("handoffs", [])),
         "destination inbox", 60)
    assert (b.folder / "source.txt").read_text(encoding="utf8").strip() == "committed baseline"
    assert not b.call()["settings"]["files"]
    app = App(b.home, b.folder)
    try:
        thread = app.call("thread/read", {"threadId": prepared_id, "includeTurns": True})["thread"]
        assert Path(thread["cwd"]).resolve() == b.folder.resolve(), thread["cwd"]
        app.call("thread/resume", {"threadId": prepared_id})
        app.turn(prepared_id, "HANDOFF-CONTINUED-532: What was the handoff marker?")
        assert "SWITCH-741" in json.dumps(requests[-1])
        # Issue a LOCAL user command on the verified destination thread through
        # the test client only. No command capability is exposed to paired peers.
        # This app-server method runs outside the sandbox. Never accept peer input,
        # and permit a single exclusive create only in the expected temporary cwd.
        assert b.folder.resolve().is_relative_to((ROOT / "target").resolve())
        rollout, = (b.home / "sessions").rglob(f"rollout-*-{prepared_id}.jsonl")
        assert rollout.samefile(thread["path"])
        offset = rollout.stat().st_size

        # shellCommand acknowledges launch. Killing app-server as soon as the
        # file appears can leave the shell turn marked active on disk.
        def shell_saved():
            with rollout.open("rb") as stream:
                stream.seek(offset)
                lines = stream.read().split(b"\n")[:-1]  # Skip a partial write.
            started = None
            for line in lines:
                row = json.loads(line)
                if row.get("type") != "event_msg":
                    continue
                event = row["payload"]
                if event["type"] == "task_started":
                    started = event
                elif started and event.get("turn_id") == started.get("turn_id"):
                    if event["type"] == "task_complete":
                        return True
                    if event["type"] in ("turn_aborted", "task_aborted"):
                        raise AssertionError("Destination shell turn aborted")
            return False

        digest = hashlib.sha256(os.fsencode(str(b.folder.resolve()))).hexdigest()
        command = ('python -I -c "import hashlib, os, pathlib; '
                   'p=pathlib.Path.cwd().resolve(); '
                   f'assert hashlib.sha256(os.fsencode(str(p))).hexdigest()==\'{digest}\'; '
                   'p.joinpath(\'qa-device-proof.txt\').open(\'x\').write(\'local-only\')"')
        app.call("thread/shellCommand", {"threadId":prepared_id, "command":command, "timeoutMs":10000})
        proof = b.folder / "qa-device-proof.txt"
        wait(lambda: proof.exists() and proof.read_text() == "local-only", "destination write", 20)
        wait(shell_saved, "Codex to persist the destination shell turn", 20)
        assert not (a.folder / proof.name).exists()
        print("PASS destination-local Codex shell wrote only in the selected workspace", flush=True)
    finally:
        app.close()
    print("PASS prepared destination, native working directory and continued model context", flush=True)

    # The local path must work without the original computer being online.
    a.close()
    wait(lambda: not (a.data / "control").exists(), "source helper shutdown", 20)
    wait(lambda: any(t["id"] == "t:" + prepared_id for t in b.call("browse")["conversations"]),
         "prepared conversation indexed", 60)
    wait(lambda: "HANDOFF-CONTINUED-532" in json.dumps(
        b.call("open", id="t:" + prepared_id)["conversation"]["messages"]),
         "continued conversation indexed", 60)
    wait(lambda: check(b, "t:" + prepared_id, "local")["status"] == "ready",
         "offline local readiness", 60)
    local_result = prepared(b, "t:" + prepared_id, "local")
    assert local_result.get("threadId"), local_result
    app = App(b.home, b.folder)
    try:
        local_id = local_result["threadId"]
        resumed = app.call("thread/resume", {"threadId":local_id})["thread"]
        assert Path(resumed["cwd"]).resolve() == b.folder.resolve()
        app.turn(local_id, "Continue this work after the other computer shut down.")
        assert "HANDOFF-CONTINUED-532" in json.dumps(requests[-1])
        assert "SWITCH-741" in json.dumps(requests[-1])
    finally:
        app.close()
    print("PASS local handoff and subsequent turn with source MCP and helper shut down", flush=True)


def main():
    model = ThreadingHTTPServer(("127.0.0.1", 0), Mock)
    threading.Thread(target=model.serve_forever, daemon=True).start()
    try:
        (ROOT / "target").mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="chatseam-switch-",
                                         ignore_cleanup_errors=True) as temp:
            a = Computer(Path(temp), "Desktop", model)
            b = Computer(Path(temp), "Laptop", model)
            try:
                exercise(a, b)
            finally:
                for computer in (a, b):
                    try:
                        computer.close()
                    except Exception as exc:
                        print("Cleanup:", exc, flush=True)
                time.sleep(1)
    finally:
        model.shutdown()
        model.server_close()


if __name__ == "__main__":
    main()

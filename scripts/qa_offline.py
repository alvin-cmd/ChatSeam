"""Exercise native offline edits, metadata, restart and uniqueness in disposable profiles.

Usage: python scripts/qa_offline.py [path-to-chatseam.exe]
Uses loopback only and a local mock model. Requires Codex CLI.
"""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading
import time

from simulate import Computer, pair, wait, ROOT
from probe import App, Mock, ThreadingHTTPServer, requests


def run_turn(computer, thread, prompt):
    app = App(computer.home, computer.folder)
    try:
        app.call("thread/resume", {
            "threadId": thread, "cwd": str(computer.folder),
            "approvalPolicy": "never", "sandbox": "read-only"
        })
        app.turn(thread, prompt)
    finally:
        app.close()


def native(computer, method, params):
    app = App(computer.home, computer.folder)
    try:
        return app.call(method, params)
    finally:
        app.close()


def kill_helper(computer):
    if os.name != "nt":
        return False
    # Match the exact disposable data directory and helper executable.
    env = os.environ.copy()
    env["CHATSEAM_QA_KILL_DIR"] = str(computer.data.resolve())
    command = r"""
$ErrorActionPreference = 'Stop'
$root = $env:CHATSEAM_QA_KILL_DIR
$items = @(Get-CimInstance Win32_Process | Where-Object {
    $_.ExecutablePath -and
    [IO.Path]::GetDirectoryName($_.ExecutablePath) -eq $root -and
    [IO.Path]::GetFileName($_.ExecutablePath) -like 'helper-*.exe'
})
if ($items.Count -ne 1) { throw "Expected one disposable helper, got $($items.Count)" }
Stop-Process -Id $items[0].ProcessId -Force
"""
    subprocess.run(["powershell", "-NoProfile", "-NonInteractive", "-Command", command],
                   env=env, check=True, capture_output=True)
    return True


def exercise(a, b):
    # Same title and project name, independently created on both computers.
    first = a.seed("Shared title", "Original synthetic marker ORIGINAL-810")
    second = b.seed("Shared title", "Independent synthetic marker UNIQUE-920")
    assert first != second
    for c in (a, b):
        c.call("enable", name=c.name)
    pair(a, b)
    key1, key2 = "t:" + first, "t:" + second
    for c in (a, b):
        wait(lambda c=c: c.call().get("count") == 2, f"{c.name} unique conversations", 60)
        for key in (key1, key2):
            wait(lambda c=c, key=key: not c.call("open", id=key)["conversation"]["pending"],
                 f"{c.name} native import {key}", 60)
    print("PASS independent same-title conversations retained without duplicate IDs", flush=True)

    a.call("pause", value=True)
    run_turn(a, first, "Desktop offline change LEFT-103")
    run_turn(b, first, "Laptop offline change RIGHT-204")
    time.sleep(2)
    a.call("pause", value=False)
    conflicts = wait(
        lambda: [x for x in a.call()["conflicts"] if x["id"] == key1],
        "simultaneous conversation conflict", 60,
    )
    left = native(a, "thread/read", {"threadId": first, "includeTurns": True})["thread"]
    right = native(b, "thread/read", {"threadId": first, "includeTurns": True})["thread"]
    assert "LEFT-103" in json.dumps(left) and "RIGHT-204" in json.dumps(right)
    assert len(left["turns"]) == 2 and len(right["turns"]) == 2
    assert a.call("versions", id=key1)["versions"]
    compare = a.call("versions", id=key1, version="compare")["comparison"]
    assert "LEFT-103" in compare["local"]["excerpt"] and "RIGHT-204" in compare["remote"]["excerpt"]
    a.call("resolve", id=conflicts[0]["id"], choice="remote", version=compare["revision"])
    wait(lambda: not [x for x in a.call()["conflicts"] if x["id"] == key1],
         "resolved conversation conflict", 60)
    print("PASS simultaneous native edits preserved, conflict and recovery versions", flush=True)

    # Move the second conversation to the built-in Pinned section, then archive it.
    sections = native(a, "threadSection/list", {})["data"]
    pin = next(s["id"] for s in sections if s["name"] == "Pinned")
    native(a, "thread/section/move", {"threadId": second, "sectionId": pin})
    wait(lambda: any(t["id"] == key2 and t["pinned"] for t in b.call("browse")["conversations"]),
         "pin metadata", 60)
    native(a, "thread/archive", {"threadId": second})
    wait(lambda: any(t["id"] == key2 and t["archived"] for t in b.call("browse")["conversations"]),
         "archive metadata", 60)
    wait(lambda: not b.call("open", id=key2)["conversation"]["pending"],
         "native archive projection", 60)
    archived = native(b, "thread/list", {"archived": True, "limit": 100})["data"]
    assert any(t["id"] == second for t in archived), archived
    print("PASS pin and archive metadata, native archived listing", flush=True)

    fork = native(a, "thread/fork", {
        "threadId": first, "cwd": str(a.folder),
        "approvalPolicy": "never", "sandbox": "read-only"
    })["thread"]
    fork_id = fork["id"]
    assert fork_id != first and fork["forkedFromId"] == first, fork
    # Codex may defer materializing a fork until its first turn.
    run_turn(a, fork_id, "Fork-only synthetic change FORK-305")
    fork_key = "t:" + fork_id
    wait(lambda: any(t["id"] == fork_key for t in b.call("browse")["conversations"]),
         "fork synchronization", 60)
    fork_chat = b.call("open", id=fork_key)["conversation"]
    assert "FORK-305" in json.dumps(fork_chat)
    wait(lambda: not b.call("open", id=fork_key)["conversation"]["pending"],
         "native fork projection", 60)
    native_fork = native(b, "thread/read", {"threadId": fork_id, "includeTurns": True})["thread"]
    print("PASS fork retained as a distinct conversation; native lineage:",
          native_fork.get("forkedFromId"), flush=True)
    if kill_helper(a):
        state = a.call()
        assert state["status"]["enabled"] and state["devices"], state
        wait(lambda: a.call()["status"]["lastSync"], "restarted helper", 60)
        print("PASS unexpected helper termination and restart with trust preserved", flush=True)


def main():
    model = ThreadingHTTPServer(("127.0.0.1", 0), Mock)
    threading.Thread(target=model.serve_forever, daemon=True).start()
    try:
        (ROOT / "target").mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="chatseam-offline-",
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

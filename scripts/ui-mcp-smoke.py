"""Exercise the real MCP server with a disposable Codex profile and loopback networking.

Build ChatSeam first and have the Codex CLI on PATH. Pass the binary path as the
first argument to test a release build.
"""
import json
import os
import queue
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

root = Path(__file__).resolve().parent.parent
binary = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else (
    root / "target" / "debug" / ("chatseam.exe" if os.name == "nt" else "chatseam")
)
base = Path(tempfile.mkdtemp(prefix="chatseam-mcp-test-"))
home = base / "codex"
home.mkdir()
env = os.environ.copy()
for key in list(env):
    if key.startswith(("OPENAI_", "CODEX_", "CHATGPT_", "CHATSEAM_")):
        del env[key]
env.update(CODEX_HOME=str(home), CHATSEAM_DATA=str(base / "data"), CHATSEAM_LOOPBACK="0")
p = subprocess.Popen(
    [str(binary), "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
    stderr=subprocess.PIPE, env=env, text=True, encoding="utf-8", bufsize=1,
)
q = queue.Queue()

def read():
    for line in p.stdout:
        try:
            q.put(json.loads(line))
        except ValueError as exc:
            q.put({"parseError": str(exc)})

threading.Thread(target=read, daemon=True).start()
n = 0

def rpc(method, params=None):
    global n
    n += 1
    p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": n, "method": method, "params": params or {}}) + "\n")
    p.stdin.flush()
    reply = q.get(timeout=90)
    if reply.get("method") == "elicitation/create":
        assert method == "tools/call" and params["arguments"]["action"] == "enable"
        assert not reply["params"]["requestedSchema"]["properties"]["confirm"]["default"]
        decision = "accept" if allow_setup else "decline"
        p.stdin.write(json.dumps({"jsonrpc":"2.0","id":reply["id"],
            "result":{"action":decision,"content":{"confirm":allow_setup}}}) + "\n")
        p.stdin.flush()
        reply = q.get(timeout=90)
    assert reply.get("id") == n, reply
    assert "error" not in reply, reply
    return reply["result"]

def action(a, **kwargs):
    result = rpc("tools/call", {"name": "chatseam_action", "arguments": {"action": a, **kwargs}})
    assert not result.get("isError"), result
    return result["structuredContent"]

enabled = False
try:
    allow_setup = False
    init = rpc("initialize", {"protocolVersion": "2025-11-25", "capabilities": {"elicitation":{"form":{}}}, "clientInfo": {"name": "chatseam-test", "version": "1"}})
    tools = rpc("tools/list")
    caps = init["capabilities"]["experimental"]
    read = caps["openai/settings"]["readTool"]
    update = caps["openai/settings"]["updateTool"]
    search = caps["openai/mentions"]["searchTool"]
    assert {t["name"] for t in tools["tools"]} == {"chatseam_dashboard", "chatseam_action",read,update,search}
    def extension(name, **args):
        return rpc("tools/call", {"name":name, "arguments":args})["structuredContent"]
    assert not extension(read)["values"]
    home_link = extension(search, query="@ChatSeam")["items"][0]
    assert home_link["uri"] == "chatseam://help/devices"
    assert "dashboard" in rpc("resources/read", {"uri":home_link["uri"]})["contents"][0]["text"]
    resource = rpc("resources/read", {"uri": "ui://chatseam/dashboard"})
    assert "ui/initialize" in resource["contents"][0]["text"]
    assert action("status")["status"]["enabled"] is False
    cancelled = rpc("tools/call", {"name":"chatseam_action", "arguments":{"action":"enable","name":"QA disposable"}})
    assert cancelled["isError"] and not (base / "data").exists()
    assert action("status")["status"]["enabled"] is False
    allow_setup = True
    result = action("enable", name="QA disposable")
    enabled = True
    assert result["status"]["enabled"] and result["device"]["name"] == "QA disposable", result
    assert action("browse", query="synthetic")["conversations"] == []
    assert extension(read)["values"]["files"] is False
    assert extension(update, set={"attachments":False})["values"]["attachments"] is False
    assert action("status")["settings"]["attachments"] is False
    assert action("settings", settings={"attachments": True})["settings"]["attachments"] is True
    assert extension(read)["values"]["attachments"] is True
    assert rpc("tools/call", {"name":update,"arguments":{"set":{"paused":True}}})["isError"]
    assert action("pause", value=True)["status"]["paused"] is True
    assert action("pause", value=False)["status"]["paused"] is False
    assert action("disable")["status"]["enabled"] is False
    enabled = False
    print("MCP smoke passed using a disposable profile")
finally:
    if enabled and p.poll() is None:
        try:
            action("disable")
        except Exception:
            pass
    p.stdin.close()
    try:
        p.wait(timeout=10)
    except subprocess.TimeoutExpired:
        p.kill()
        p.wait()
    for _ in range(10):
        shutil.rmtree(base, ignore_errors=True)
        if not base.exists():
            break
        time.sleep(0.5)
    if base.exists():
        print(f"Disposable files remain at {base}", file=sys.stderr)

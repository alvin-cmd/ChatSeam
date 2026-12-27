"""Check the exact panel and extension registration without enabling ChatSeam or needing Codex."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from probe import isolated_env

root = Path(__file__).resolve().parents[1]
exe = root / "plugin/bin/chatseam.exe"
panel = (root / "plugin/ui/dashboard.html").read_bytes()
version = json.loads((root / "plugin/plugin.json").read_text(encoding="utf-8"))["version"]
binary = exe.read_bytes()
assert panel in binary, "Bundled panel is stale. Rebuild ChatSeam."
if "--built" not in sys.argv:
    expected = sha256(binary).hexdigest() + "  plugin/bin/chatseam.exe"
    assert expected in (root / "docs/verification.md").read_text(encoding="utf-8"), "Update the release digest"
    print("PASS committed executable digest and embedded panel bytes")
else:
    with tempfile.TemporaryDirectory(prefix="chatseam-bundle-") as folder:
        home = Path(folder)
        (home / "profile").mkdir()
        env = isolated_env(home / "profile")
        env["CHATSEAM_DATA"] = str(home / "disabled")
        env["CHATSEAM_LOOPBACK"] = "0"
        calls = [
            ("initialize", {"protocolVersion":"2025-11-25","capabilities":{},
                            "clientInfo":{"name":"chatseam-bundle","version":"1"}}),
            ("tools/list", {}),
            ("resources/read", {"uri":"ui://chatseam/dashboard"}),
            ("tools/call", {"name":"chatseam_dashboard","arguments":{}}),
        ]
        lines = [json.dumps({"id":i,"jsonrpc":"2.0","method":method,"params":params})
                 for i,(method,params) in enumerate(calls,1)]
        out = subprocess.check_output([exe,"mcp"], input="\n".join(lines)+"\n", cwd=home, env=env,
                                      encoding="utf-8", timeout=15)
        init,tools,resource,status = [json.loads(row)["result"] for row in out.splitlines()]
        assert init["serverInfo"]["version"] == version
        caps = init["capabilities"]["experimental"]
        names = {t["name"] for t in tools["tools"]}
        assert {caps["openai/settings"]["readTool"],caps["openai/settings"]["updateTool"],
                caps["openai/mentions"]["searchTool"],"chatseam_dashboard","chatseam_action"} == names
        assert resource["contents"][0]["text"].encode("utf-8") == panel
        assert status["structuredContent"]["status"]["enabled"] is False
        assert not (home / "disabled").exists()
        print("PASS rebuilt MCP server, extension registrations, panel response and disabled first run")

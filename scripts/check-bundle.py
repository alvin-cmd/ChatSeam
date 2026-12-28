"""Check the exact panel and extension registration without enabling ChatSeam or needing Codex."""
from base64 import b64decode
from hashlib import sha256
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from probe import isolated_env

root = Path(__file__).resolve().parents[1]
exe = root / "plugin/bin/chatseam.exe"
panel = (root / "plugin/ui/dashboard.html").read_bytes()
manifest = json.loads((root / "plugin/plugin.json").read_text(encoding="utf-8"))
version = manifest["version"]
assert "onboardingSkill" not in manifest["extensions"]["com.openai"], "Keep first run inside the dashboard"
previews = manifest["extensions"]["com.openai"]["interface"]["screenshots"]
assert len(previews) == 2
for asset in previews:
    preview = (root / "plugin" / asset).read_bytes()
    assert preview.startswith(b"\x89PNG\r\n\x1a\n") and int.from_bytes(preview[16:20], "big") >= 900, asset
for document in (root / "README.md", *sorted((root / "docs").glob("*.md"))):
    source = document.read_text(encoding="utf-8")
    for link in re.findall(r'(?:\]\(|(?:href|src|srcset)=")([^")\s]+)', source):
        relative = link.split("#", 1)[0]
        if relative and "://" not in relative:
            assert (document.parent / relative).is_file(), f"Broken link in {document.name}: {link}"
print("PASS packaged preview images and local documentation links")
icons = {theme: (root / f"plugin/assets/sidebar-{theme}.png").read_bytes() for theme in ("light", "dark")}
binary = exe.read_bytes()
assert panel in binary, "Bundled panel is stale. Rebuild ChatSeam."
assert all(data in binary for data in icons.values()), "Bundled icons are stale. Rebuild ChatSeam."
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
        dashboard = next(t for t in tools["tools"] if t["name"] == "chatseam_dashboard")
        meta = dashboard["_meta"]
        assert {e["type"] for e in meta["openai/ui"]["entrypoints"]} == {"global","thread"}
        assert meta["ui"]["resourceUri"] == resource["contents"][0]["uri"]
        assert dashboard["icons"] == init["serverInfo"]["icons"]
        assert {i["theme"] for i in dashboard["icons"]} == icons.keys()
        for icon in dashboard["icons"]:
            assert icon["mimeType"] == "image/png" and icon["sizes"] == ["64x64"]
            prefix, payload = icon["src"].split(",", 1)
            assert prefix == "data:image/png;base64"
            assert b64decode(payload, validate=True) == icons[icon["theme"]]
        print("PASS global and thread dashboard registration with embedded light and dark icons")
        caps = init["capabilities"]["experimental"]
        names = {t["name"] for t in tools["tools"]}
        assert {caps["openai/settings"]["readTool"],caps["openai/settings"]["updateTool"],
                caps["openai/mentions"]["searchTool"],"chatseam_dashboard","chatseam_action"} == names
        assert resource["contents"][0]["text"].encode("utf-8") == panel
        assert status["structuredContent"]["status"]["enabled"] is False
        assert not (home / "disabled").exists()
        print("PASS rebuilt MCP server, extension registrations, panel response and disabled first run")

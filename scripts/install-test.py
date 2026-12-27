"""Exercise Codex marketplace, MCP tools, UI resource, refresh and removal in a private temporary home."""
from pathlib import Path
import json
import subprocess
import sys
import tempfile
import time
from probe import App, isolated_env

root=Path(__file__).resolve().parents[1]
source="alvin-cmd/ChatSeam" if "--github" in sys.argv else str(root)

with tempfile.TemporaryDirectory(prefix="chatseam-install-",ignore_cleanup_errors=True) as temp:
    d=Path(temp)
    home=d/"codex"
    home.mkdir()
    env=isolated_env(home)
    env.update(GIT_TERMINAL_PROMPT="0",GCM_INTERACTIVE="Never", CHATSEAM_LOOPBACK="0",
               CHATSEAM_DATA=str(d/"plugin-cache"))
    def cli(*args):
        p=subprocess.run(["codex","plugin",*args,"--json"],env=env,cwd=d,capture_output=True,
                         encoding="utf-8",timeout=120)
        if p.returncode:raise RuntimeError(f"codex plugin {args}: {p.stderr.strip()[:500]}")
        return json.loads(p.stdout)

    registered=cli("marketplace","add",source)
    assert registered["marketplaceName"]=="chatseam"
    installed=cli("add","chatseam@chatseam")
    print("PASS",source,"installation",installed["version"],flush=True)
    path=Path(installed["installedPath"])
    assert path.is_relative_to(home)
    assert (path/"bin/chatseam.exe").read_bytes()==(root/"plugin/bin/chatseam.exe").read_bytes()
    assert any(x["pluginId"]=="chatseam@chatseam" and x["enabled"] for x in cli("list")["installed"])
    app=App(home,d,plugins=True)
    try:
        thread=app.call("thread/start",dict(cwd=str(d),approvalPolicy="never",sandbox="read-only"))["thread"]
        t=thread["id"]
        servers=app.call("mcpServerStatus/list",dict(threadId=t))["data"]
        seam=next(s for s in servers if s["pluginId"]=="chatseam@chatseam")
        assert "chatseam_dashboard" in seam["tools"] and "chatseam_action" in seam["tools"],seam
        args=dict(server=seam["name"],threadId=t)
        status=app.call("mcpServer/tool/call",dict(**args,tool="chatseam_dashboard",arguments={}))
        assert status["structuredContent"]["status"]["enabled"] is False
        assert status["structuredContent"]["currentThreadId"]==t
        prefs=app.call("mcpServer/tool/call",dict(**args,tool="chatseam_settings_read",arguments={}))
        assert prefs["structuredContent"]["layout"][0]["items"][0]["tool"]=="chatseam_dashboard"
        mention=app.call("mcpServer/tool/call",dict(**args,tool="chatseam_mentions",arguments={"query":"@ChatSeam"}))
        ref=mention["structuredContent"]["items"][0]["uri"]
        assert ref=="chatseam://help/devices"
        link=app.call("mcpServer/resource/read",dict(**args,uri=ref))["contents"][0]
        assert link["mimeType"]=="text/plain" and "dashboard" in link["text"]
        print("PASS native settings schema, mention lookup and resource read through app-server",flush=True)
        ui=app.call("mcpServer/resource/read",dict(**args,uri="ui://chatseam/dashboard"))["contents"][0]
        assert ui["mimeType"]=="text/html;profile=mcp-app" and "ui/initialize" in ui["text"]
        print("PASS native Codex app-server MCP connection, originating thread ID, dashboard call, HTML resource",flush=True)
    finally:
        app.close()
    time.sleep(.5)
    if "--github" in sys.argv:
        cli("marketplace","upgrade","chatseam")
        print("PASS Git marketplace upgrade",flush=True)
    cli("remove","chatseam@chatseam")
    cli("marketplace","remove","chatseam")
    assert not path.exists()
    assert not any(x["pluginId"]=="chatseam@chatseam" for x in cli("list")["installed"])
    assert not (d/"plugin-cache").exists()
    print("PASS clean removal without background onboarding",flush=True)

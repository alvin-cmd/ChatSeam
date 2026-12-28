"""Exercise Codex marketplace, MCP tools, UI resource, refresh and removal in a private temporary home."""
from pathlib import Path
import json
from base64 import b64decode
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

    # Follow the desktop's Add marketplace and + actions in the same process,
    # without starting a conversation, invoking a skill or restarting Codex.
    app=App(home,d,plugins=True)
    try:
        reg=app.call("marketplace/add",dict(source=source))
        assert reg["marketplaceName"]=="chatseam" and not reg["alreadyAdded"]
        markets=app.call("plugin/list",dict(marketplaceKinds=["local"]))["marketplaces"]
        catalog=next(m for m in markets if m["name"]=="chatseam")
        args=dict(marketplacePath=catalog["path"],pluginName="chatseam")
        before=app.call("plugin/read",args)["plugin"]["summary"]
        assert not before["installed"] and len(before["interface"]["screenshots"])==2
        added=app.call("plugin/install",args)
        assert not added["appsNeedingAuth"]
        after=app.call("plugin/read",args)["plugin"]["summary"]
        assert after["installed"] and after["enabled"]
        servers=app.call("mcpServerStatus/list",dict(detail="toolsAndAuthOnly",limit=100,cursor=None))["data"]
        seam=next(s for s in servers if s["pluginId"]=="chatseam@chatseam")
        assert seam["serverInfo"]["version"]==after["localVersion"]
        dashboard=seam["tools"]["chatseam_dashboard"]
        assert {"type":"global"} in dashboard["_meta"]["openai/ui"]["entrypoints"]
        assert not (d/"plugin-cache").exists()
        print("PASS app-server marketplace install and dashboard discovery without a chat",flush=True)
    finally:
        app.close()
    cli("remove","chatseam@chatseam")
    cli("marketplace","remove","chatseam")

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
        # Exercise the desktop's unscoped catalog request before starting any thread.
        servers=app.call("mcpServerStatus/list",dict(detail="toolsAndAuthOnly",limit=100,cursor=None))["data"]
        cold=next(s for s in servers if s["pluginId"]=="chatseam@chatseam")
        dashboard=cold["tools"]["chatseam_dashboard"]
        assert dashboard["title"]=="ChatSeam"
        assert {"type":"global"} in dashboard["_meta"]["openai/ui"]["entrypoints"]
        assert dashboard["icons"]==cold["serverInfo"]["icons"]
        assert {i["theme"] for i in dashboard["icons"]}=={"light","dark"}
        for icon in dashboard["icons"]:
            data=b64decode(icon["src"].split(",",1)[1],validate=True)
            assert data==(root/f"plugin/assets/sidebar-{icon['theme']}.png").read_bytes()
        uri=dashboard["_meta"]["ui"]["resourceUri"]
        cold_ui=app.call("mcpServer/resource/read",dict(server=cold["name"],uri=uri))["contents"][0]
        assert cold_ui["text"]==(root/"plugin/ui/dashboard.html").read_bytes().decode("utf-8")
        markets=app.call("plugin/list",dict(marketplaceKinds=["local"]))["marketplaces"]
        catalog=next(m for m in markets if m["name"]=="chatseam")
        detail=app.call("plugin/read",dict(marketplacePath=catalog["path"],pluginName="chatseam"))["plugin"]
        assert not detail.get("onboardingSkill") and any(s["enabled"] for s in detail["skills"])
        previews=detail["summary"]["interface"]["screenshots"]
        assert [Path(f).name for f in previews]==["overview.png","devices.png"],previews
        assert all(Path(f).read_bytes()==(root/"plugin/assets"/Path(f).name).read_bytes() for f in previews)
        print("PASS both dark previews exposed through the Codex plugin listing",flush=True)
        assert not (d/"plugin-cache").exists()
        print("PASS global discovery, themed icons and panel read before the first chat",flush=True)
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

    # Test the installer and a repeat run. Never dispatch a desktop URI outside this profile.
    for attempt in range(2):
        setup=["pwsh","-NoProfile","-NonInteractive","-File",str(root/"scripts/install.ps1"),"-NoOpen"]
        if "--github" not in sys.argv:
            setup.append("-Local")
        result=subprocess.run(setup,env=env,cwd=d,capture_output=True,timeout=120)
        assert result.returncode==0,result.stderr.decode(errors="replace")[-800:]
        if attempt:
            assert b"is up to date" in result.stdout, "Do not replace a running copy of the same version"
        assert b"codex://plugins/chatseam@chatseam/app/chatseam_dashboard?path=%2F" in result.stdout
        assert path.exists() and not (d/"plugin-cache").exists()
    cli("remove","chatseam@chatseam")
    cli("marketplace","remove","chatseam")
    print("PASS PowerShell install and update with dashboard URL, launch suppressed",flush=True)

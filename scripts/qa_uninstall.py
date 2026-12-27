"""Exercise opt-in, service shutdown, package removal and explicit data erasure."""
import json
import subprocess
import tempfile
from pathlib import Path
from probe import isolated_env

root=Path(__file__).resolve().parents[1]
(root/"target").mkdir(exist_ok=True)
with tempfile.TemporaryDirectory(dir=root/"target",prefix="chatseam-removal-",ignore_cleanup_errors=True) as d:
    base=Path(d)
    home=base/"profile"
    home.mkdir()
    (home/"config.toml").write_text("[analytics]\nenabled = false\n", encoding="utf-8")
    local=base/"local"
    local.mkdir()
    env=isolated_env(home)
    env.pop("CHATSEAM_CHILD",None)
    env.update(LOCALAPPDATA=str(local),CHATSEAM_LOOPBACK="0")
    def run(*cmd):
        return subprocess.check_output(cmd,cwd=base,env=env,encoding="utf-8",timeout=60)
    run("codex","plugin","marketplace","add",str(root),"--json")
    installed=json.loads(run("codex","plugin","add","chatseam@chatseam","--json"))
    plugin=Path(installed["installedPath"])
    assert plugin.is_relative_to(home)
    message={"id":1,"jsonrpc":"2.0","method":"tools/call",
        "params":{"name":"chatseam_action","arguments":{"action":"enable","name":"Removal test"}}}
    out=subprocess.check_output([plugin/"bin/chatseam.exe","mcp"],cwd=base,env=env,encoding="utf-8",
                                input=json.dumps(message)+"\n",timeout=60)
    assert json.loads(out)["result"]["structuredContent"]["status"]["enabled"]
    profiles=list((local/"ChatSeam").glob("*/settings.json"))
    assert len(profiles)==1 and (profiles[0].parent/"identity").exists()
    print(run("pwsh.exe","-NoProfile","-NonInteractive","-File",str(root/"scripts/uninstall.ps1"),"-EraseData"))
    assert not profiles[0].parent.exists()
    assert not plugin.exists() and (home/"config.toml").exists()
    assert "chatseam" not in run("codex","plugin","marketplace","list","--json").lower().replace(str(base).lower(),"").replace(str(base).lower().replace("\\","\\\\"),"")
    print("PASS complete helper, trust and profile removal with Codex profile preserved")

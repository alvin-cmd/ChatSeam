"""Exercise the packaged MCP server, two background helpers and two isolated Codex profiles.

The only model endpoint is a temporary HTTP server on 127.0.0.1. No discovery, real
files, external authentication, or signed-in Codex home is involved.
"""
from pathlib import Path
import json
import os
import socket
import subprocess
import sys
import tempfile
import threading
import time
from probe import App, Mock, ThreadingHTTPServer, isolated_env, requests

ROOT = Path(__file__).resolve().parents[1]
BINARY = Path(sys.argv[1]).resolve() if len(sys.argv)>1 else ROOT / "target/debug/chatseam.exe"

def port():
    with socket.socket() as s:
        s.bind(("127.0.0.1",0))
        return s.getsockname()[1]

def wait(check, why, timeout=30):
    end=time.monotonic()+timeout
    while time.monotonic()<end:
        result=check()
        if result:
            return result
        time.sleep(.25)
    raise AssertionError(f"Timeout waiting for {why}")

class Computer:
    def __init__(self, base, name, model):
        self.home=base/name/"profile"
        self.data=base/name/"data"
        self.home.mkdir(parents=True)
        self.name=name
        self.folder=base/name/"work"/"Harbor"
        self.folder.mkdir(parents=True)
        self.port=port()
        (self.home/"config.toml").write_text(
            'model = "mock-model"\nmodel_provider = "mock"\n'
            '[analytics]\nenabled = false\n'
            '[model_providers.mock]\nname = "Mock"\n'
            f'base_url = "http://127.0.0.1:{model.server_port}/v1"\n'
            'wire_api = "responses"\nrequires_openai_auth = false\n', encoding="utf8")
        self.seq=0
        self.start()
    def start(self):
        env=isolated_env(self.home)
        env.pop("CHATSEAM_CHILD",None)
        env.update(CHATSEAM_LOOPBACK=str(self.port),CHATSEAM_DATA=str(self.data))
        self.proc=subprocess.Popen([BINARY,"mcp"],stdin=subprocess.PIPE,stdout=subprocess.PIPE,
            text=True,encoding="utf-8",cwd=self.home,env=env)
        self.rpc("initialize",{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"sim","version":"1"}})
        names = {t["name"] for t in self.rpc("tools/list",{})["tools"]}
        assert {"chatseam_dashboard","chatseam_action","chatseam_mentions","chatseam_settings_read","chatseam_settings_update"} == names
        assert "ChatSeam" in self.rpc("resources/read",{"uri":"ui://chatseam/dashboard"})["contents"][0]["text"]
    def rpc(self,method,params):
        self.seq+=1
        self.proc.stdin.write(json.dumps(dict(jsonrpc="2.0",id=self.seq,method=method,params=params))+"\n")
        self.proc.stdin.flush()
        result=json.loads(self.proc.stdout.readline())
        assert result["id"]==self.seq,result
        return result["result"]
    def call(self,action="status",**args):
        r=self.rpc("tools/call",dict(name="chatseam_action",arguments=dict(action=action,**args)))
        assert not r.get("isError"),(action,r)
        return r["structuredContent"]
    def seed(self,title,prompt):
        app=App(self.home,self.folder)
        try:
            project=app.call("project/create",dict(name="Harbor",roots=[dict(path=str(self.folder))],
                metadata={"appearance.color":"blue"},idempotencyKey="harbor"))["project"]
            section=app.call("threadSection/create",dict(name="Design",appearance={"icon":"cube","color":"red"}))["section"]
            tid=app.call("thread/start",dict(cwd=str(self.folder),approvalPolicy="never",sandbox="read-only"))["thread"]["id"]
            app.turn(tid,prompt)
            app.call("thread/name/set",dict(threadId=tid,name=title))
            app.call("thread/metadata/update",dict(threadId=tid,projectId=project["id"]))
            app.call("thread/section/move",dict(threadId=tid,sectionId=section["id"]))
            return tid
        finally:app.close()
    def close(self):
        try:
            if self.proc.poll() is None and self.data.exists():
                self.call("disable")
        finally:
            self.proc.stdin.close()
            self.proc.wait(timeout=10)

def pair(a,b):
    b.call("pair")
    a.call("pair",address="127.0.0.1:"+str(b.port))
    code=wait(lambda:(a.call().get("pairing") or {}).get("code"),"verification code")
    assert code==wait(lambda:(b.call().get("pairing") or {}).get("code"),"matching code")
    try:
        a.call("approve",code="invalid")
        raise RuntimeError("Bad code accepted")
    except AssertionError: pass
    a.call("approve",code=code)
    assert not a.call()["devices"]
    b.call("approve",code=code)
    wait(lambda:a.call()["devices"] and b.call()["devices"],"mutual trust")
    wait(lambda:a.call()["status"]["lastSync"] and b.call()["status"]["lastSync"],"confirmed exchange")
    print("PASS encrypted pairing, incorrect code, dual authorization and acknowledgement",flush=True)

def exercise(a,b):
    tid=a.seed("Harbor launch","My synthetic marker is SEA-418. API_KEY=synthetic-secret-value")
    assert not a.call()["status"]["enabled"] and not a.data.exists()
    for c in [a,b]:
        state=c.call("enable",name=c.name)
        assert not state["settings"]["files"]
        print("Enabled",c.name,state["status"],state.get("count"),flush=True)
    wait(lambda:a.call().get("count"),"source conversation")
    pair(a,b)
    key="t:"+tid
    wait(lambda:b.call().get("count")==1,"received thread")
    conversation=b.call("open",id=key)["conversation"]
    assert "SEA-418" in str(conversation) and "synthetic-secret-value" not in str(conversation)
    assert not (b.home/"auth.json").exists()
    wait(lambda:not b.call("open",id=key)["conversation"]["pending"],"native import")
    app=App(b.home,b.folder)
    try:
        imported=app.call("thread/read",dict(threadId=tid,includeTurns=True))["thread"]
        assert imported["name"]=="Harbor launch",imported
        assert imported["section"]["name"]=="Design" and imported["projectId"],imported
        assert len(imported["turns"])==1
    finally:app.close()
    print("PASS offline browser, credential filter, native title, project, section and history",flush=True)
    project=a.call()["projects"][0]["id"]
    for c in [a,b]:
        c.call("settings",settings={"files":True})
        c.call("project",id=project,path=str(c.folder),files=True)
    (a.folder/"notes.md").write_text("first draft",encoding="utf8")
    (a.folder/".env").write_text("synthetic",encoding="utf8")
    (a.folder/".gitignore").write_text("*.private\n",encoding="utf8")
    (a.folder/"ignored.private").write_text("not shared",encoding="utf8")
    wait(lambda:(b.folder/"notes.md").exists(),"file transfer",45)
    assert (b.folder/"notes.md").read_text()=="first draft"
    assert not (b.folder/".env").exists() and not (b.folder/"ignored.private").exists()
    print("PASS bilateral file opt-in and ignored files",flush=True)
    a.call("pause",value=True)
    (a.folder/"notes.md").write_text("left edit",encoding="utf8")
    (b.folder/"notes.md").write_text("right edit",encoding="utf8")
    time.sleep(2)
    a.call("pause",value=False)
    conflicts=wait(lambda:[x for x in a.call()["conflicts"] if x["kind"]=="File"],"file conflict",45)
    assert (a.folder/"notes.md").read_text()=="left edit" and (b.folder/"notes.md").read_text()=="right edit"
    conflict_id=conflicts[0]["id"]
    review=a.call("versions",id=conflict_id,version="compare")["comparison"]
    assert review["local"]["excerpt"]=="left edit" and review["remote"]["excerpt"]=="right edit"
    try:
        a.call("resolve",id=conflict_id,choice="remote",version="stale")
        raise RuntimeError("Stale conflict review accepted")
    except AssertionError as error:
        assert "Review the conflict again" in str(error)
    a.call("resolve",id=conflict_id,choice="remote",version=review["revision"])
    wait(lambda:(a.folder/"notes.md").read_text()=="right edit","resolution")
    print("PASS conflicting offline edits, recovery and reconnection",flush=True)
    a.call("pause",value=True)
    app=App(b.home,b.folder)
    try:
        app.call("thread/resume",dict(threadId=tid,cwd=str(b.folder),approvalPolicy="never",sandbox="read-only"))
        app.turn(tid,"What was the marker?")
        assert "SEA-418" in json.dumps(requests[-1])
    finally:app.close()
    a.call("pause",value=False)
    wait(lambda:len(a.call("open",id=key)["conversation"]["messages"])>=4,"automatic reverse sync",45)
    assert a.call("open",id=key)["conversation"]["pending"]
    assert a.call("versions",id=key)["versions"]
    new_id=a.call("continue",id=key)["threadId"]
    assert new_id!=tid
    print("PASS offline continuation, return trip, versions and safe native copy",flush=True)
    b.call("disconnect",id=b.call()["devices"][0]["id"])
    assert not b.call()["devices"]
    print("PASS revocation",flush=True)

def main():
    model=ThreadingHTTPServer(("127.0.0.1",0),Mock)
    threading.Thread(target=model.serve_forever,daemon=True).start()
    try:
        (ROOT/"target").mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=ROOT/"target",prefix="chatseam-lan-",ignore_cleanup_errors=True) as d:
            base=Path(d)
            a,b=Computer(base,"Desktop",model),Computer(base,"Laptop",model)
            try:
                exercise(a,b)
            except Exception:
                for c in [a,b]:
                    print(c.name,c.call("browse"),flush=True)
                raise
            finally:
                a.close()
                b.close()
                time.sleep(1)
    finally:
        model.shutdown()
        model.server_close()

if __name__=="__main__":
    main()

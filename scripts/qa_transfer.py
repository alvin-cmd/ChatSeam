"""Large incremental transfer and abrupt restart on loopback. Requires psutil."""
import base64
import hashlib
import json
from pathlib import Path
import tempfile
import threading
import time

import psutil
from simulate import Computer, pair, wait, ROOT
from probe import App, Mock, ThreadingHTTPServer


def helper(computer):
    matches=[]
    for p in psutil.process_iter(["exe"]):
        if not p.info["exe"]:
            continue
        exe=Path(p.info["exe"])
        if exe.name.startswith("helper-") and exe.parent==computer.data:
            matches.append(p)
    assert len(matches)==1
    return matches[0]


def exercise(a,b):
    tid=a.seed("Transfer test","Synthetic transfer marker BRIDGE-594")
    key="t:"+tid
    app=App(a.home,a.folder)
    try:
        app.call("thread/resume",dict(threadId=tid,cwd=str(a.folder)))
        image=base64.b64encode((ROOT/"docs/images/dashboard-light.png").read_bytes()).decode()
        app.call("turn/start",{"threadId":tid,"input":[{"type":"text","text":"Describe the example."},
            {"type":"image","url":"data:image/png;base64,"+image}]})
        end=time.monotonic()+40
        while time.monotonic()<end:
            row=app.q.get(timeout=40)
            if row.get("method")=="turn/completed":
                assert row["params"]["turn"]["status"]=="completed"
                break
    finally:
        app.close()
    for c in [a,b]:
        c.call("enable",name=c.name)
    pair(a,b)
    wait(lambda:b.call().get("count")==1,"received thread")
    images=b.call("open",id=key)["conversation"].get("images",[])
    assert images and images[0]["data"]==image
    print("PASS image round trip from a real Codex mock-model turn",flush=True)
    project=a.call()["projects"][0]["id"]
    for c in [a,b]:
        c.call("settings",settings={"files":True})
        c.call("project",id=project,path=str(c.folder),files=True)
    time.sleep(5)
    p=helper(b)
    last_scan = (b.data/"index.json").stat().st_mtime_ns
    cpu=p.cpu_times()
    start=time.monotonic()
    time.sleep(8)
    endcpu=p.cpu_times()
    seconds=time.monotonic()-start
    assert (b.data/"index.json").stat().st_mtime_ns == last_scan, "An idle helper repeatedly scanned its own projections"
    print(f"Idle sample {seconds:.1f}s, helper CPU {endcpu.user+endcpu.system-cpu.user-cpu.system:.3f}s, working set {p.memory_info().rss/1048576:.1f} MiB",flush=True)

    # Distinct text blocks with deterministic hashes. Keep local-only content out.
    payload=b"".join((str(i).encode().ljust(12,b" ")+b"a"*(49152-13)+b"\n") for i in range(512))
    dest=b.folder/"payload.txt"
    (a.folder/"payload.txt").write_bytes(payload)
    objects=b.data/"objects"
    def known(i):
        key=hashlib.sha256(payload[i*49152:(i+1)*49152]).hexdigest()
        return objects/key[:2]/key
    ids=sorted((known(i) for i in range(512)),key=lambda p:p.name)
    wait(lambda:ids[1].exists(),"first two verified blocks",90)
    assert not dest.exists()
    p.kill()
    p.wait(timeout=10)
    assert not dest.exists(), "A partial file became visible"
    initial=ids[1].stat().st_mtime_ns
    assert b.call()["devices"], "Trust missing after restart"
    a.call("sync")
    wait(lambda:dest.exists(),"resumed transfer",90)
    assert dest.read_bytes()==payload
    assert ids[1].stat().st_mtime_ns==initial,"Verified block was rewritten"
    print("PASS helper killed during 24 MiB transfer, no partial destination, existing block reused, restored bytes identical",flush=True)


def main():
    model=ThreadingHTTPServer(("127.0.0.1",0),Mock)
    threading.Thread(target=model.serve_forever,daemon=True).start()
    try:
        (ROOT/"target").mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=ROOT/"target",prefix="chatseam-transfer-",ignore_cleanup_errors=True) as d:
            base=Path(d)
            a,b=Computer(base,"Desktop",model),Computer(base,"Laptop",model)
            try:
                exercise(a,b)
            finally:
                a.close()
                b.close()
                time.sleep(1)
    finally:
        model.shutdown()
        model.server_close()


if __name__=="__main__":
    main()

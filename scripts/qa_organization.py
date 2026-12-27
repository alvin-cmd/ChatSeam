"""Exercise project order, appearance, unique folders and removal in disposable profiles."""
from pathlib import Path
import tempfile
import threading
import time

from probe import Mock, ThreadingHTTPServer
from qa_offline import native
from simulate import Computer, pair, wait, ROOT


def projects(c):
    return native(c, "project/list", {})["data"]


def order(c):
    return [p["name"] for p in projects(c)]


def add(c, name):
    folder = c.folder.parent / name
    folder.mkdir()
    return native(c, "project/create", {
        "name":name, "roots":[{"path":str(folder)}], "idempotencyKey":name,
        "metadata":{"appearance.color":"blue", "appearance.marker":"cube"},
    })["project"]["id"]


def exercise(a, b):
    tid = a.seed("Recoverable note", "Keep this message after removal.")
    extra = add(a, "Library")
    harbor = next(p["id"] for p in projects(a) if p["name"] == "Harbor")
    for c in [a, b]:
        c.call("enable", name=c.name)
    pair(a, b)
    key = "t:" + tid
    wait(lambda: b.call().get("count") == 1, "received note")
    wait(lambda: not b.call("open", id=key)["conversation"]["pending"], "native import", 60)
    original = order(a)
    wait(lambda: order(b) == original, "initial order", 60)
    assert len(set(original)) == 2
    first, last = (extra, harbor) if original[0] == "Harbor" else (harbor, extra)
    native(a, "project/move", {"projectId":first, "beforeProjectId":last})
    wait(lambda: order(b) == original[::-1], "reordered projects", 60)
    assert next(p for p in projects(b) if p["name"] == "Library")["metadata"]["appearance.marker"] == "cube"
    print("PASS project ordering and marker metadata", flush=True)

    section = next(s for s in native(a, "threadSection/list", {})["data"] if s["name"] == "Design")
    native(a, "threadSection/update", {"sectionId":section["id"], "name":"Reviews",
                                       "appearance":{"color":"green","icon":"sparkles"}})
    def matches():
        sections = native(b, "threadSection/list", {})["data"]
        return any(s["name"] == "Reviews" and s["appearance"]["color"] == "green" for s in sections)
    wait(matches, "renamed section and color", 60)
    assert native(b,"thread/read",{"threadId":tid})["thread"]["section"]["name"] == "Reviews"
    print("PASS renamed section, appearance and membership", flush=True)

    add(b, "Laptop notes")
    wait(lambda: set(order(a)) == {"Harbor","Library","Laptop notes"}, "unique laptop project", 60)
    assert len(order(a)) == len(order(b)) == 3
    assert not (a.folder.parent / "Laptop notes").exists()
    print("PASS unique project preserved without creating an unsolicited folder", flush=True)

    # Only the receiving computer determines the path, including the parent.
    local = next(p for p in b.call()["projects"] if p["name"] == "Harbor")
    b.call("project", id=local["id"], path=str(b.folder), files=False)
    sibling = b.folder.parent / "Sketches"
    sibling.mkdir()
    add(a, "Sketches")
    wait(lambda: "Sketches" in order(b), "automatically matched sibling", 60)
    match = next(p for p in projects(b) if p["name"] == "Sketches")
    assert Path(match["roots"][0]["path"]).resolve() == sibling.resolve()
    replacement = b.folder.parent / "Sketches 2"
    replacement.mkdir()
    native(b, "project/update", {"projectId":match["id"],"roots":[{"path":str(replacement)}]})
    wait(lambda: any(p["name"]=="Sketches" and p["path"] and
                     Path(p["path"]).resolve()==replacement.resolve() and not p["files"]
                     for p in b.call()["projects"]), "renamed folder mapping", 60)
    assert len(order(a)) == len(order(b)) == 4
    assert Path(next(p for p in projects(a) if p["name"]=="Sketches")["roots"][0]["path"]).resolve() == (a.folder.parent / "Sketches").resolve()
    print("PASS automatic sibling mapping, reassignment and independent source folder", flush=True)

    # Delete only the newly seeded synthetic thread in the isolated source home.
    assert a.home.resolve().is_relative_to((ROOT / "target").resolve())
    assert a.home.parent.name == "Desktop"
    native(a, "thread/delete", {"threadId":tid})
    a.call("sync")
    time.sleep(3)
    assert tid not in [t["id"] for t in native(a,"thread/list",{})["data"]]
    assert "Keep this message" in str(a.call("open", id=key)["conversation"]["messages"])
    assert "Keep this message" in str(native(b,"thread/read",{"threadId":tid,"includeTurns":True}))
    recovered = a.call("continue", id=key)["threadId"]
    assert recovered != tid
    assert "Keep this message" in str(native(a,"thread/read",{"threadId":recovered,"includeTurns":True}))
    print("PASS native deletion stayed local and the saved thread was recoverable", flush=True)


def main():
    model = ThreadingHTTPServer(("127.0.0.1",0), Mock)
    threading.Thread(target=model.serve_forever, daemon=True).start()
    try:
        (ROOT / "target").mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=ROOT / "target",prefix="chatseam-layout-",
                                         ignore_cleanup_errors=True) as d:
            a = Computer(Path(d),"Desktop",model)
            b = Computer(Path(d),"Laptop",model)
            try:
                exercise(a,b)
            finally:
                a.close()
                b.close()
                time.sleep(1)
    finally:
        model.shutdown()
        model.server_close()


if __name__ == "__main__":
    main()

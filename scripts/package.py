"""Build deterministic plugin archives and dependency notices without network downloads."""
import hashlib
import json
from pathlib import Path
import re
import subprocess
import zipfile

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "dist"
PLUGIN = ROOT / "plugin"


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def notices():
    host = re.search(r"host: (\S+)", subprocess.check_output(["rustc", "-vV"], text=True)).group(1)
    meta = json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--format-version", "1", "--no-deps"
    ], cwd=ROOT))
    package = meta["packages"][0]
    assert package["version"] == json.loads((PLUGIN / "plugin.json").read_text(encoding="utf-8"))["version"]
    out = ["ChatSeam " + package["version"], (ROOT / "LICENSE").read_text().strip(),
           "Dependency notices for " + host, "Versions are pinned in Cargo.lock."]
    metadata = json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--offline", "--format-version", "1", "--filter-platform", host
    ], cwd=ROOT))
    for p in sorted(metadata["packages"], key=lambda p: (p["name"], p["version"])):
        if not p["source"]:
            continue
        out.append(f"== {p['name']} {p['version']}  ({p['license']}) ==")
        if p["repository"]:
            out.append(p["repository"])
        files = [x for x in Path(p["manifest_path"]).parent.iterdir() if x.is_file()
                 and re.match(r"^(LICEN[CS]E|COPYING|NOTICE)", x.name, re.I)]
        if not files:
            raise RuntimeError("Missing license for " + p["name"])
        for f in sorted(files, key=lambda x:x.name):
            out.extend((f.name, f.read_text(encoding="utf8").strip()))
    (PLUGIN / "NOTICE.txt").write_text("\n\n".join(out) + "\n", encoding="utf-8", newline="\n")


def archive(path, entries):
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for name, file in sorted(entries):
            if file.is_symlink() or not file.is_file():
                raise RuntimeError("Unexpected archive entry")
            entry = zipfile.ZipInfo(name, (2026,1,1,0,0,0))
            entry.create_system = 3
            entry.external_attr = (0o100755 if file.suffix == ".exe" else 0o100644) << 16
            z.writestr(entry, file.read_bytes(), compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
    with zipfile.ZipFile(path) as z:
        assert z.testzip() is None


if __name__ == "__main__":
    DIST.mkdir(exist_ok=True)
    notices()
    exe = PLUGIN / "bin/chatseam.exe"
    assert exe.read_bytes().startswith(b"MZ")
    entries = [(p.relative_to(PLUGIN).as_posix(), p) for p in PLUGIN.rglob("*") if p.is_file()]
    allowed = {"plugin.json", "mcp.json", "NOTICE.txt", "assets/chatseam.svg",
               "assets/overview.png", "assets/devices.png", "assets/sidebar.svg", "assets/sidebar-dark.png", "assets/sidebar-light.png",
               "ui/dashboard.html", "bin/chatseam.exe", "skills/chatseam/SKILL.md"}
    assert {name for name, _ in entries} == allowed, entries
    plugin = DIST / "ChatSeam-plugin-windows-x64.zip"
    marketplace = DIST / "ChatSeam-marketplace-windows-x64.zip"
    archive(plugin, entries)
    release = [("plugin/"+k,v) for k,v in entries]
    for name in [".agents/plugins/marketplace.json","README.md","LICENSE","PRIVACY.md","SECURITY.md",
                 "THIRD_PARTY_NOTICES.md","CONTRIBUTING.md","Cargo.lock","scripts/install.ps1","scripts/uninstall.ps1"]:
        release.append((name, ROOT / name))
    for asset in (ROOT / "docs").rglob("*"):
        if asset.is_file() and asset.suffix in {".md", ".png", ".svg", ".gif"}:
            release.append((asset.relative_to(ROOT).as_posix(), asset))
    archive(marketplace, release)
    (DIST/exe.name).write_bytes(exe.read_bytes())
    sums = "".join(f"{sha(p)}  {p.name}\n" for p in [plugin, marketplace, exe])
    (DIST/"SHA256SUMS.txt").write_text(sums,encoding="ascii",newline="\n")
    print(sums)

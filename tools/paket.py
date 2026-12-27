"""Yayın paketi: hiposantr.exe, LICENSE ve dağıtılan bütün bileşenlerin lisansları.

Önce `cargo build --release`, sonra `python tools/paket.py`. Çıktı: target/paket/
"""
import hashlib
import json
import pathlib
import re
import subprocess
import tarfile
import urllib.request
import zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
NAME = re.compile(r"(licen[sc]e|copying|notice|copyright|ofl|ufl)", re.I)
SOURCE = {".c", ".cc", ".cpp", ".h", ".hpp", ".rs", ".py", ".html", ".json", ".toml"}

meta = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--format-version", "1", "--locked",
     "--filter-platform", "x86_64-pc-windows-msvc"], cwd=ROOT))
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
root = meta["resolve"]["root"]

# Only what is linked into the exe: normal dependencies, not build or test ones.
seen, queue = set(), [root]
while queue:
    for dep in nodes[queue.pop()]["deps"]:
        if dep["pkg"] not in seen and any(k["kind"] is None for k in dep["dep_kinds"]):
            seen.add(dep["pkg"])
            queue.append(dep["pkg"])


def texts(folder):
    return sorted(p for p in folder.rglob("*")
                  if p.is_file() and NAME.search(p.name) and p.suffix.lower() not in SOURCE)


# The same licence text is printed once, under every component that uses it.
groups, missing = {}, []


def add(name, text):
    groups.setdefault(text.replace("\r\n", "\n").strip(), []).append(name)


for package in sorted((packages[i] for i in seen), key=lambda p: p["name"]):
    name = f'{package["name"]} {package["version"]} ({package["license"]})'
    files = texts(pathlib.Path(package["manifest_path"]).parent)
    for file in files:
        add(name, file.read_text("utf-8", "replace"))
    if not files:
        authors = ", ".join(package["authors"]) or "yazar belirtilmemiş"
        missing.append(f'{name}, {authors}, {package["repository"] or ""}')

# The crate leaves out the licences of the libraries DuckDB bundles, so take them from the
# same DuckDB commit.
sys_crate = next(pathlib.Path(p["manifest_path"]).parent
                 for p in packages.values() if p["name"] == "libduckdb-sys")
commit = re.search(r"^DUCKDB_RELEASE_COMMIT=(\w{40})$",
                   (sys_crate / ".duckdb-release").read_text("utf-8"), re.M)[1]
with tarfile.open(sys_crate / "duckdb.tar.gz") as tar:
    bundled = sorted({m[1] for name in tar.getnames()
                      if (m := re.search(r"/third_party/([^/]+)/", name))})
for name in ["", *bundled]:
    path = {"": "LICENSE", "thrift": "third_party/thrift/thrift/LICENSE"}.get(
        name, f"third_party/{name}/LICENSE")
    url = f"https://raw.githubusercontent.com/duckdb/duckdb/{commit}/{path}"
    # A missing licence stops the release.
    with urllib.request.urlopen(url, timeout=30) as reply:
        add(f"DuckDB {name}".strip(), reply.read().decode("utf-8", "replace"))

line = "=" * 78
parts = ["Hiposantr içinde dağıtılan üçüncü taraf bileşenlerin lisansları.\n"]
for text, names in sorted(groups.items(), key=lambda item: item[1][0].lower()):
    parts.append(f"{line}\n" + "\n".join(dict.fromkeys(names)) + f"\n{line}\n\n{text}\n")
if missing:
    parts.append(f"{line}\nPaketinde lisans metni bulunmayanlar\n{line}\n\n" + "\n".join(missing) + "\n")

out = ROOT / "target/paket"
out.mkdir(parents=True, exist_ok=True)
version = packages[root]["version"]
archive = out / f"hiposantr-{version}-windows-x64.zip"
with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    z.write(ROOT / "target/release/hiposantr.exe", "hiposantr.exe")
    z.write(ROOT / "LICENSE", "LICENSE.txt")
    z.writestr("UCUNCU-TARAF-LISANSLARI.txt", "\n".join(parts))
print(f"{archive} {archive.stat().st_size / 1e6:.1f} MB")
print("SHA-256", hashlib.sha256(archive.read_bytes()).hexdigest())
print(f"{len(seen)} paket, DuckDB içinde {len(bundled)} kütüphane, metni olmayan: {len(missing)}")
print("\n".join(missing))

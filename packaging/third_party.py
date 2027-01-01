"""Write THIRD-PARTY.txt: the libraries in the program and their licences.

Run from the root of the project after the libraries have changed:
    python packaging/third_party.py
"""
import json
import pathlib
import subprocess

meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked"], capture_output=True, check=True).stdout)
ours = set(meta["workspace_members"])
packages = {p["id"]: p for p in meta["packages"]}
# What is built in; tools for tests and for building are left out.
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
used, wait = set(), list(ours)
while wait:
    i = wait.pop()
    if i not in used:
        used.add(i)
        wait += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
texts, bare = {}, []
for p in sorted((packages[i] for i in used - ours), key=lambda p: p["name"]):
    folder = pathlib.Path(p["manifest_path"]).parent
    name = f'{p["name"]} {p["version"]} ({p["license"] or "see its text"})'
    files = sorted(f for f in folder.iterdir() if f.is_file() and f.name.upper().startswith(("LICEN", "COPYING", "NOTICE", "UNLICENSE")))
    if not files:
        bare.append(f'{name}\n    by {", ".join(p["authors"]) or "its authors"}, {p["repository"] or ""}')
    for f in files:
        text = f.read_text(encoding="utf-8", errors="replace").strip().replace("\r\n", "\n")
        texts.setdefault(" ".join(text.split()), (text, []))[1].append(name)
line = "=" * 78
out = ["Mechwright Studio is built with the work of others. Thank you.", "", "Typeface Inter: Copyright The Inter Project Authors, SIL Open Font License 1.1.", "Its text is in crates/app/assets/fonts/OFL.txt of the source code.", ""]
for text, names in texts.values():
    out += [line, *sorted(set(names)), line, "", text, ""]
if bare:
    out += [line, "These name their licence but bring no text of it:", line, "", *bare, ""]
pathlib.Path("THIRD-PARTY.txt").write_text("\n".join(out), encoding="utf-8", newline="\n")
print(len(used) - len(ours), "libraries,", len(texts), "texts,", len(bare), "without a text")

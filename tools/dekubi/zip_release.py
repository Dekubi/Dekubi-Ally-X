# Zips the packaged Dekubi X <version> folder (files only; no backups, online.cfg, menu.log, SunshineMenu logs)
# and writes SHA256SUMS.txt as "<sha256> <bytes> <name>" (what update.rs `expected` reads).
import fnmatch
import hashlib
import os
import sys
import zipfile

# Run: python -I tools/dekubi/zip_release.py 0.2.14   (after package.ps1)
v = sys.argv[1]

dist = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..", "dist", f"Dekubi-Larp-{v}")
top = f"Dekubi X {v}"
d = os.path.join(dist, top)
zp = os.path.join(dist, f"Dekubi-Larp-{v}-portable.zip")
logs = os.path.join("sunshinemenu-larp", "data", "logs") + os.sep

files = []
for root, _, names in os.walk(d):
    for n in names:
        full = os.path.join(root, n)
        low = n.lower()
        if fnmatch.fnmatch(low, "*.bak*") or low.startswith("online.cfg") or low.startswith("menu.log"):
            continue
        if logs in full.lower():
            continue
        files.append(full)

if os.path.exists(zp):
    os.remove(zp)
with zipfile.ZipFile(zp, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    for f in sorted(files):
        z.write(f, top + os.sep + os.path.relpath(f, d))


def line(p, name):
    h = hashlib.sha256(open(p, "rb").read()).hexdigest()
    return f"{h} {os.path.getsize(p)} {name}"


out = [line(zp, f"Dekubi-Larp-{v}-portable.zip")]
for rel in ["Dekubi X.exe", "Larp.exe", os.path.join("SunshineMenu-Larp", "SunshineMenu.exe"),
            os.path.join("SunshineMenu-Larp", "storymenu.dll")]:
    out.append(line(os.path.join(d, rel), top + os.sep + rel))
for f in sorted(files):
    low = f.lower()
    if low.endswith(".dll") and not low.endswith("storymenu.dll"):
        out.append(line(f, top + os.sep + os.path.relpath(f, d)))
with open(os.path.join(dist, "SHA256SUMS.txt"), "w", newline="\r\n") as fh:
    fh.write("\n".join(out) + "\n")
print("files zipped:", len(files))
print(out[0])

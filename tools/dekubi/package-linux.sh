#!/usr/bin/env bash
# Ubuntu packaging after package.ps1. Pass the release larp-launcher path.
set -euo pipefail
repo=$(cd -- "$(dirname -- "$0")/../.." && pwd -P)
version=$(awk -F'"' '/^version = "/ {print $2; exit}' "$repo/Cargo.toml")
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
dist="$repo/../dist/Dekubi-Larp-$version"
case "${DEKUBI_CANDIDATE:-0}" in
    0) ;;
    1) dist="$dist/candidate" ;;
    build) [[ $DEKUBI_BUILD_ID =~ ^[0-9a-f]{12}-[0-9]{14}$ ]] && dist="$dist/candidate-$DEKUBI_BUILD_ID" || exit 1 ;;
    *) echo "Unknown candidate mode" >&2; exit 1 ;;
esac
native=$(realpath "$1")
[[ -x $native && $DEKUBI_BUILD_ID =~ ^[0-9a-f]{12}-[0-9]{14}$ ]]
readelf -h "$native" | grep -q 'X86-64'
# Use the frozen release member list. Never collect runtime logs or settings.
python3 - "$dist" "$native" "$repo" "$version" <<'PY'
import hashlib, io, os, pathlib, subprocess, sys, tarfile, tempfile, zipfile
dist, native, repo = map(pathlib.Path, sys.argv[1:4])
version = sys.argv[4]
archive = dist / f"Dekubi-Larp-{version}-portable.zip"
out = dist / "dekubi-linux-x86_64.tar.gz"
sums = dist / "SHA256SUMS.txt"
expected = sums.read_text().splitlines()[0].split()
with archive.open("rb") as f:
    if expected != [hashlib.file_digest(f, "sha256").hexdigest(), str(archive.stat().st_size), archive.name]:
        raise SystemExit("Windows archive checksum mismatch")
with zipfile.ZipFile(archive) as src:
    stamp = ("DEKUBI-BUILD-ID:" + os.environ["DEKUBI_BUILD_ID"] + ";").encode()
    for data in (native.read_bytes(), src.read(f"Dekubi X {version}/Dekubi X.exe")):
        if stamp not in data:
            raise SystemExit("Build ID mismatch")
    with tempfile.TemporaryDirectory() as stage:
        prefix = f"Dekubi X {version}/shader-replace/"
        for member in src.infolist():
            if not member.filename.startswith(prefix) or member.is_dir():
                continue
            rel = pathlib.PurePosixPath(member.filename[len(prefix):])
            if rel.is_absolute() or ".." in rel.parts or member.file_size > 16 * 1024 * 1024:
                raise ValueError(member.filename)
            path = pathlib.Path(stage) / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            with path.open("xb") as file:
                file.write(src.read(member))
        subprocess.run([native, "--verify-shader-pack", stage], check=True)
    with tarfile.open(out, "x:gz") as dst:
        def add(name, data, mode=0o644):
            info = tarfile.TarInfo("Dekubi-X/" + name)
            info.mode, info.size = mode, len(data)
            dst.addfile(info, io.BytesIO(data))
        for name in src.namelist():
            if name.endswith("/"):
                continue
            rel = pathlib.PurePosixPath(name).relative_to(f"Dekubi X {version}")
            if ".." in rel.parts:
                raise ValueError(name)
            if str(rel) in {"Dekubi X.exe", "LICENSE.txt", "CREDITS.md", "vcruntime140.dll", "vcruntime140_1.dll"} or rel.parts[0] in {"shader-replace", "licenses", "fsr", "xess"}:
                add(str(rel), src.read(name))
        add("larp-launcher", native.read_bytes(), 0o755)
        for script in ("common.sh", "setup.sh", "run.sh"):
            add("linux/" + script, (repo / "linux" / script).read_bytes(), 0o755)
        add("START-HERE.txt", b"Run ./larp-launcher on Linux with WebKitGTK 4.1. Use bash linux/setup.sh --check to check Proton or Wine. See linux/setup.sh --help for the optional compiler.\n")
with out.open("rb") as f:
    digest = hashlib.file_digest(f, "sha256").hexdigest()
lines = [line for line in sums.read_text().splitlines() if not line.endswith(" " + out.name)]
lines.append(f"{digest} {out.stat().st_size} {out.name}")
sums.write_text("\n".join(lines) + "\n", newline="\r\n")
print(digest, out)
PY

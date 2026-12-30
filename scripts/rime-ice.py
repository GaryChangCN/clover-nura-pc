"""Install a pinned Rime Ice release into the new desktop image."""
from pathlib import Path, PurePosixPath
import hashlib
import shutil
import sys
import tarfile

REVISION = "1b6b7d8f02889df9a7fb17e6597bcb4b3835c8f9"
SHA256 = "ad55a020d6de3d3a4cd26fa4411b6c7d546865a14d952f14f1c848e77c71d672"
BASE = f"rime-ice-{REVISION}"
FILES = {
    "default.yaml", "LICENSE", "README.md", "custom_phrase.txt",
    "rime_ice.schema.yaml", "rime_ice.dict.yaml",
    "melt_eng.schema.yaml", "melt_eng.dict.yaml",
    "radical_pinyin.dict.yaml", "radical_pinyin.schema.yaml",
    "symbols_v.yaml", "symbols_caps_v.yaml",
}
DIRS = {"cn_dicts", "en_dicts", "lua", "opencc"}


def install(archive, target):
    if hashlib.sha256(archive.read_bytes()).hexdigest() != SHA256:
        raise SystemExit("Unexpected Rime Ice archive checksum")
    target.mkdir(parents=True, exist_ok=False)
    with tarfile.open(archive, "r:gz") as tar:
        for member in tar:
            parts = PurePosixPath(member.name).parts
            if not member.isfile() or len(parts) < 2:
                continue
            if parts[0] != BASE or ".." in parts:
                raise SystemExit("Unexpected Rime Ice archive path")
            if parts[1] not in DIRS and not (len(parts) == 2 and parts[1] in FILES):
                continue
            dest = target.joinpath(*parts[1:])
            dest.parent.mkdir(parents=True, exist_ok=True)
            with tar.extractfile(member) as src, dest.open("xb") as out:
                shutil.copyfileobj(src, out)
    if not all((target / name).is_file() for name in FILES):
        raise SystemExit("Missing Rime Ice files")


if __name__ == "__main__":
    if sys.argv[1:] == ["--url"]:
        print(f"https://codeload.github.com/iDvel/rime-ice/tar.gz/{REVISION}")
    else:
        install(*map(Path, sys.argv[1:]))

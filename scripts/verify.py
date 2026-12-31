"""Check the Android boot header, appended tree and ext4 identity as one pair."""
from pathlib import Path
import struct
import uuid
import sys

# Check the session entry points without starting a session.
repo = Path(__file__).resolve().parents[1]
session = (repo / "desktop/autostart").read_text().splitlines()
assert session.count("/usr/local/bin/clover-dock &") == 1
assert not any("lxqt-panel" in line for line in session)
assert session.count("/usr/local/libexec/clover-session &") == 1
assert not any("pipewire" in line or "clover-wallpaper" in line for line in session)
assert session.count("/usr/local/bin/clover-rotate start") == 1

boot = Path(sys.argv[1]).read_bytes()
with open(sys.argv[2], "rb") as stream:
    stream.seek(1024)
    sb = stream.read(1024)
kernel_size, _, ramdisk_size, _, _, _, _, page = struct.unpack_from("<8I", boot, 8)
assert boot[:8] == b"ANDROID!" and 0 < len(boot) <= 64 * 1024 * 1024
assert page == 4096 and ramdisk_size > 0
assert page + (kernel_size + page - 1) // page * page + ramdisk_size <= len(boot)
kernel = boot[page:page+kernel_size]
assert b"xiaomi,clover-lte\0" in kernel and b"xiaomi,clover-plus\0" not in kernel
assert sb[56:58] == b"\x53\xef" and sb[120:136].rstrip(b"\0") == b"pmOS_root"
root = str(uuid.UUID(bytes=sb[104:120]))
assert f"pmos_root_uuid={root}".encode() in boot[:page]
print("Verified cloverlte boot and root UUID", root)

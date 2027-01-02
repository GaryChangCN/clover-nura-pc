"""On cloverlte only. Stage an authenticated Actions artifact without flashing."""
import ctypes
import hashlib
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import zipfile
import zlib

SOURCE = "36d4d5d5474c8c87fae54d06e3bfd12f0841d032"
BASE = Path("/var/lib/clover-ipa2")
BOOT = Path("/boot/boot.img")


def check(ok, message):
    if not ok:
        raise SystemExit(message)


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def sd_guard():
    check(os.getuid() == 0, "Run on the tablet as root")
    check(Path("/proc/device-tree/model").read_bytes().rstrip(b"\0") == b"Xiaomi Mi Pad 4 LTE", "Wrong model")
    dev = output("findmnt", "-no", "SOURCE", "/")
    match = re.fullmatch(r"/dev/(mmcblk[0-9]+)p[0-9]+", dev)
    check(match and Path(f"/sys/block/{match[1]}/device/type").read_text().strip() == "SD", "Root must be on microSD")
    check(output("findmnt", "-no", "FSTYPE", "/") == "ext4", "Unexpected root filesystem")
    for path in [BOOT, Path("/var/lib"), Path("/usr/lib/modules")]:
        check(path.stat().st_dev == Path("/").stat().st_dev, "Unexpected mount")
    uuid = output("blkid", "-s", "UUID", "-o", "value", dev)
    check(re.fullmatch(r"[0-9a-f-]{36}", uuid) and f"pmos_root_uuid={uuid}" in Path("/proc/cmdline").read_text().split(), "Root UUID mismatch")
    return uuid


def unpack(archive, sha, tag, *, ram_only=False):
    check(re.fullmatch("[a-f0-9]{64}", sha) and digest(archive) == sha, "GitHub artifact digest mismatch")
    expected = {"Image.gz", "clover.dtb", "clover.dts", "config", "release", "source.txt", "modules.tar", "SHA256SUMS"}
    with zipfile.ZipFile(archive) as z:
        check(len(z.namelist()) == len(expected) and set(z.namelist()) == expected, "Wrong ZIP contents")
        check(sum(info.file_size for info in z.infolist()) < 512 * 1024**2, "Oversize ZIP")
        z.extractall()
    checks = Path("SHA256SUMS").read_text().splitlines()
    check({line[66:] for line in checks} == expected - {"SHA256SUMS"}, "Incomplete checksums")
    for line in checks:
        check(digest(Path(line[66:])) == line[:64], "File checksum mismatch")
    check(Path("source.txt").read_text().strip() == SOURCE, "Unexpected kernel commit")
    rel = Path("release").read_text().strip()
    check(re.fullmatch(r"7\.4[.0-9a-z-]*-clover-ipa2-" + tag, rel), "Unexpected release " + rel)
    if not ram_only:
        check(not (Path("/usr/lib/modules") / rel).exists(), "Release already installed")
    with tarfile.open("modules.tar", "r:") as archive:
        for f in archive.getmembers():
            check((f.isdir() or f.isfile()) and Path(f.name).is_relative_to(Path("lib/modules") / rel)
                  and ".." not in Path(f.name).parts, "Unexpected module entry")
        archive.extractall(filter="data")
    subprocess.run(["depmod", "-b", str(Path.cwd()), rel], check=True)
    verify_modules(rel)
    return rel


def verify_modules(rel):
    for module in ["ipa", "rmnet", "qcom_q6v5_mss", "msm", "ath10k_snoc", "edt-ft5x06", "panel-novatek-nt51021"]:
        info = output("modinfo", "-b", str(Path.cwd()), "-k", rel, "-F", "vermagic", module)
        check(info.split()[0] == rel, "Module ABI mismatch " + module)


# Keep boot-deploy (which can flash storage on this device) out of the process.
# These mounts are private to a disposable mount namespace.
CAPTURE = """#!/bin/sh
set -eu
test "$1" = -i && test "$2" = initramfs && test "$3" = -d && test "$5" = -o || exit 1
test "$6" = "$STAGE/boot"
cp "$4/initramfs" "$6/initramfs"
"""
NAMESPACE = """
mkdir -p "$STAGE/share/ipa2"
printf '%s\\n' "$RELEASE" > "$STAGE/share/ipa2/kernel.release"
mount --bind "$STAGE/share" /usr/share/kernel
mount --bind "$STAGE/lib/modules" /usr/lib/modules
mount --bind "$STAGE/boot" /boot
mount --bind "$STAGE/capture" /usr/sbin/boot-deploy
cmp "$STAGE/capture" "$(command -v boot-deploy)"
test "$(ls /usr/lib/modules)" = "$RELEASE"
mkinitfs -d "$STAGE/boot"
"""


def initramfs(rel):
    boot = Path("boot")
    boot.mkdir()
    shutil.copyfile("Image.gz", boot / "vmlinuz")
    shutil.copyfile("clover.dtb", boot / "sdm660-xiaomi-clover.dtb")
    Path("capture").write_text(CAPTURE)
    Path("capture").chmod(0o700)
    with open("mkinitfs.log", "w") as log:
        subprocess.run(["unshare", "-m", "--propagation", "private", "sh", "-ec", NAMESPACE],
                       env=dict(os.environ, STAGE=str(Path.cwd()), RELEASE=rel),
                       stdout=log, stderr=subprocess.STDOUT, check=True)
    data = (boot / "initramfs").read_bytes()
    buf = ctypes.create_string_buffer(96 * 1024**2)
    size = ctypes.CDLL("libzstd.so.1").ZSTD_decompress(buf, len(buf), data, len(data))
    check(0 < size <= len(buf), "Invalid initramfs")
    files = subprocess.check_output(["cpio", "-it"], input=buf[:size]).decode().splitlines()
    prefix = "usr/lib/modules/" + rel + "/"
    check("init" in files and prefix + "modules.dep" in files, "Wrong initramfs release")
    for module in ["panel-novatek-nt51021", "edt-ft5x06", "msm"]:
        check(any(p.startswith(prefix) and "/" + module + ".ko" in p for p in files), "Missing " + module)


def build_boot(uuid, template=None):
    if template is None:
        template = BOOT.read_bytes()
    cmd = template[64:576].split(b"\0")[0].decode()
    check(f"pmos_root_uuid={uuid}" in cmd.split(), "Template UUID mismatch")
    kernel = Path("Image.gz").read_bytes() + Path("clover.dtb").read_bytes()
    check(b"xiaomi,clover-lte\0" in kernel and b"qcom,sdm630-ipa\0" in kernel, "Wrong DTB")
    Path("combined").write_bytes(kernel)
    subprocess.run(["mkbootimg-osm0sis", "--kernel", "combined", "--ramdisk", "boot/initramfs",
                    "--cmdline", cmd, "--base", "0x0", "--kernel_offset", "0x8000",
                    "--ramdisk_offset", "0x1000000", "--second_offset", "0xf00000",
                    "--tags_offset", "0x100", "--pagesize", "4096", "--header_version", "0",
                    "-o", "boot.img"], check=True)
    blob = Path("boot.img").read_bytes()
    check(len(blob) <= 64 * 1024**2 and blob[:8] == b"ANDROID!", "Bad boot size or format")
    check(blob[12:16] == template[12:16] and blob[20:576] == template[20:576], "Boot header changed")
    k, _, r = struct.unpack_from("<3I", blob, 8)
    start = 4096 + ((k + 4095) // 4096) * 4096
    check(blob[4096:4096+k] == kernel and blob[start:start+r] == Path("boot/initramfs").read_bytes(), "Boot payload mismatch")


# SHA-256 of the compressed initramfs from each release's boot-ipa2.img.
# Only replace modules in the corresponding early boot tree.
TRIAL_RAMDISKS = {
    "fdb60c7e523a9c68622e849c6459980d2dcb7c5582f9ccbca7c9675b0bf11053":
        "7.4.0-clover-ipa2-52990724862-1",  # v0.8.2
    "e535940b60a9783e98d349a7beb666d78c7ffa057e5b4dda41ecc14e4092d1fa":
        "7.4.0-clover-ipa2-52770341771-1",  # v0.5.0
    "45d4c9705d84a6ca547d1d3be18f11df46e9ad53810c9469220f0f74f5ea7fbd":
        "7.4.0-clover-ipa2-52451445706-1",  # v0.2.0
    "f8552b34de637bf6b97f1ce0523b43c0b8df35bbf9449113d95eb60471c603ca":
        "7.4.0-clover-ipa2-52578878304-1",  # v0.3.0
}

# Temporary Fastboot trial for an existing eMMC installation. Carry the
# complete module set separately so early udev still sees only the boot subset.
# The hook runs in the distribution's initramfs immediately before switch_root.
RAM_HOOK = """#!/bin/sh
set -eu
rel=$(uname -r)
test -f "/trial/$rel/modules.dep"
test -d /sysroot/usr/lib/modules
mount -t tmpfs -o nosuid,nodev,mode=0755,size=64m tmpfs /trial-mount
grep -q ' /trial-mount tmpfs ' /proc/mounts
cp -a "/trial/$rel" /trial-mount/
test -s "/trial-mount/$rel/modules.dep"
mount -o move /trial-mount /sysroot/usr/lib/modules
"""


def usb_trial_tree(archive, sha):
    """Accept only a checksummed, same-source and same-config diagnostic tree."""
    check(re.fullmatch("[a-f0-9]{64}", sha) and digest(archive) == sha, "USB tree digest mismatch")
    expected = {"clover.dtb", "cameras.dtb", "reference.dtb", "clover.dts", "config", "source.txt"}
    with zipfile.ZipFile(archive) as z:
        check(len(z.namelist()) == len(expected) + 1
              and set(z.namelist()) == expected | {"SHA256SUMS"}
              and sum(i.file_size for i in z.infolist()) < 2 * 1024**2, "Wrong tree archive")
        sums = z.read("SHA256SUMS").decode().splitlines()
        check(len(sums) == len(expected) and {line[66:] for line in sums} == expected,
              "Incomplete tree checksums")
        for line in sums:
            check(hashlib.sha256(z.read(line[66:])).hexdigest() == line[:64], "Tree checksum mismatch")
        check(z.read("source.txt") == Path("source.txt").read_bytes(), "Kernel source mismatch")
        def config(data):
            return re.sub(rb'^CONFIG_LOCALVERSION="-clover-ipa2-[0-9]+-[0-9]+"$', b'', data, flags=re.M)
        check(config(z.read("config")) == config(Path("config").read_bytes()), "Kernel config mismatch")
        tree = Path("usb-test.dtb")
        tree.write_bytes(z.read("clover.dtb"))
    usb = "/soc@0/usb@a800000"
    check(output("fdtget", tree, "/", "compatible") == "xiaomi,clover-lte qcom,sdm660"
          and output("fdtget", tree, usb, "dr_mode") == "otg"
          and output("fdtget", tree, usb, "role-switch-default-mode") == "peripheral"
          and "usb-role-switch" in output("fdtget", "-p", tree, usb).split()
          and b"xiaomi,clover-pm660-usb\0" in tree.read_bytes(), "Wrong USB board")
    tree.replace("clover.dtb")


def ram_trial(archive, sha, tag, baseline, *tree_args):
    """Repackage the original release ramdisk without root or boot-deploy."""
    check(os.getuid() != 0, "Run unprivileged in a disposable directory")
    check(Path("/proc/device-tree/model").read_bytes() == b"Xiaomi Mi Pad 4 LTE\0", "Wrong model")
    root = output("findmnt", "-nro", "SOURCE", "/")
    match = re.fullmatch(r"/dev/(mmcblk[0-9]+)p[0-9]+", root)
    check(match and Path(f"/sys/block/{match[1]}/device/type").read_text().strip() == "MMC"
          and Path("/dev/disk/by-partlabel/userdata").resolve() == Path(root)
          and output("findmnt", "-nro", "FSTYPE", "/") == "ext4", "Unexpected root")
    uuids = [s.split("=", 1)[1] for s in Path("/proc/cmdline").read_text().split()
             if s.startswith("pmos_root_uuid=")]
    check(len(uuids) == 1 and re.fullmatch("[0-9a-f-]{36}", uuids[0])
          and (Path("/dev/disk/by-uuid") / uuids[0]).resolve() == Path(root), "Root UUID mismatch")
    check(re.fullmatch("[0-9]+-[0-9]+", tag), "Invalid run and attempt")
    installed = TRIAL_RAMDISKS.get(digest(baseline))
    check(installed and (Path("/usr/lib/modules") / installed).is_dir(),
          "Expected the matching installed IPA2 ramdisk")
    check(not list(Path.cwd().iterdir()), "Need an empty directory")
    rel = unpack(archive, sha.removeprefix("sha256:"), tag, ram_only=True)
    modules = Path("lib/modules") / rel
    if tree_args[:1] == ("--pd",):
        check(len(tree_args) >= 3, "Expected USB module archive and SHA-256")
        archive = Path(tree_args[1])
        check(digest(archive) == tree_args[2].removeprefix("sha256:"), "USB archive digest mismatch")
        with zipfile.ZipFile(archive) as z:
            check(z.read("release").decode().strip() == rel and
                  z.read("source.txt").decode().strip() == SOURCE, "USB build mismatch")
            check(z.getinfo("clover-pd.ko").file_size < 4 * 1024**2, "Oversize PD module")
            pd = modules / "extra/clover-pd.ko"
            pd.parent.mkdir(exist_ok=True)
            pd.write_bytes(z.read(pd.name))
            check(f"{digest(pd)}  {pd.name}" in z.read("SHA256SUMS").decode().splitlines(),
                  "PD module digest mismatch")
        check(output("modinfo", "-F", "vermagic", str(pd)).split()[0] == rel and
              not output("modinfo", "-F", "alias", str(pd)) and
              "source:bool" in output("modinfo", "-F", "parmtype", str(pd)).splitlines(),
              "Unexpected PD driver")
        subprocess.run(["depmod", "-b", str(Path.cwd()), rel], check=True)
        tree_args = tree_args[3:]
    if tree_args:
        check(len(tree_args) == 2, "Expected diagnostic tree archive and SHA-256")
        usb_trial_tree(Path(tree_args[0]), tree_args[1].removeprefix("sha256:"))
    for p in [modules, *modules.rglob("*")]:
        p.chmod(0o755 if p.is_dir() else 0o644)
    check(sum(p.stat().st_size for p in modules.rglob("*") if p.is_file()) < 48 * 1024**2,
          "Too many modules for trial tmpfs")

    repack(baseline.read_bytes(), installed, rel, True)
    build_boot(uuids[0])
    print("RAM-only module tree", rel)
    print("Temporary boot.img:", digest(Path("boot.img")))


def repack(data, installed, rel, trial):
    modules = Path("lib/modules") / rel
    zstd = ctypes.CDLL("libzstd.so.1")
    zstd.ZSTD_decompress.restype = zstd.ZSTD_compress.restype = ctypes.c_size_t
    buf = ctypes.create_string_buffer(96 * 1024**2)
    size = zstd.ZSTD_decompress(buf, len(buf), data, len(data))
    check(0 < size <= len(buf), "Invalid baseline ramdisk")
    rd = Path("ramdisk")
    rd.mkdir()
    members = subprocess.check_output(["cpio", "-it"], input=buf[:size]).decode().splitlines()
    check(all(not Path(p).is_absolute() and ".." not in Path(p).parts for p in members),
          "Invalid initramfs path")
    subprocess.run(["cpio", "-id"], input=buf[:size], cwd=rd, check=True)
    old = rd / "usr/lib/modules" / installed
    check(old.is_dir() and "run_hooks /hooks-cleanup" in (rd/"init_2nd.sh").read_text(), "Wrong baseline")
    for file in old.rglob("*"):
        if file.is_file():
            replacement = modules / file.relative_to(old)
            check(replacement.is_file(), f"Missing early boot dependency: {file.name}")
            shutil.copyfile(replacement, file)
    old.rename(old.parent / rel)
    # Early udev must only see aliases for modules present before switch_root.
    subprocess.run(["depmod", "-b", str(rd.resolve()), rel], check=True)
    check((old.parent / rel / "modules.dep").stat().st_size > 0,
          "Missing early module index")
    if trial:
        (rd/"trial").mkdir(mode=0o755)
        (rd/"trial-mount").mkdir(mode=0o755)
        modules.rename(rd/"trial"/rel)
        hook = rd/"hooks-cleanup/80-clover-modules.sh"
        hook.write_text(RAM_HOOK)
        hook.chmod(0o755)
    names = [str(p.relative_to(rd)) for p in sorted(rd.rglob("*"))]
    packed = subprocess.check_output(["cpio", "-o", "-H", "newc", "-R", "0:0", "-0"],
                                     input=("\0".join(names)+"\0").encode(), cwd=rd)
    check(subprocess.check_output(["cpio", "-it"], input=packed).decode().splitlines() == names,
          "Ramdisk list mismatch")
    size = zstd.ZSTD_compress(buf, len(buf), packed, len(packed), 5)
    check(0 < size <= len(buf), "Ramdisk compression failed")
    data = buf[:size]
    check(zstd.ZSTD_decompress(buf, len(buf), data, len(data)) == len(packed)
          and buf[:len(packed)] == packed, "Ramdisk round trip failed")
    Path("boot").mkdir()
    Path("boot/initramfs").write_bytes(data)


def ota(installed):
    """Offline only. Read a partition copy, never a block device."""
    rel = Path("release").read_text().strip()
    for abi in (installed, rel):
        check(re.fullmatch(r"[0-9.]+-clover-ipa2-[0-9]+-[0-9]+", abi), "Unexpected kernel ABI")
    image = Path("before.img")
    check(image.is_file() and image.stat().st_size == 64*1024**2, "Need a boot copy")
    old = image.read_bytes()
    k, _, size, _, second, _, _, page, version = struct.unpack_from("<9I", old, 8)
    check(old[:8] == b"ANDROID!" and (page, second, version) == (4096, 0, 0), "Boot format")
    start = page + ((k + page-1)//page)*page
    check(k and size and start+size <= len(old), "Missing boot payload")
    for compressed, expected in [(old[page:page+k], installed), (Path("Image.gz").read_bytes(), rel)]:
        stream = zlib.decompressobj(wbits=31)
        raw = stream.decompress(compressed, 96*1024**2)
        check(stream.eof and f"Linux version {expected} ".encode() in raw, "Kernel ABI mismatch")
        del raw
    cmd = old[64:576].split(b"\0")[0].decode()
    uuids = [v.split("=")[1] for v in cmd.split() if v.startswith("pmos_root_uuid=")]
    check(len(uuids) == 1 and re.fullmatch("[a-f0-9-]{36}", uuids[0]), "Missing UUID")
    check(f"pmos_root_uuid={uuids[0]}" in Path("/proc/cmdline").read_text().split(), "Root mismatch")
    pd = Path("lib/modules") / rel / "extra/clover-pd.ko"
    check(output("modinfo", "-F", "vermagic", str(pd)).split()[0] == rel and
          not output("modinfo", "-F", "alias", str(pd)) and
          "source:bool" in output("modinfo", "-F", "parmtype", str(pd)).splitlines(), "Wrong USB module")
    check(output("fdtget", "clover.dtb", "/", "model") == "Xiaomi Mi Pad 4 LTE"
          and output("fdtget", "clover.dtb", "/soc@0/usb@a800000", "dr_mode") == "otg", "Wrong DTB")
    subprocess.run(["depmod", "-b", str(Path.cwd()), rel], check=True)
    verify_modules(rel)
    for path in [pd.parents[1], *pd.parents[1].rglob("*")]:
        path.chmod(0o755 if path.is_dir() else 0o644)
    repack(old[start:start+size], installed, rel, False)
    suffix = " modprobe.blacklist=hci_uart"
    base = cmd.removesuffix(suffix)
    check("modprobe.blacklist=" not in base, "Custom module policy")
    build_boot(uuids[0], old[:64] + base.encode().ljust(512, b"\0"))
    if base != cmd:
        subprocess.run([sys.executable, "-I", "bt.py", "boot.img", "local.img"], check=True)
        new = Path("local.img").read_bytes()
    else:
        new = Path("boot.img").read_bytes()
    check(new[64:576] == old[64:576], "Boot arguments changed")
    if installed == rel:
        check(new[8:12] == old[8:12] and new[page:page+k] == old[page:page+k], "Reused kernel ABI")
        new = old
    with Path("after.img").open("xb") as dest:
        dest.write(new.ljust(len(old), b"\0"))
        dest.flush()
        os.fsync(dest.fileno())


def main():
    os.umask(0o077)
    if sys.argv[1:2] == ["--ota"] and len(sys.argv) == 3:
        return ota(sys.argv[2])
    if sys.argv[1:2] == ["--ram-trial"]:
        _, _, archive, sha, tag, baseline, *tree_args = sys.argv
        return ram_trial(Path(archive), sha, tag, Path(baseline), *tree_args)
    uuid = sd_guard()
    archive, sha, tag = sys.argv[1:]
    check(re.fullmatch("[0-9]+-[0-9]+", tag), "Invalid run and attempt")
    check(shutil.disk_usage("/").free > 2 * 1024**3, "Insufficient space")
    original = digest(BOOT)
    BASE.mkdir(exist_ok=True, mode=0o700)
    check(BASE.stat().st_uid == 0 and BASE.stat().st_mode & 0o077 == 0 and not BASE.is_symlink(), "Unsafe staging area")
    work = BASE / tag
    work.mkdir()
    shutil.copyfile(archive, work / "artifact.zip")
    os.chdir(work)
    rel = unpack(Path("artifact.zip"), sha.removeprefix("sha256:"), tag)
    initramfs(rel)
    build_boot(uuid)
    check(original == digest(BOOT) and sd_guard() == uuid, "Baseline changed")
    # Make modules readable for userspace queries. Only publish after all checks.
    module_dir = Path("lib/modules") / rel
    for p in [module_dir, *module_dir.rglob("*")]:
        p.chmod(0o755 if p.is_dir() else 0o644)
    module_dir.rename(Path("/usr/lib/modules") / rel)
    for item in ["artifact.zip", "modules.tar", "combined", "Image.gz", "clover.dtb"]:
        Path(item).unlink()
    shutil.rmtree("boot")
    os.sync()
    print("Installed separate modules:", rel)
    print("Unmodified original:", original)
    print("Temporary boot.img:", digest(Path("boot.img")))


if __name__ == "__main__":
    main()

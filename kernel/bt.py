#!/usr/bin/python3 -I
"""Derive a temporary, SD-specific IPA2 image with a conservative Bluetooth UART."""
from pathlib import Path
from tempfile import TemporaryDirectory
import struct
import subprocess as sp
import os
import sys
import zlib
import hashlib
import re


def check(ok, msg):
    if not ok:
        raise SystemExit(msg)


def digest(b):
    return hashlib.sha256(b).hexdigest()


def run(*args):
    return sp.check_output(args)


src, dest = map(Path, sys.argv[1:])
os.umask(0o077)
blob = src.read_bytes()
check(blob[:8] == b'ANDROID!' and len(blob) <= 64*1024**2, 'Expected Android boot v0')
size, _, rdsize, _, second, _, _, page, version = struct.unpack_from('<9I', blob, 8)
check((second, page, version) == (0, 4096, 0), 'Unexpected header')
idx = page + (size+page-1)//page*page
ramdisk = blob[idx:idx+rdsize]
check(len(ramdisk) == rdsize and ramdisk.startswith(bytes.fromhex('28b52ffd')), 'Bad initramfs')
cmd = blob[64:576].split(b'\0')[0].decode()
check('pmos_root_uuid=' in cmd, 'Root UUID missing')
check('modprobe.blacklist=' not in cmd, 'Existing module policy')
cmd += ' modprobe.blacklist=hci_uart'
check(len(cmd) < 512, 'Boot arguments too long')
combined = blob[page:page+size]
gzip = zlib.decompressobj(wbits=31)
gzip.decompress(combined)
tree = gzip.unused_data
check(gzip.eof and tree.startswith(bytes.fromhex('d00dfeed')), 'No appended DTB')
kernel = combined[:-len(tree)]
with TemporaryDirectory() as d:
    dtb = Path(d)/'clover.dtb'
    dtb.write_bytes(tree)
    uart = '/soc@0/serial@c1af000'
    bt = uart+'/bluetooth'
    def get(node, prop):
        return run('fdtget', dtb, node, prop).strip()
    check(get('/', 'model') == b'Xiaomi Mi Pad 4 LTE', 'Wrong tablet')
    check(get('/soc@0/ipa@147c0000', 'status') == b'okay', 'No IPA')
    check(get(bt, 'compatible') == b'qcom,wcn3990-bt', 'Wrong controller')
    check(get(bt, 'max-speed') == b'3200000', 'Unexpected original speed')
    check(get(uart, 'dma-names') == b'tx rx', 'Unexpected UART setup')
    before = run('dtc','-q','-I','dtb','-O','dts',dtb).splitlines()
    run('fdtput','-d',dtb,uart,'dmas','dma-names')
    run('fdtput','-t','u',dtb,bt,'max-speed','921600')
    # Mirror bootmac's device-specific address in Bluetooth byte order.
    addr = run('/usr/bin/bootmac', '-b', '-g').strip().decode()
    check(re.fullmatch(r'(?:[A-Fa-f0-9]{2}:){5}[A-Fa-f0-9]{2}', addr), 'Invalid bootmac output')
    octets = list(bytes.fromhex(addr.replace(':', ''))[::-1])
    check(any(octets) and 'local-bd-address' not in run('fdtget','-p',dtb,bt).decode(), 'Unexpected address')
    run('fdtput', '-t', 'bu', dtb, bt, 'local-bd-address', *map(str, octets))
    check(list(map(int,run('fdtget','-t','bu',dtb,bt,'local-bd-address').split())) == octets, 'Bad address')
    after = run('dtc','-q','-I','dtb','-O','dts',dtb).splitlines()
    check(len(before)-len(after) == 1 and get(bt, 'max-speed') == b'921600', 'Unexpected DT changes')
    check(not {b'dmas', b'dma-names'} & set(run('fdtget','-p',dtb,uart).split()), 'DMA references left')
    check(get('/soc@0/ipa@147c0000', 'status') == b'okay', 'IPA changed')
    path = Path(d)
    new_kernel = kernel + dtb.read_bytes()
    (path/'kernel').write_bytes(new_kernel)
    (path/'rd').write_bytes(ramdisk)
    run('mkbootimg-osm0sis','--kernel',path/'kernel','--ramdisk',path/'rd','--cmdline',cmd,
        '--base','0','--kernel_offset','0x8000','--ramdisk_offset','0x1000000',
        '--second_offset','0xf00000','--tags_offset','0x100','--pagesize','4096',
        '--header_version','0','-o',path/'boot.img')
    result = (path/'boot.img').read_bytes()
    offset = page+(len(new_kernel)+page-1)//page*page
    check(result[12:64] == blob[12:64] and result[64:576] == cmd.encode().ljust(512, b'\0')
          and result[page:page+len(new_kernel)] == new_kernel
          and result[offset:offset+rdsize] == ramdisk and len(result)<=64*1024**2, 'Image mismatch')
    with dest.open('xb') as f:
        f.write(result)
    print('Original', digest(blob))
    print('BT test', digest(result))

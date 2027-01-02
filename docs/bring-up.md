# Mi Pad 4 LTE bring-up notes

See the [desktop integration rules](../desktop/AGENTS.md), [UI guide](ui.md) and [desktop checks](desktop-checks.md) for session setup, design and XWayland lifecycle testing. The packaged labwc retains XWayland compatibility. Fcitx5 runs without the XCB or XIM add-ons, so XWayland can exit when idle. Legacy applications that rely exclusively on XIM may need a separate input configuration.

Tested from microSD with temporary fastboot boot on the 8-inch LTE hardware. Linux 7.2.15-sdm660 identified the device correctly. The USB SSH connection, charging indication, 1920 × 1200 landscape session, touch panel and panel buttons worked. BlueZ powered up and discovered nearby devices. Wi-Fi scanning worked. Peripheral pairing and reconnect, sustained Wi-Fi, sound, suspend and internal installation require separate tests.

* The 8-inch screen reports `generic ft5x06 (3b)` over I²C. Its touch ranges are 1200 × 1920. Explicitly map the device to DSI-1 and retain native touch. On the tested labwc 0.20.3 setup, forcing mouse emulation without a physical pointer prevented GTK clicks. Mapping the output and adding the Plus port's 90-degree calibration together rotated the coordinates twice. Use the identity matrix and let the mapped output rotate the input. Run `clover-touch-check` from a desktop terminal for a three-point check. Escape cancels.
* TinyDM launches labwc via dbus-run-session. Without a session bus, the Bluetooth daemon can be online while Blueman fails to start. Mako handles desktop notifications.
* The [Plus touch mapping script](https://github.com/zhoulei135770/xiaomipad4plus_postmarketos_Desktop_linux/blob/main/tools/device/tablet-touch-matrix) and [panel layout](https://github.com/zhoulei135770/xiaomipad4plus_postmarketos_Desktop_linux/blob/main/debian/configs/home/zhoulei/.config/lxqt/panel.conf) informed this setup. Its Goodix I²C binding is specific to the Plus.
* The kernel enumerated internal flash and the removable card differently from recovery. Always verify the storage type, size, filesystem UUID and mount source. Avoid hard-coded block numbering. Original firmware partitions are still needed for read-only firmware retrieval.

## Terminal fonts

Foot 1.29.0 originally used 8 pt DejaVu Sans Mono. A Chinese character probe matched the Korean CJK variant. At 150% scale on the 8-inch display, the [new default](../desktop/foot.ini) rendered 12 pt JetBrains Mono at 24 physical pixels with a 14 × 33 pixel cell. A test window showed aligned Chinese and Latin columns, box drawing, bold and italic text, Git and folder icons, and emoji. With the touch keyboard open, the compositor fitted 96 columns and 19 rows. The existing terminal sessions were left open.

For the live test, only the four regular, bold, italic and bold italic faces and the mono symbol font were extracted from verified Alpine packages (about 3.5 MiB total). The image uses the distribution packages and validates the resolved families. It has not yet been boot-tested with these defaults.

### Alacritty and Foot on the 8-inch tablet

After removing the user-local Ghostty trial, we tested Alpine community's Alacritty 0.17.0 on Wayland. Its log identified FD512, Mesa 26.3.3 and an OpenGL ES 3.1 context with the GLES 2 renderer. An isolated 2.5-second kernel trace restricted to each test process and its threads counted 52 `msm_gpu_submit` events for Alacritty and zero for Foot during the same scrolling exercise. Both windows still went through labwc. Alacritty is installed only on the development tablet.

The test used 12 pt JetBrains Mono at 150% scale, 14 × 33 pixel cells, 96 × 18 terminal grids and 1,000 lines of scrollback. We alternated individual windows with the original OpenCode session still running in another Foot window. Each cell below reports the median of three runs. Memory and CPU time are for the terminal process alone.

| Measurement | Foot 1.29 | Alacritty 0.17 |
| --- | ---: | ---: |
| Process launch to first cursor reply | 358 ms | 706 ms |
| Idle PSS | 11.6 MiB | 61.5 MiB |
| PSS after 10,000 colored bilingual lines | 13.0 MiB | 63.7 MiB |
| Time to process those lines and reply | 118 ms | 163 ms |
| CPU time for 90 single-line updates | 0.42 s | 0.47 s |
| CPU time for 90 whole-screen updates | 2.08 s | 0.49 s |

Both paced tests ran at 30 updates per second and included 220 ms to settle. The second rewrote all 18 rows with changing text, colors and a status line. An additional run recorded 90 Wayland surface commits from each emulator during that interval. The workload simulated an interactive text UI. It did not measure OpenCode itself, actual display frame rate, total system energy or input-to-display latency. The burst measurement used terminal cursor replies.

### Ghostty trial on the 8-inch tablet

Foot was the default during this test. The user-local Ghostty installation was removed afterwards. Alpine edge/testing package `1.4.0_git20261209-r1` reports `1.4.1-dev`. The Wayland EGL probe returned desktop OpenGL 3.1 on FD512 with Mesa 26.3.3. Requesting 4.3 returned EGL_BAD_MATCH. [Ghostty 1.4 requires desktop OpenGL 4.3](https://ghostty.org/docs/install/release-notes/1-4-0). The launcher uses llvmpipe for Ghostty, Cairo for its GTK widgets and no llvmpipe worker threads. A probe started inside the terminal still reported FD512.

The following are medians of three runs per emulator at 96 columns × 18 rows, 12 pt JetBrains Mono and 150% scale on the same running session. Each run started a new process. An existing Foot window with OpenCode remained open. PSS is proportional memory from the emulator process alone. The workload was a small Rust PTY client. It queried cursor position to check readiness and to delimit bursts.

| Measurement | Foot 1.29 | Ghostty with llvmpipe |
| --- | ---: | ---: |
| Launch to first cursor reply | 337 ms | 2690 ms |
| Idle PSS | 11.4 MiB | 178.3 MiB |
| Time to process 10,000 colored bilingual lines | 127 ms | 107 ms |
| PSS after burst | 12.8 MiB | 184.4 MiB |
| Process CPU time for 90 updates at 30 Hz plus 220 ms settling | 0.42 s | 3.40 s |

Cursor replies measure terminal processing. The display can skip intermediate frames, so the burst result cannot establish scrolling smoothness. The Ghostty renderer used about one CPU core even with a stationary prompt and cursor blinking disabled. A separate launcher test confirmed two tabs in the same process. Sampled PSS rose from about 177 to 203 MiB in that window. Keep the trial out of the default image pending a more efficient renderer.

## OpenCode terminal test

On the 8-inch tablet we verified the [2.7.0 ARM64 musl archive](https://github.com/anomalyco/opencode/releases/tag/v2.7.0) and extracted the executable on tmpfs. The device had no Node.js runtime. With an isolated home, separate temporary directory and empty workspace, `opencode --standalone` displayed the prompt in a pseudo-terminal and exited with status 0. The musl loader resolved libstdc++, libc and libgcc_s. The model list included `opencode/deepseek-v4.1-flash-free` at test time. No inference request was sent. Model availability and billing are provider-controlled. This test did not boot a new image.

## LTE data is unavailable on the stock 7.2.15-sdm660 build

The 8-inch device reported a present, ready USIM over QMI on QRTR node 0. A single manual radio test showed LTE registration and packet-service attachment at 4 and 12 seconds. By 30 seconds the modem had restarted with `ipa_util.c:1089:IPA Assert`. The Wi-Fi firmware also crashed and recovered. A fresh Wi-Fi scan worked. No mobile data session was requested. This image does not force the radio online or retry on a timer.

The running device tree had no IPA node, the IPA module lacked this SoC's hardware match and no cellular network interface appeared. An APN alone cannot supply that interface. The [community IPA v2 series](https://lore.kernel.org/netdev/20261222-qcom-ipa2-support-v4-0-ac7b6601260d@mainlining.org/) reports data on the Plus. The [experimental SDM660 tree](https://github.com/sdm660-mainline/linux/commit/e760b11d5baab0439c601334a3bce247f62ba96a) enables IPA and its BAM transport in the shared clover device tree. Neither has been validated on this 8-inch tablet. A test kernel needs its own matching modules, DTB and initramfs. Keep the working microSD boot path available.

## Resource use on one 4 GB tablet

On an idle 7.4 microSD boot with LTE connected, Bluetooth powered on, Firefox closed and the keyboard hidden, Linux reported 2,898 MiB available out of 3,632 MiB. Swap usage was zero. Total CPU busy time was 1.3% over ten seconds. This is a snapshot. Bluetooth discovery in a busy area can temporarily consume substantially more CPU.

Before the on-demand change, the combined PSS of labwc, LXQt Panel, its policy agent, Xwayland, Mako and swaybg was 133 MiB. Including Fcitx and the network applet brought it to 168 MiB. Blueman's two tray processes used another 64 MiB. Opening the on-screen keyboard used about 6 MiB in a separate sample. Other applications, cached graphics and file sharing change these figures.

For context, a temporary `postmarketos-ui-lxqt` session in a separate namespace on this tablet used about 196 MiB PSS including Xvfb, Openbox, PCManFM-Qt, LXQt services, Fcitx and the network applet. This was a second session with shared libraries, no system bus or physical display and incomplete power management. The figures cover different processes. A full Xorg boot would be needed to measure the difference fairly.

Three read-only runs bypassing the Linux page cache produced the following medians. Each run used 48 sequential 1 MiB reads and 512 random 4 KiB reads, one at a time. The eMMC test used the Android system partition. The microSD test used the running Linux root partition.

| Storage | Sequential MiB/s | Random 4 KiB reads/s |
|---|---:|---:|
| Internal eMMC | 204.0 | 1,762 |
| Test microSD | 69.9 | 887 |

No writes or internal installation were involved. Application launch times also depend on CPU, decompression and caches.

## Optional 8-inch IPA v2 experiment

The [separate workflow](https://github.com/GaryChangCN/clover-nura-pc/actions/workflows/ipa2.yml) builds the community [SDM660 7.4 IPA2 tree](https://github.com/sdm660-mainline/linux/tree/36d4d5d5474c8c87fae54d06e3bfd12f0841d032) on GitHub ARM64. The pin includes BAM, IOMMU grouping, IPA 2.6L and the clover enablement. The SDM660 shares the `qcom,sdm630-ipa` compatible. The base configuration comes from Nura's 7.2.15-sdm660 kernel. Each build has a distinct release suffix. CI checks the model, display, touchscreen and IPA/BAM nodes, and packages modules with the matching image. The desktop workflow can now consume this kernel as a second, optional boot image. The steps below document the original manual path for a pre-existing SD installation.

### Installation on an existing microSD system

Skip this section if the release already includes boot-ipa2.img and its matching root partition. Use a trusted successful workflow run and inspect the source before deploying. The following steps assume this repository's ext4 microSD setup and the original, matching temporary boot image saved on the host. Keep its SHA-256 and Fastboot command available. Do not start if you cannot reach Fastboot with the hardware keys.

1. While booted into the working microSD Linux system, verify USB SSH with a pinned host key. Run `bash kernel/stream.sh RUN_ID ATTEMPT SSH_ALIAS` in this checkout. Set `CLOVER_SSH_CONFIG` for a separate SSH config. This pipes the GitHub ZIP through the host into a new private directory in the tablet user's home. No GitHub token goes on the tablet. Check the printed digest against the run.
2. Copy the reviewed `kernel/stage.py` to the tablet. On the tablet run `sudo python3 -I stage.py "$HOME/.clover-ipa2-RUN_ID-ATTEMPT/artifact.zip" sha256:DIGEST RUN_ID-ATTEMPT` with the printed values. It checks the model, SD root, UUID, artifact, modules and boot payload. It uses a private mount namespace to generate the matching initramfs, intercepts boot-deploy with a copy-only helper, and installs only the new version under `/usr/lib/modules`. Neither the existing boot files nor the Android boot partition need an update.
3. Copy only `/var/lib/clover-ipa2/RUN_ID-ATTEMPT/boot.img` from the tablet to a separate location on the host using SSH with sudo. Confirm its SHA-256 against the printed temporary image digest. Remove the verified transfer ZIP from the tablet after staging. Keep both boot images tied to this same microSD UUID.
4. Shut down cleanly. Enter Fastboot with volume down and power, then use `fastboot -s SERIAL boot /path/to/experimental/boot.img`. The host must have the image before the tablet enters Fastboot. For rollback repeat with the original image. Do not expect a normal reboot to start Android unless the original eMMC boot partition has been verified intact. Avoid disk writes from Android to the Linux card.
5. Verify `uname -r`, the SD root, display, touch, USB, Wi-Fi, Bluetooth, kernel messages and IPA network device before attempting any radio or data session. The workflow does not configure an APN or enable automatic modem retries. The presence of a network interface alone does not establish working mobile data.

### 8-inch IPA2 test results

The first IPA2 build booted from microSD as 7.4.0-clover-ipa2-52451445706-1. The 2.6L driver exposed rmnet_ipa0. LTE registration persisted past the old crash interval. IPv4 DNS and HTTPS succeeded with Wi-Fi disconnected, including real pages in Firefox. The data session was stopped and reconnected. This test does not establish long-term stability, roaming, voice, SMS, IPv6, or suspend support. Bluetooth failed on this boot during a QCA firmware download, and the controller did not recover in place. Keep the previous boot image.

Current builds install the Rust LTE helper with the desktop. To update an older IPA2 installation, verify the matching ARM64 artifact, set `ui_dir` to its extracted directory and check its dependencies (libqmi, libqrtr, qmicli, iproute2 and NetworkManager). Stop an existing session using its original helper before replacing it. Run these steps only when a mobile data connection is wanted.

```sh
sudo install -Dm755 "$ui_dir/clover-lte" /usr/local/sbin/clover-lte
sudo install -Dm644 kernel/clover-lte.desktop /usr/local/share/applications/clover-lte.desktop
sudo /usr/local/sbin/clover-lte on
/usr/local/sbin/clover-lte status
# When finished:
sudo /usr/local/sbin/clover-lte off
```

The helper checks for non-roaming LTE at connection time, reads the attached APN, maps the modem's RX to the AP's TX and vice versa, and uses plain QMAP on mux 1. One QMI WDS client holds the data session open. NetworkManager handles addressing, DNS and routing with a temporary metered profile and a high route metric to prefer Wi-Fi. Mobile data must be started manually after a reboot. No personal APN, SIM identifiers or provider addresses are included. No Android services are required.

### Firefox with hardware rendering

On Adreno 512 / Mesa 26.3.3 we saw recurring black blocks in the browser toolbar. The affected process was started over SSH without the Nura SDM660 profile setting. `scripts/firefox.sh` uses native Wayland and includes `noblit` in `FD_MESA_DEBUG` even outside a login shell. Labwc invokes local helpers by absolute path because TinyDM may omit /usr/local/bin from PATH.

Software rendering was useful as a diagnostic control. The current setup keeps GPU rendering enabled for both Firefox and labwc. On the 8-inch device, kernel tracing showed the Firefox Renderer thread submitting work to the GPU. We sampled 88 toolbar frames during 36 local page loads and 87 during a live web test. No large dark rectangles recurred in those samples. The user also confirmed normal refresh and scrolling. This does not establish that all sites or video decoding are hardware accelerated.

With Firefox 162.0.1 and the installed v0.2.0 kernel, a silent, synthetic 1280 × 720 H.264 MP4 at 30 fps was opened in a disposable profile via the regular Wayland launcher. The RDD log first reported failed VA-API initialization. The V4L2-DRM decoder initialized with `hw: "true"`, then `CreateImageV4L2` reported a DMA-BUF allocation error. Firefox disabled hardware decoding for that playback and produced H.264 frames with `hw: "false"`. An open render node or an active Venus controller alone is insufficient evidence of sustained hardware decode. A separate VP9 test coincided with loss of the SSH session. No VP9 conclusion or causal diagnosis is available from that observation.

When upgrading from the short-lived software test, remove only its `/usr/lib/firefox/defaults/pref/clover.js` and replace the launcher before restarting Firefox. Avoid overriding user preferences globally.

### Firefox Venus H264

On v0.3.0 with Firefox 162.0.1 and Alpine FFmpeg 9.1-r1, the stand-alone
`h264_v4l2m2m` decoder produced 90 NV12 frames. Stock Firefox initialized
hardware decoding, failed in CreateImageV4L2 on its first frame and then
selected a software decoder. The wrapper supplied a mapped NV12 frame
where Firefox expected a DRM PRIME descriptor.

The [FFmpeg patch](../scripts/ffmpeg-venus.patch) negotiates DRM PRIME,
exports one linear Venus NV12 object with explicit Y and UV offsets and
holds the capture slot for the lifetime of the frame. Packet timing is
matched by presentation timestamp to handle reordered frames. Only the
H.264 V4L2 decoder is enabled in this build. The launcher looks up the
decoder by name. Its node changed from video6 to video7 across a restart.
The system libraries, Firefox preferences and sandbox are unchanged.

| Local test at 30 fps | Firefox decoder output | Observation |
| --- | --- | --- |
| 1280 × 720, 12 s | 360 hardware frames | Visible test pattern, 360 again after reboot |
| 1920 × 1080, 8 s | 240 hardware frames | Visible pattern, repeated with silent AAC via the installed launcher |
| 1280 × 720, hardware decoding disabled in a disposable profile | 360 software frames | No decoder errors |

On the reboot check the Venus interrupt count rose from 5 to 696 and
runtime power returned to suspended after exit. These are decoded frame
counts, not measurements of display drops.

The HTTP control used a 24 s 720p file with byte ranges over USB. On a
backward seek the first build delivered two stale pictures ahead of
the target. The revised flush callback retires both queues and opens
new ones on the next decode request. After forward and backward seeks
the first returned frames covered the requested timestamps, and decoding
continued in hardware through the last frame. Adaptive streams, VP9,
AV1, protected content and sustained playback remain unverified.

To repeat, open a local muted H.264 test page in a fresh profile via
`/usr/local/bin/clover-firefox -no-remote -profile "$profile" "$url"`
with `MOZ_LOG=PlatformDecoderModule:5,FFmpegVideo:5,MediaFormatReader:4`.
Check the sequence of V4L2 output timestamps, video ReturnOutput counts,
errors and software fallback together with `grep venus /proc/interrupts`.
Use `CLOVER_VENUS=0` for the distribution library control. Close existing
instances before testing the ordinary launcher. Alpine package changes
disable the private library until its source, checksum and package guards
are reviewed together. Rebuild inputs and license are in
`/usr/local/share/clover/ffmpeg/` on the tablet.

### Search suggestions alternating between frames

On the 8-inch tablet with Mesa 26.3.3 and wlroots 0.20, the suggestion area on the Baidu homepage sometimes alternated between two previously seen images after English input. The top edge of the search box stayed in place. It also happened with direct key events that bypassed the touch keyboard. Changing Firefox partial presentation settings, disabling DMA-BUF or adding Freedreno flags did not consistently prevent it. Those experiments used disposable profiles.

Forcing full redraws with `WLR_SCENE_DEBUG_DAMAGE=rerender` stopped the alternation, but the user reported slower interaction across the desktop. TinyDM now sets only `WLR_RENDER_NO_EXPLICIT_SYNC=1` in `/etc/tinydm.d/env-wayland.d/90-clover-render.sh` before labwc starts. This changes wlroots renderer synchronization across the session and keeps GPU rendering and normal damage tracking. The test isolates a dependency on the synchronization path. The underlying fault could still be in wlroots, Mesa or the kernel.

We used a disposable Firefox profile in landscape at 150% scale with the touch keyboard open. An offline page incremented a number in six fixed rows every 450 ms. We hashed the same visible region of rows 3–5 in three 4.1-second capture runs per configuration. Each return to a previously seen image after an intervening change counted once per transition. Consecutive identical samples counted as one image.

| Partial redraw mode | Samples | Returns per run |
| --- | ---: | --- |
| Default synchronization | 488 | 20, 10, 11 |
| Explicit synchronization disabled | 492 | 0, 0, 0 |

Ten Baidu input sequences across two sessions with explicit sync disabled showed no sustained alternation after typing stopped. These included backspace and direct key events. Live suggestions can legitimately repeat during edits, so only the offline page was used for counting returns.

A separate Wayland test updated a small patch on every capture cycle and a larger patch every tenth cycle. In 3.1 seconds it completed 62 cycles with forced full redraws and 93 with partial redraws and explicit sync disabled. Capture itself can trigger redraws. These counts measure the test loop only. Display frame rate and power usage remain unmeasured.

After a driver update, save open work, move the TinyDM override outside its sourced directory and log back in. Check the labwc environment, then repeat the offline test and the live typing, deletion and scrolling tests. Restore the override and log back in if the problem returns.

### WCN3990 power cycle

In v0.3.0 the Settings switch turned BlueZ Powered and Discovering off.
After one request to turn power back on, crbtfw21.tlv timed out (-110).
The kernel's own retries failed. The receive worker waited inside
hci_event_packet immediately after vendor event dispatch, and the other
worker waited in msft_do_open. Both were blocked on the HCI device lock.
On the pinned kernel, msft_vendor_evt returns with that lock held if the
vendor event is shorter than the MSFT prefix. The running module's branch
skips mutex_unlock. The [patch](../kernel/msft-vendor-unlock.patch) takes
the existing unlock path and was checked against the pinned source.

The old kernel recovered after syncing, remounting userdata read-only
and restarting through SysRq. The controller powered on around 34 s.
A five-second discovery found 23 devices and stopped. No pairing took
place. This confirms recovery only.

The patched Actions build
used the same DTB and kernel configuration as v0.3.0 except for the
kernel release name. The compiled short-event branch now jumps to
mutex_unlock. The generic package digest matched the build log. Only
the tablet generated the device-specific boot image.

Fastboot loaded the trial with the matching module tree mounted on
tmpfs. The active Bluetooth module matched the patched artifact. Three
off/on cycles in Settings completed with discovery after each. The
second shutdown also stopped an active scan. After the third shutdown,
closing and reopening Settings correctly showed Bluetooth off. The
three UART setups each took about 1.71 seconds. No firmware timeout,
retry or blocked HCI worker was observed. Pairing was not tested.

Normal reboot restored the v0.3.0 kernel and on-disk modules. The boot
and recovery partition digests and the distribution boot file were
unchanged. A second temporary boot automatically powered on the controller.
A four-second scan found 24 devices and stopped. A temporary boot does
not upgrade the installed kernel.

### Optional IPA2 Bluetooth startup workaround

The 8-inch LTE tablet with WCN3990 loaded firmware on the first attempt but could stall during the second power-up with a TLV timeout (-110). Repeating the download after the modem was already running also failed. In the failing state, kernel workers could hang during shutdown.

The test image uses a 921600 baud UART without DMA. It supplies the same address as the tablet's bootmac utility in the device tree. The SD startup hook delays hci_uart until at least 32 seconds after boot, masks the redundant bootmac Bluetooth rule for this boot and clears the Bluetooth software block. The desktop does not start Blueman on login. This experimental image enables the Bluetooth radio on boot. The earlier images keep their normal startup sequence.

Use the existing IPA2 installation on the tablet with bootmac, fdtget, fdtput, dtc and mkbootimg-osm0sis installed. Review the scripts before running them on the tablet. For a previous desktop version, remove the automatic Blueman launch from the active labwc autostart to avoid power cycling during initialization. Check for per-user overrides. Run from the project root with `ui_dir` pointing to the verified, extracted Rust artifact. Substitute the staged run directory as needed.

```sh
dir=/var/lib/clover-ipa2/52451445706-1
sudo python3 -I kernel/bt.py "$dir/boot.img" "$dir/boot-bt2.img"
sudo install -Dm755 "$ui_dir/clover-bt-unblock" /usr/local/sbin/clover-bt-unblock
sudo /usr/local/sbin/clover-bt-unblock --verify
sudo install -Dm755 kernel/bt-start.sh /etc/local.d/clover-bt.start
sudo rc-update add local default
```

Copy only the new boot image to a private host directory and verify its SHA-256 against the script output. It contains a device-specific address and SD UUID. Do not publish it. Use temporary `fastboot boot boot-bt2.img` with the matching SD card. Retain the previous images. Booting one of the previous images bypasses the hook.

After one cold start, BlueZ reported powered and pairable. The controller address matched bootmac. Both BR/EDR and LE scans produced discovery events while LTE stayed connected. No new QCA timeouts were seen. Keep Bluetooth on for this test. Turning it off and on again may reproduce the driver hang. Keyboard and mouse pairing, reconnect, suspend and repeated boot stability still need testing. Check `/run/clover-bt.log`, `bluetoothctl show` and the kernel log before relying on this configuration.

## Tablet controls

This is a development build on the 8-inch LTE tablet using the v0.2.0 eMMC installation and 7.4 IPA2 kernel. The user reported an always-on display, no audible playback, ineffective volume keys and no camera. The following results come from the labwc session at 150% scale. The updated programs were installed under the user's home, leaving the system programs, boot partitions and unmounted rescue card in place.

- **Display.** The physical power and volume inputs exist and elogind ignores the power key. Labwc forwards XF86PowerOff on release. The Dock uses ext-idle-notify and wlr-output-power-management on DSI-1. Like the [labwc integration guide](https://labwc.github.io/integration.html), it preserves the output layout. With simulated Wayland key events, DRM DPMS went On → Off → On. A separate 30-second idle test reached Off and the next simulated power key restored On. The default of 180 seconds was restored. Test physical buttons, video idle inhibitors and touch after waking. Manual blanking uses the power key to wake. This provides neither a screen lock nor system suspend.
- **Audio.** The sound card was present but PipeWire and WirePlumber were absent from the running session. The original UCM selected an unplugged headset microphone. The actual ALSA jack controls are Mic Jack and Headphone Jack. On a card with no speaker route, marking headphones unavailable also disabled the only duplex profile. With the revised UCM and audio services restarted, HiFi selected Headphones and Mic. A two-second mono capture at 48 kHz to /dev/null gave a nonzero meter reading, reaching roughly 5–7% with ADC1 set to 3 (+18 dB). The PCM closed afterwards. There was no controlled speech test. Simulated volume keys changed the reported sink level from 40% to 35% and back, and the visible slider followed. Audible playback remains unverified.
- **Radios.** Each off control opened a confirmation dialog. Cancelling left Bluetooth powered, with Wi-Fi and 4G still connected. During navigation a simulated key toggled the metered preference. The original metered setting and Wi-Fi priority were restored and verified. No pairing, radio changes or data disconnect were performed. The LTE action uses pkexec with the local policy agent to stop the managed WDS session. Admin authentication and the disconnect itself are untested. The modem may remain registered. No power saving has been measured. Preserve the [WCN3990 startup precautions](#optional-ipa2-bluetooth-startup-workaround).
- **Camera.** The live tree disables CAMSS and CCI. Both video nodes belong to Venus, and PipeWire has no camera source. The app disabled its shutter. A synthetic GStreamer frame produced the expected 2,073,600 bytes of RGB data at 960 × 720. Neither preview from a real sensor nor image quality is verified. The vendor files mention OV13855 and S5K5E8. Verify sensor IDs, supplies, MCLK, reset and CSI endpoints against [Xiaomi's board source](https://github.com/MiCode/Xiaomi_Kernel_OpenSource/blob/clover-o-oss/arch/arm/boot/dts/qcom/sdm660-camera-sensor-mtp.dtsi) before enabling rails. The CCI module option alone does not provide a sensor driver. The [Plus camera investigation](https://github.com/zhoulei135770/xiaomipad4plus_postmarketos_Desktop_linux/blob/main/docs/43-CAMERA-PIPELINE.md) documents a separate RAW pipeline.

### Follow-up on the running tablet

The launcher and quick panel both expose a power button. At 150% scale the four-column launcher and power menu fit the 800 × 1280 and 1280 × 800 layouts. Wayland keyboard input reached all four confirmation pages. Cancel returned to the menu and Escape dismissed the popover. The current trial kernel triggered the temporary-boot warning. PolicyKit checks for the active labwc process allowed the normal login1 power-off and reboot actions. Recovery and Fastboot invoke reboot-mode through pkexec with fixed arguments. The bootloader argument previously worked from an administrative terminal. No power transition was executed through the new UI.

Development UI build 52570821973-1 passed 15 ARM64 tests. The archive digest, Rust source tree and Cargo.lock matched. All five programs passed their checksum and `--verify` checks on the tablet. With the updated Dock, simulated keys again changed DPMS from On to Off and back, and volume from 55% to 50% and back.

With main UI build 52578883637-1 on the ISPIF trial, both cameras again saved 960 × 720 PNGs and display blanking stopped capture. Wi-Fi started powered but disconnected. The local Settings switch changed NetworkManager to disabled and the WLAN rfkill state to 0. Switching back restored 1 and scanning. Connecting a saved profile from Settings returned HTTP 200 over HTTPS bound to wlan0. Disconnecting through Settings restored the initial state. IPA returned to automatic power management, and clover-lte check reported IPA 2.6L and QMAP. This check does not exercise a SIM data session.

The volume overlay showed the active headphone route and the change from 55% to 50% and back. The output mute key toggled the displayed and reported state. With the Settings input mute button enabled, a two-second mono capture meter read 0%. Unmuting restored about 7%. Both samples went directly to /dev/null. The capture PCM closed after use. A forced Settings exit previously left a Pulse subscription. The new child process exits on both page changes and parent termination.

Two seconds of digital silence through aplay and PipeWire put the hardware playback PCM into RUNNING at 48 kHz, stereo, S24_LE. The active sink was Headphones. This checks transport only. It cannot establish that either an earphone or the internal speakers produce sound.

A synthetic PipeWire source on the tablet supplied 640 × 480 color bars at 12 fps. The GTK preview displayed the pattern and the shutter saved a 960 × 720 PNG with mode 0600 under a temporary Pictures directory. Removing the source disabled capture. Blanking DSI-1 or minimizing the window stopped the camera reader. Restoring the window required a deliberate retry. A forced camera exit also stopped the reader. The stock kernel still exposes no physical camera source.

The test build lives under the user's home. Before switching to a future system package, compare the overrides in `~/.config/labwc`, the PipeWire drop-in, the user UCM tree and the wrappers in `~/.local/bin` with the system versions. Save any personal edits and retire only the test overrides, otherwise these can mask a system upgrade. The updated startup sequence still needs a real reboot test.

### Touch launcher

On the tablet at 150% scale, the old four-column launcher compressed its tiles to about 44 logical pixels wide. It truncated Firefox and OpenCode and left most of the fixed-height scroller empty. The revised launcher showed all seven entries with full names, a single near-white surface and 56-pixel icons in both 800 × 1280 and 1280 × 800 logical layouts. Tab produced a blue focus outline and Escape dismissed the menu. A Rust test checks the narrower fallback layouts. Physical touch accuracy remains a separate user check.

### Experimental camera controllers

The manual `test_camera_bus` option enables the CCI module and adds [the two controllers](../kernel/clover-camera-bus.dtsi) only to the LTE tree. [Xiaomi's CSID nodes](https://github.com/MiCode/Xiaomi_Kernel_OpenSource/blob/clover-o-oss/arch/arm/boot/dts/qcom/sdm660-camera.dtsi) reference PM660 L1 and PM660L L1. These match the existing panel supplies on this board. [Xiaomi's CCI pin groups](https://github.com/MiCode/Xiaomi_Kernel_OpenSource/blob/clover-o-oss/arch/arm/boot/dts/qcom/sdm660-pinctrl.dtsi) agree with the shared upstream configuration on GPIOs 36–39. The experiment leaves regulator constraints unchanged and both CCI buses empty. It provides no sensor power sequence, clocks or capture driver.

The initial controller-only checks covered the model, both receiver supply phandles, empty CCI buses and both amplifier references when selected. The later sensor experiment below booted both controllers. A raw CAMSS receiver node alone does not demonstrate a functioning camera.

### LTE camera sensors

The separate `test_camera_sensors` option also enables CCI. It builds the [sensor drivers](../kernel/camera/README.md) and the [LTE board wiring](../kernel/clover-camera-sensors.dtsi) in GitHub Actions. The tablet's vendor configuration identifies a rear OV13855 on CCI0 at 0x36 and a front S5K5E8 on CCI1 at 0x18 (7-bit addresses). The external clocks are 24 MHz. The expected IDs are 0xd855 and 0x5e80. The configuration alone does not establish that the sensors reply. Focus motor and calibration EEPROM support are outside this experiment.

The main tree connects PHY0 and PHY2. CAMSS can wait for all referenced subdevices before exposing the capture graph. For isolation, the same run supplies separate front-only and rear-only trees under `clover-camera-trees-<run>-<attempt>`. Keep the kernel image and all modules from the same commit, run and attempt. [Community Plus notes](https://github.com/zhoulei135770/xiaomipad4plus_postmarketos_Desktop_linux/blob/main/docs/CAMERA-FINDINGS.md) provide additional background on the voltage switches and RAW10 testing. Board differences require independent checks on the LTE tablet.

Actions kernel build produced matching CCI, CAMSS, OV13855, S5K5E8 and TAS2557 modules. The diagnostic trees include both cameras and both amplifiers. The optional `trees_only` job supplies no kernel. Before using its DTB, verify the Actions artifact digests, internal checksums and pinned kernel revision. Compare the original LTE DTB against the release artifact and the camera-only DTB against the camera kernel artifact. Both comparisons were byte-identical here. The kernel configuration matched apart from the run-dependent LOCALVERSION. These checks do not verify physical hardware.

For a temporary trial on a v0.2.0 or v0.3.0 eMMC installation, run `stage.py --ram-trial` unprivileged in an empty temporary directory with the authenticated kernel ZIP, its GitHub SHA-256, run-attempt tag and the compressed ramdisk from the matching release's `boot-ipa2.img`. It checks the root UUID, ramdisk digest and installed module directory, replaces early boot modules and mounts the complete matching module set from RAM at switch-root. Apply the existing device-local Bluetooth adjustment in private storage. Use only Fastboot temporary boot. Check the release and tmpfs mount before trusting any probe results. A normal reboot restores the installed kernel and module view.

The combined image booted over Fastboot. The exact kernel release and tmpfs module mount were verified. Both chip ID checks passed. The live graph exposed both sensor subdevices and six capture nodes. Both libcamera and WirePlumber enumerated front and back. With the original two power domains, STREAMON failed with EBUSY even after stopping WirePlumber. The kernel reported that camss_top_ahb_clk was stuck off. Appending CAMSS_TOP after both VFE domains cleared the clock error. Both sessions then started but timed out without frames. A third diagnostic tree sets the shared CSIPHY clock source to 200 MHz. The only changes in each successive combined tree were the power domains and then the clock assignment. Early udev aliases were also regenerated against the boot subset to avoid missing-module messages before switch-root.

The 200 MHz tree also booted with the expected assignment in the live device tree. Both sensors entered capture but timed out without a completed frame. The live graph had a direct CSID → VFE link. The pinned driver defines ISPIF resources for SDM660 but excludes it from the allocation condition. The [ISPIF experiment](../kernel/camera/camss-660.patch) inserts the missing stage and accounts for both ISPIF reset and active VFE users of each power domain.

ISPIF build 52568283150-1 passed the Actions build and archive checks. The combined device tree matched the previous 200 MHz trial byte for byte. On the tablet all 804 module version strings matched the new kernel. Preserve the original tar archive when transferring via macOS. A case-insensitive volume merges the two xt_TCPMSS and xt_tcpmss filenames. The temporary image was assembled on Linux with separate early and trial module indexes and verified after transfer.

Fastboot loaded the ISPIF trial without writing boot. The live media graph linked CSID to ISPIF to VFE. The front camera completed three frames at 640 × 480. The rear camera timed out at 640 × 480, 960 × 720, 1280 × 960 and 1920 × 1080, but completed three frames at both 2112 × 1568 and 4208 × 3120. Select by firmware path because the camera order changed across boots. The direct GStreamer libcamera source negotiated 2112 × 1568 for the rear and 960 × 720 for the front. Both produced ten RGB preview frames at 960 × 720. The equivalent PipeWire requests failed negotiation.

UI build 52578360263-1 passed 16 tests. On the tablet the GTK application captured rear, front, then rear again. Each file had a PNG signature, 960 × 720 dimensions and mode 0600. The temporary files were deleted on device. Blanking the panel stopped the reader and waking it did not restart capture. Colour, orientation and sustained operation still need review.

### Experimental speaker routing

The manual IPA2 workflow's optional `test_speakers` input appends [the D9 fragment](../kernel/clover-speakers.dtsi) only to the LTE board. The default is off. The two I²C addresses and reset lines come from [Xiaomi clover-o-oss](https://github.com/MiCode/Xiaomi_Kernel_OpenSource/blob/clover-o-oss/arch/arm/boot/dts/qcom/sdm660-mtp.dtsi). The [vendor driver](https://github.com/MiCode/Xiaomi_Kernel_OpenSource/blob/clover-o-oss/sound/soc/codecs/tas2557/tas2557-regmap.c) selects a separate image for D9P. This device already exposes the non-D9P file through msm-firmware-loader. Do not package the vendor blobs. The primary MI2S link is based on the [SDM660 community kernel](https://github.com/sdm660-mainline/linux/blob/36d4d5d5474c8c87fae54d06e3bfd12f0841d032/arch/arm64/boot/dts/qcom/sdm660-xiaomi-jasmine.dts) and [Plus speaker experiments, section 7](https://github.com/zhoulei135770/xiaomipad4plus_postmarketos_Desktop_linux/blob/main/docs/20-SPEAKER-TOUCH-DESKTOP.md).

Preprocessing the pinned LTE DTS with the fragment and compiling with dtc succeeded. The board model, firmware names, stereo channel indices and codec phandles matched. The speaker UCM route is conditional on both mixer controls. Only the parser was tested with simulated control matches. For a temporary boot, verify both TAS2557 probes, independent ALSA names, firmware loading and PLL lock before low-volume playback. Check left and right separately, headset insertion and fallback, and re-test the internal mic. Keep the verified original boot available. Do not promote this experiment to a release on the strength of the DT compile alone.

The signed-in host downloaded the v0.2.0 IPA2 release image and verified its digest, kernel release and root UUID. The rebuilt unmodified DTB was byte-identical to the appended release DTB. A speaker-only test image and a baseline image were prepared with the existing device-local Bluetooth adjustment. Unpacking verified identical kernel bytes, ramdisk and matching boot arguments between variants. Both files remain private, outside the repository. Neither was booted or flashed.

The combined camera and speaker trial registered two PG2.1 amplifiers at 0x4c and 0x4e. Each loaded the D9 firmware. The card selected the built-in speaker and microphone profile without a headset. The user heard no output during S24_LE PipeWire tests even when ALSA showed RUNNING. During a direct 48 kHz S16_LE playback with both gains at 11, both chips logged PLL lock and successful power-up. The user heard the sound. With the [speaker-only WirePlumber rule](../desktop/51-clover-speaker.conf) and the same gains, the hardware PCM ran at S16_LE, 48 kHz, stereo and the user confirmed normal sound through the default desktop sink. Independent channel separation, headset switching and long playback still require testing. The installed boot image is unchanged.

## v0.3.0 internal boot

The v0.3.0 candidate passed both Fastboot trial boot and a normal reboot initiated from the installed power menu. Both loaded the new userdata filesystem, the 52578878304-1 kernel and its on-disk modules. The system Clover UI executable ran in the local session. The root filesystem had about 47 GiB free after migration.

- Both boots produced front and rear 960 × 720 PNGs in a private temporary directory. The files were removed. Panel blanking stopped the reader and waking left it stopped. Image quality and orientation were not assessed.
- The default sink was the internal speaker. A silent playback stream drove S16_LE stereo at 48 kHz. Microphone levels were nonzero over 32,000 samples per test without saving audio. Audible confirmation came from the earlier speaker trial.
- A saved Wi-Fi profile connected on both boots. The first HTTPS attempt timed out. Reconnecting and waiting for networking to settle returned 200. HTTPS bound to clover4g returned 200 on each boot, then mobile data was disconnected. Bluetooth was powered. The controller was not power-cycled or paired.
- The first start needed a clock correction. The distribution offset mechanism retained the corrected time across normal reboot. TinyDM retried labwc while DRM was busy. The desktop became usable around 40 seconds after boot. Investigate DRM ownership at startup before changing the session. No kernel oops or modem crash was observed in the final boot checks.
- Both special reboot destinations worked through reboot-mode in the administrator terminal. The graphical authentication path, a full shutdown followed by cold boot and suspend remain unverified.

## v0.3.1 internal boot

The 8-inch LTE tablet booted the candidate from internal userdata, initially with Fastboot and then from eMMC after a normal reboot. The kernel was 7.4.0-clover-ipa2-52702957089-1 on both boots. The full boot partition matched the expected bytes before and after reboot. The session was ready about 39 seconds after kernel start. An earlier Firefox launch during the compositor retry had no Wayland display. Tests below ran once the desktop was ready.

- Settings turned Bluetooth off with confirmation and on directly on each boot. BlueZ reported Powered changing from yes to no to yes. Discovery found four devices during the trial and six after reboot. Closing Settings stopped discovery. The kernel reported two successful QCA initializations per boot with no timeout, blocked task or oops. No pairing was attempted.
- The installed Clover Firefox launcher opened local muted H.264 videos in disposable profiles. On ordinary boot the RDD decoder reported hardware decoding. V4L2 and Firefox each returned 360 frames for 720p and 240 for 1080p. The Venus interrupt count rose from 5 to 706 to 1242 and runtime power returned to suspended. The trial also returned all 240 frames at 1080p. These are decoder counts. Display drops, other codecs and sustained streaming were not measured.
- Each camera delivered three frames on each boot without saving images. A direct 960 × 720 rear request timed out during the trial as previously observed. Using the app's input modes worked on both boots (2112 × 1568 rear, 960 × 720 front). A silent stream drove the internal speaker at S16_LE, stereo, 48 kHz. Audible confirmation dates from earlier testing.

## v0.4.0 power and startup

These measurements use the 8-inch LTE tablet on internal userdata, the v0.3.1 IPA2 kernel and a local v0.4.0-dev desktop. The system and boot image were not rebuilt. The screen is at 150% scale. Bluetooth was powered with discovery off, Wi-Fi enabled and disconnected, and mobile data disconnected. USB remained attached for management.

### Startup and controls

| Time from kernel start | v0.3.1 | First test | Second test |
| --- | ---: | ---: | ---: |
| labwc process start | 36.73 s | 19.13 s | 19.07 s |
| Dock process start | 38.41 s | 21.57 s | 21.58 s |
| TinyDM respawns | 5 | 0 | 0 |

Times come from process start ticks in /proc. They exclude firmware and do not measure the first interactive frame. The old session log showed the DRM device was busy. The OpenRC clover-display service now releases Plymouth before TinyDM. The late Bluetooth worker no longer holds up local.d. Its earliest controller initialization remains at 32 seconds, and the readiness marker and BlueZ power state were checked on both boots. The IPA guard returned to automatic power management.

From the same Wayland session environment, ten sequential clover-dock blank requests with the panel already off took 5.04 s via the previous launcher and 0.32 s via the Dock's exported actions. This measures command completion only. Simulated power, mute and keyboard shortcuts worked after resume. The speaker returned to 55% unmuted. The older Dock also accepted a blank request through the new launcher's compatibility path.

### Power and sleep

For the short power tests, the PM660 charger temporarily reported force-discharge and the battery reported Discharging. Samples use the absolute product of current_now and voltage_now at one-second intervals. With a temporary 60-second blanking timeout, the backlight automatically changed from 1228 to 409 out of 4095 after 30 seconds of inactivity. The averages for samples 4–18 and 34–48 were 2.007 W and 1.531 W respectively. Simulated input restored 1228. The charger was returned to auto and the temporary timeout removed. These are battery gauge estimates for an idle desktop, not battery-life projections.

Panel-off 36-second samples averaged 0.485 W before the changes and 0.515 W after the first development boot. Background activity and time since boot differed. There is no measured panel-off power improvement. The Dock now stops its minute timer during blanking. No CPU frequency policies were exposed, and zram was already active with zstd. Neither voltage limits nor kernel frequency tables were modified.

The kernel only offered s2idle. The RTC interrupt was verified while awake first. Two baseline loginctl trials used 12- and 10-second RTC alarms. The first, with the panel off, logged a stuck mdss_ahb_clk warning. On some wakes the removable card retried signaling voltage for about four seconds before falling back. The same retries occur during boot. The card remained unmounted. The two development boots used the new confirmed Sleep action from the visible desktop with 16- and 48-second alarms. Both showed a successful suspend and resume, unchanged compositor and Dock processes, and a usable display and USB session. The longer test had no display clock warning or card retry on resume. The UI does not set RTC alarms.

Sleep remains manual. The physical power key, extended idle drain, recovery of an active network session and a deeper platform sleep state remain unverified. Do not use automatic system suspend until the clock warning and card behavior are resolved. The test device retains the previous UI, launchers and Bluetooth startup hook under /var/backups. Check their SHA256SUMS before any rollback, remove the clover-display service from the default runlevel when restoring the original startup sequence, and keep boot and recovery unchanged.

### Integrated Dock idle check

With no foreground app, the voice strip disabled and the battery reporting Full, a 63-second panel-off interval on the integrated build left the Dock process at 122 user and 24 system CPU ticks in both samples. RSS stayed at 243,992 KiB. During this interval smaps_rollup showed 166,467 KiB PSS including 152,871 KiB file-backed and 12,520 KiB anonymous. About 110,000 KiB PSS was mapped from libLLVM. A separate GTK test with graphics features disabled still mapped LLVM, which also appears in ldd. Kept the existing Cairo settings. The panel returned to brightness 1228 and there were no audio capture streams. This test measures process activity only.

## v0.4.0 voice input

The ARM64 musl development build linked against the tablet libraries and passed the GTK version check and all 20 clover-ui tests on the device. No kernel, boot, recovery or removable media changes were needed. The pre-voice UI and checksum are saved under /var/backups on the tablet.

A temporary build used its own configuration directory. It replaced the network recognition function with a fixed mixed Chinese and English string and ran the normal GTK controls, Wayland keyboard and pacat capture path. The microphone streamed mono 16 kHz signed 16-bit PCM to memory. One automatic stop delivered 952,320 bytes to the offline stub. Tapping Cancel and blanking via a simulated power key each stopped capture without invoking that stub. The recording stream count returned to zero. No speech API calls were made and no recording was saved.

- A GTK text view and a Foot terminal running a non-executing input sink received the test string. Focus stayed with the target. Left, Delete, Backspace and Return edited the GTK buffer as expected. The Foot result including an explicit Return matched byte for byte.
- With Rime active, ASCII and Chinese initially arrived in the wrong order. Switching briefly to direct mode and waiting for the compositor before restoring Rime produced three consecutive correct insertions with Chinese mode restored.
- Checked the collapsed and expanded strip at 150% scale, portrait, landscape, a pinned left Dock and the on-screen keyboard. A pinned Dock reserves space through the compositor. Only a floating left Dock needs an extra inset.
- Stored synthetic credentials in the unlocked session collection using Settings. Verified private configuration permissions, absence of the synthetic key from the JSON, successful retrieval and removal. The login collection was locked. Persistent unlock and actual provider recognition remain untested.

The installed build uses the regular service code. With no credentials it opened Settings without recording. Removed test credentials and restored portrait orientation, the original Dock settings and the disabled voice default.

### Online dictation check

A later tablet test used the unchanged speech.rs from the installed build in a temporary ARM64 Rust harness. The XFYun streaming dictation endpoint returned the exact sentence “你好，今天阳光很好。” for a 2.35-second synthetic 16 kHz mono PCM clip. Only synthetic audio was sent. Verified the service credentials by reading back the session keyring item, enabled the strip and confirmed it was visible with zero active capture streams. The login collection remained locked. Live microphone-to-provider transcription, Azure Speech and OpenAI were not tested.

### Moving the strip

An isolated configuration and a preview-only test build kept the microphone and provider inactive during gesture tests. The tablet accepted virtual pointer drags in folded and expanded positions and a simulated direct-touch swipe via uinput. A short tap opened configuration with no service selected. Verified portrait, landscape, on-screen keyboard avoidance, restored position after restarting the Dock, clicks through the unoccupied area and a preview opening to the left of a right-aligned rail. The installed build passed all 21 clover-ui tests. Physical finger feel still needs user feedback.

### OpenCode streaming redraw

The tablet ran OpenCode 2.7.0 under Wayland at 150% scaling. Synthetic terminal clears and full repaints alone did not reliably reproduce the symptom. The hosted model reported its free message limit. We used the actual OpenCode TUI with a temporary loopback provider streaming repeated Chinese text in an isolated profile. Its output contained paired synchronized-update sequences (DEC mode 2026) and incremental cursor movements. These group writes but do not guarantee a full redraw.

For comparison, we replayed the same captured synchronized groups in order at 36 ms intervals after priming the screen. Over a 7.35 s window we sampled the same 544 × 104 logical pixel region of repeated text. A return counts a change to a previously observed pixel hash. The separate terminal windows had the same configured font and launch dimensions.

| Emulator | Samples | Changed samples | Returns |
| --- | ---: | ---: | ---: |
| Alacritty, normal GPU | 236 | 21 | 17 |
| Alacritty, software GL requested | 309 | 15 | 13 |
| Foot | 209 | 0 | 0 |

The measurement covers one region in the compositor, not a physical panel recording. This led to a temporary switch of the OpenCode launcher to Foot, superseded by the Alacritty fix below. Ordinary terminal shortcuts retain Alacritty. Launching the installed desktop entry with an isolated profile started Foot with an OpenCode child. The original Alacritty session was preserved.

### Alacritty Wayland presentation

The dedicated Foot launcher left sessions started from an ordinary Alacritty window on the old path. In [Alacritty 0.17.0](https://github.com/alacritty/alacritty/blob/v0.17.0/alacritty/src/display/mod.rs#L607-L623), the Wayland EGL branch submits a list of damage rectangles. The [Clover patch](../ui/alacritty.patch) swaps the entire already-rendered terminal surface. It leaves the terminal parser, synchronized output, GPU rendering and compositor-wide damage tracking unchanged.

Repeated the OpenCode replay above at 150% scale with 14 × 33 pixel cells. Each sample window ran for 7.3 seconds at the same fixed text region. Alacritty reported FD512 and OpenGL ES 2.0 in every run.

| Sequence | Samples | Changes | Returns |
| --- | ---: | ---: | ---: |
| Diagnostic binary, full swap | 212 | 0 | 0 |
| Same binary, partial swap | 229 | 21 | 17 |
| Same binary, full swap | 217 | 0 | 0 |
| Final patch | 218 | 0 | 0 |
| Alpine package | 227 | 22 | 18 |
| Final patch | 221 | 0 | 0 |

The diagnostic switch was removed from the installed binary. The comparison isolates the presentation path on this device. It does not determine which component mishandled the rectangles, nor quantify the extra composition cost.

A separate check started OpenCode from an interactive shell in the patched terminal with an isolated profile and the loopback streaming provider. Four consecutive samples totaling 367 frames contained no returns while the response populated and scrolled. The Dock terminal, Super + Enter and the dedicated OpenCode desktop entry all launched the local executable. After loading the stock shell profile, both command names resolved through user-local symlinks to the corresponding binaries in /usr/local/bin. No package-owned terminal file was replaced.

### Alacritty power and streaming performance

Compared Alpine Alacritty 0.17.0 (A) with the installed Clover build (B) in portrait at 150%, 60 Hz, brightness 1228/4095. Both ran on FD512 under labwc with the same configuration, 1197 × 849 pixel terminal surface and 14 × 33 pixel cells. Wi-Fi stayed connected. The PM660 charger temporarily used force-discharge and was returned to auto. Every measured sample showed an active panel and a discharging battery. Power is the mean of |current_now × voltage_now| in watts sampled once per second for the **whole tablet**. CPU percentages come from process ticks with one logical CPU at 100%. PSS includes shared mappings. These are short tests of the installed binaries with different builds, so they cannot isolate the cost of one source line or predict battery life.

**Controlled replay.** The test child initialized the terminal from the captured OpenCode stream, waited 12 seconds, then sent 1,000 synchronized updates in 36 seconds (four passes over 250 updates, 36 ms apart). No write missed its 36 ms interval. Idle means use seconds 5–12. Active means use the last 30 seconds, excluding six seconds of transition. No screen capture or protocol logging ran during power measurement.

| Run | Idle W | Streaming W | Terminal CPU % | labwc CPU % | Terminal PSS MiB |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1A | 1.952 | 2.295 | 19.5 | 12.4 | 124.1 |
| 2B | 1.960 | 2.346 | 16.6 | 10.4 | 126.6 |
| 3B | 1.980 | 2.351 | 16.3 | 9.7 | 126.6 |
| 4A | 1.959 | 2.316 | 16.2 | 10.1 | 122.9 |
| 5B | 2.081 | 2.314 | 14.6 | 8.5 | 126.6 |
| 6A | 2.107 | 2.296 | 18.0 | 11.2 | 124.0 |
| 7A | 1.949 | 2.302 | 16.9 | 9.9 | 124.1 |
| 8B | 2.007 | 2.314 | 13.4 | 7.6 | 126.7 |

On replay, A averaged 2.302 W and B averaged 2.331 W (+0.029 W, +1.3%). The idle medians were both 1.95 W. Combined terminal and compositor CPU averaged 28.6% versus 24.3% of one core. Terminal PSS averaged 123.8 versus 126.6 MiB. System MemAvailable averaged 2844 versus 2847 MiB at the end of the runs.

**Live TUI.** OpenCode 2.7.0 ran with an isolated home, standalone server and loopback provider. Each run received the same Chinese Markdown list in 460 chunks paced 66 ms apart. The provider also served OpenCode's concurrent auxiliary request locally. No paid service or internet inference was involved. Measured seconds 7–28 after the first stream began. OpenCode CPU sums its two processes.

| Run | Streaming W | Terminal CPU % | labwc CPU % | OpenCode CPU % | Terminal PSS MiB |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1B | 2.518 | 16.5 | 10.5 | 99.2 | 126.3 |
| 2A | 2.527 | 16.6 | 10.5 | 96.3 | 123.6 |
| 3A | 2.521 | 16.2 | 10.1 | 99.0 | 123.6 |
| 4B | 2.564 | 16.9 | 10.8 | 97.1 | 126.3 |

During live streaming, mean whole-device power rose from 2.524 to 2.541 W (+17 mW, +0.66%). The B minus A differences in adjacent pairs were −9 and +42 mW, so the short runs do not establish a consistent increase. Terminal CPU averaged 16.43% versus 16.66% of one core. Including labwc gives 26.73% versus 27.30%. OpenCode itself averaged 97.6% versus 98.2%. Terminal PSS averaged 123.6 versus 126.3 MiB (+2.8 MiB using unrounded means).

**Presentation timing.** A separate run with Wayland client tracing enabled sent 500 synchronized updates at each interval per binary. Counted Mesa EGL surface commits during each burst. These include incidental redraws and measure submission cadence only. They cannot establish panel frame rate or input latency.

| Update interval | Build | Commits | Commits/s | Median gap ms | p95 gap ms | Max gap ms |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 36 ms | A | 506 | 28.12 | 35.98 | 36.92 | 53.30 |
| 36 ms | B | 506 | 28.12 | 35.97 | 37.15 | 54.49 |
| 18 ms | A | 500 | 55.54 | 17.98 | 18.80 | 22.99 |
| 18 ms | B | 500 | 55.54 | 18.00 | 19.01 | 22.01 |

## v0.4.0 internal boot

The 8-inch LTE tablet ran kernel 7.4.0-clover-ipa2-52770341771-1 from the matching userdata installation. The first boot used Fastboot to load the device-specific image into memory. The second used a normal reboot from eMMC. The initramfs, kernel modules, ext4 UUID and installed Clover 0.4.0 binary matched the verified build. The boot partition was checked in full, and recovery and both ends of the GPT retained their old digests. The rescue card remained unmounted in Linux.

| From kernel start | Temporary boot | Normal reboot |
| --- | ---: | ---: |
| labwc process | 18.54 s | 17.30 s |
| Dock process | 21.08 s | 19.71 s |

- Both boots exposed the internal speaker (S16_LE stereo at 48 kHz), accepted silent playback and delivered 32,000 bytes from the microphone at 16 kHz mono S16_LE. No recording was saved. Audible output was not reconfirmed.
- Both boots returned three frames per camera with the app's input modes (front 960 × 720, rear 2112 × 1568). Direct rear capture at 960 × 720 again timed out in the trial. No pictures were kept.
- Bluetooth was powered with discovery idle. Wi-Fi did not automatically reconnect during either observation window despite a visible saved network. Explicitly activating the existing profile succeeded both times. HTTPS returned 200 bound to wlan0 and separately to clover4g on each boot. Mobile data was disconnected after testing. All three remote processors were running after 120 seconds on the normal boot.
- On normal boot, a shell in the installed Alacritty resolved alacritty and opencode to /usr/local/bin and reported OpenCode v2.7.0. The Dock's blank and power commands changed DSI-1 from On to Off and back to On without restarting the Dock. This exercised display power only. See the separate [sleep tests](#v040-power-and-startup).

### Settings and Dock layout

After v0.4.0, the local ARM64 UI update passed 23 tests on the tablet. The Settings and Dock processes ran in the active labwc session, and both retained SensorProxy permission. With dictation enabled, a centered landscape window no longer reserved an extra 68 logical pixels beside the sidebar. The running indicator no longer changes the vertical center of each app icon.

Checked Settings on a 150% landscape desktop with the compact bottom Dock. Earlier layout checks also covered a 125% landscape desktop with the standard right Dock and 150% portrait. At 175% portrait, checked the narrow Settings window alongside a large pinned left Dock, then maximized with an auto-hiding left Dock. The microphone cleared the category buttons in both cases. Restored the saved Dock preferences, auto-rotation and 150% scale. These checks used compositor screenshots and virtual keys. Wayland does not expose arbitrary window positions, so the clearance estimate assumes a centered or maximized Settings window.

### Offline data handoff

The tablet uses a single ext4 userdata filesystem for / and /home. Tested the ARM64 migration CLI on disposable roots with factory seals in tmpfs. Both upgrade and save/restore paths retained user files, a symlink, Fcitx and taskbar settings, the test extension archive and the original user shadow entry, leaving the target service account in place. A fresh headless Firefox process selected the named profile and rendered a page checking its custom preference on both copies. Extension bytes matched. Activation of a signed third-party extension was not tested.

Fresh private D-Bus sessions unlocked the copied GNOME login keyring (0600, UID/GID 10000). The application resolved the saved reference and produced the expected offline XFYun signature. A separate session-only entry was unavailable. The root tests rejected tampered snapshots and modified targets and compared the entire target tree before and after an injected failure following the second swap. No actual user credentials, partition writes or reboot were involved. Power-loss recovery still relies on the verified offline root and matching boot.

### Touchpad and taskbar

Tested the v0.5.0 UI on the tablet at 150% scale. A disposable synthetic multitouch device sent events through labwc to the transparent Wayland layer. A separate GTK window observed two left click pairs, pointer motion, a held press across motion and release, a right click, and six wheel events. The first continuous scrolling implementation delivered no scroll events. Discrete wheel steps worked. Three contacts restored direct touch. While in pointer mode, a direct tap on the input strip opened the keyboard, another closed it and the tray icon exited the mode. Rotation to portrait stopped the mode. After re-enabling it, the next click followed the pointer from (400, 588) to (408, 598). Restored landscape afterwards. These are injected-event tests, not a physical-finger usability assessment.

The tablet also passed the 26 regular UI tests. The isolated voice test ran separately on a fresh D-Bus session. Screenshots in the README show the tablet at logical resolution and include only the desktop, controls, generic application names and wallpaper.

### v0.5.0 internal update

The tablet restarted from internal eMMC after an incremental install of the Actions binaries. The running UI and the installed data tool matched the build artifacts. Both installed files also matched the copies extracted from the checked ext4 image. Boot, recovery and partition table checksums were unchanged. The rescue card was untouched.

Six checks covering Firefox, Fcitx, taskbar preferences, voice configuration and the encrypted voice keyring matched across reboot. The new session initially reported a locked keyring. After manual unlock, the app resolved the saved reference and verified the credentials offline. No audio or API request was sent. A separate restore into a sealed staging tree preserved the profile and keyring. Full-image boot after a destructive reflash remains untested.

After reboot, synthetic touch events exercised pointer mode again. Auto-hide kept the bar accessible until exit. Switching from bottom to side could briefly retain the horizontal battery layout until the next status refresh. The tablet was returned to the bottom bar and direct touch.

## v0.6.0 development checks

On the 8-inch LTE tablet, locally cross-compiled aarch64-musl binaries replaced the previous desktop components after a backup. The active desktop session launched the new taskbar, and both settings and the taskbar passed the SensorProxy permission check. Super+Enter opened Foot. Super+Shift+Enter opened Alacritty. The bundled OpenCode launcher was removed and the CLI still reported its version. The factory package list has no Node.js or npm. The test tablet has both system packages and user-local tools, which were left in place.

At 150% scale, synthetic multitouch events through labwc selected the nine-key layout in Settings. A disposable Foot window returned the exact string `a你好中国谢谢` after Latin input, backspace, switching to Chinese, candidate taps and space confirmation. In landscape a held backspace cleared pending digits without erasing the preceding Latin character, then the terminal returned `a北京`. Candidate paging and a second portrait insertion of `你好` also passed. Restored portrait. Screenshots show only the keyboard and synthetic candidates. Physical finger comfort, browser forms and uninterrupted long-form typing remain untested.

All 28 regular UI tests passed on device, including a read-only test against the shipped dictionaries. The separate keyring test used synthetic data in two disposable login sessions. The Settings check reached the public v0.4.0 release and correctly declined to downgrade. Two updater tests covered release metadata, hash and length mismatches, competing locks, failed validation, activation and rollback. In a temporary directory on the tablet the production verifier ran all seven real binaries from the bundle. No newer public package was available for an end-to-end privileged online upgrade. No new system image, boot write or reboot was involved.

After the nine-key layout revision, 29 regular UI tests passed on the tablet, including explicit syllable boundaries. The isolated keyring test was skipped in this run. At 150% scale the keyboard measured 800 × 409 logical pixels in portrait and 768 × 336 centered on the 1280-wide landscape display. English and symbols returned to full width. Synthetic touches in Foot produced exactly `你好，西安！中国` using the punctuation strip, manual segmentation and a rotation. A second run preserved the candidates for `94664486` across rotation back to portrait and committed `中国`. The [keyboard screenshots](usage.md#键盘与语音) show the tablet running this build. Finger comfort still needs human evaluation.

## v0.6.1 component update

The ARM64 workflow passed 38 tests. One separate keyring test was ignored. The image job checked ext4 and both boot images. The factory package list includes htop 3.5.3-r0, OpenSSH PAM and the SSH nftables rules. The full image was not booted for this update.

On the 8-inch LTE tablet running the v0.6.0 development build, the installed updater discovered the public v0.6.1 release. The first LTE download timed out at 180 seconds with slot A still active. Retrying over LTE downloaded 7,570,664 bytes and activated slot B. The CLI ran the privileged install. All seven installed file hashes matched the ARM64 workflow. The taskbar and Settings were relaunched in the active labwc session. Settings showed v0.6.1 with v0.6.0 available for rollback, and the CLI returned `current v0.6.1`. Rollback was not executed. Existing user processes and the running LTE connection were left undisturbed. The next restart will load all background components from slot B.

Installed htop separately with apk after checking backups and the boot-deploy guard. Boot and recovery hashes were unchanged. Keyboard and voice preferences and authorized keys matched before and after the component switch. The active voice provider passed offline keyring readback before and after. No audio was submitted.

The existing sshd listened on both wildcard addresses. A pinned public-key session reached its non-USB address through a local connection on the tablet. This check did not traverse an external Wi-Fi access point or carrier ingress. No saved Wi-Fi network was in range. Component updates keep site-specific authentication settings.

### LTE session control after the slot switch

After rebooting into v0.6.1, the tablet could dial and access HTTPS but the stock helper rejected disconnect. The process command line used the stable launcher path while Linux reported the resolved slot B executable. The fix recognizes the original installation and both slot paths, including replaced executables. It still requires a root-owned process with the expected launcher and session argument.

Three tests passed on the ARM64 tablet. A staged controller signaled the old session to shut down cleanly before replacing the active helper. The locally built fix passed the Settings backend's off/on sequence, repeated off and on requests, and two toggle commands. Disconnect removed the interface, profile and PID file. Reconnecting created one session and HTTPS bound to clover4g returned 200. The graphical authentication dialog was not tested. The tablet was left connected. This fix is separate from the published v0.6.1 package.

## v0.7.0 mobile services

Development components were cross-compiled for aarch64-musl on macOS and tested on the 8-inch LTE tablet in the v0.6.1 desktop session. The system image and boot partitions were unchanged.

### Mobile hotspot

NetworkManager activated a protected AP using IPv4 sharing on wlan0. The phone saw the 5 GHz AP but could not join during the first trial. On 2.4 GHz channel 6 with WPA2/CCMP, DHCP and forwarded traffic were observed. The tester confirmed joining and browsing from the phone. With no associated stations, the taskbar closed the hotspot after about ten minutes. The 5 GHz setting remains experimental. This does not establish whether the channel, client or firmware caused the first failure.

### SMS and voice registration

The modem exposed WMS over QRTR node 0. Its default route for ordinary text messages was transfer-only. WMS accepted event registration and both tagged inbox queries. DMS returned no number on this card, but an EF_MSISDN read through the USIM application succeeded. The UI reads the number on demand. Diagnostics exclude subscriber numbers and message content.

With only the internet bearer, NAS reported LTE packet service and detached CS. WMS was locally ready but NAS reported no LTE SMS domain. A message sent by the tester did not appear in local history or either modem inbox. Binding IMSA and IMS Settings clients to the primary subscription was necessary to query their status. All three settings for registration, SMS and voice were enabled, yet IMSA reported no registration.

A temporary Rust implementation of the [IMS Data protocol](https://gitlab.postmarketos.org/modem/81voltd) received a request for an IPv6 IMS connection from the modem. With the internet session stopped, a single dedicated bearer on mux 2 obtained an IPv6 address. After reporting it to the modem, IMSA indicated full registration, SMS and voice service. NAS indicated SMS over IMS. Stopping the bearer cleared registration. Reconnecting ordinary data restored HTTPS on clover4g. No permanent radio, SIM or carrier settings were changed.

The initial clover-lte implementation used an exclusive SMS mode. The seven test binaries passed 47 automated tests on the tablet, including 35 desktop tests and 5 LTE tests. The data handoff test used a separate temporary directory. The UI test binary also has four explicitly ignored checks. The SIM reader, WMS and telephony checks were run separately. The controller rejected starting either bearer while the other was active. A router advertisement initially caused Linux to add an unwanted IPv6 default route. Disabling host IPv6 entirely delayed registration. Suppressing only the default router on cloverims preserved neighbor discovery, with full registration and zero IMS default routes. The UI showed both registered and unavailable states. After SMS mode stopped, the LTE internet session returned HTTP 200 over HTTPS. Switching through the graphical authorization prompt was not tested.

The first test SMS was sent before registration and did not appear during the later single-bearer test windows.

VOICE Get All Call Info succeeded. Only MultiMedia1 and MultiMedia2 PCM devices were present. No working bidirectional call audio path has been demonstrated. The next voice checks are call signalling and device-specific audio routing, including whether the [q6voiced](https://gitlab.com/postmarketOS/q6voiced) approach applies. No call was placed.

### Concurrent 4G and IMS

On the same tablet, one clover-lte process held the normal IPv4 internet connection on mux 1 and handled the modem's separate IPv6 IMS request on mux 2. Only clover4g supplied a default route and DNS. cloverims was unmanaged by NetworkManager and had no IPv4 or IPv6 default route. A request bound to clover4g returned HTTPS 200 with an increase in received bytes while IMSA reported registered SMS and voice service. The SMS page showed IMS registration.

Repeating the on request kept the same process. The standalone SMS start and stop requests were rejected while both links were running. Turning off 4G removed both interfaces, the process and its PID file. Repeating off and reconnecting restored internet access and IMS registration. These checks used the installed controller over USB.

The controller's opt-in `concurrent_mobile_services` test passed on the tablet. It checks the two mux IDs, default-route and DNS isolation, IMSA registration, SMS availability and the LTE SMS domain without sending any messages. The latest desktop and LTE suites passed 36 and 5 ordinary tests respectively. A synthetic UCS-2 message in an isolated temporary directory tested truncation, persistence, de-duplication and preparing a reply. Live reception was subsequently verified below.

### WMS transfer decoding

The tester sent a text while both LTE and IMS were enabled. No matching message was saved and both modem inboxes were empty. Because ordinary SMS uses transfer-only delivery, those counts cannot establish whether the message reached the receiver. There was no per-event status for this attempt.

The [Qualcomm receive path](https://github.com/bcyj/android_tools_leeco_msm8996/blob/master/qcril/qcril_qmi/qcril_qmi_sms.c#L4559-L4606) handles the SMS center address separately from the TPDU. The updated listener reconstructs the PDU before decoding and only acknowledges after saving. The last transfer status in `$XDG_RUNTIME_DIR/clover-sms-result` contains a fixed outcome code without message content or identifiers. The tablet passed 37 desktop tests including synthetic deliveries with and without the separate address. The initial check showed no matching record.

After the tester sent a second ordinary text, the tablet had one incoming record for each of the two test messages, including the earlier text. Both files had mode 0600. The last transfer status was `acknowledged`. Both interfaces remained active and an HTTPS request bound to clover4g returned 200. These observations verify reception and storage. The time of the earlier delivery and the reason for its delay are unknown. A one-time on-device test invoked the same send function as the SMS composer and replied once to the second test message. The modem accepted the submission over IMS, exactly one matching outgoing record was stored, and the tester confirmed delivery on the phone. Both mobile interfaces remained active. This verifies two-way SMS on this SIM and firmware. The graphical reply and confirmation controls were not exercised.

### Standalone Messages

The v0.7.0 development UI passed 39 regular tests on Clover, with four opt-in tests skipped. A separate XDG data directory held synthetic messages for the portrait touch checks at 150% scale. Search filtered the conversation list by number. Opening a long conversation scrolled to the newest text, and adding a fixture while the window was open updated the visible thread. New and Reply opened separate dialogs. Reply filled the recipient and focused the text field. Both dialogs were cancelled without submitting.

Tapping Messages in Start launched `org.clover.Messages` without Settings. A second desktop launch reused the same process. The Settings shortcut and the in-app gear opened the other window independently. Closing either window left the other running. With both closed, the receiver PID still matched the running Dock and both mobile interfaces remained present. The notification switch persisted across reopening the page and was restored to on. The page showed registered IMS SMS and voice service. These are registration checks only. No calls or additional carrier SMS were sent in this UI test.

## v0.7.0 component update

The ARM64 workflow passed 51 ordinary tests and skipped five opt-in checks. The image workflow checked ext4 and both boot images. Package versions and the IPA2 config matched v0.6.1. The full image was not installed or booted. This tablet already had the standalone SMS desktop file, menu and launcher from development testing.

The v0.6.1 updater on the tablet discovered v0.7.0 and the correct size and digest over 4G. Repeated downloads failed, including a timeout. Slot B remained active. Both existing slots were backed up. The seven programs from the verified Actions artifact were transferred over USB and staged outside the active slot. On the tablet, repacking them produced the exact SHA-256 of the published component package. All seven passed runtime verification before the switch to slot A. The installed hashes matched the build manifest. The previous v0.6.1 slot, including the local development changes on that tablet, remained available for rollback. Rollback was not exercised.

The desktop session stayed up. The new taskbar, Settings and Messages ran from slot A. The taskbar retained hotspot permission and its SMS listener stayed active after closing Messages. The existing wallpaper process remained in slot B until the next login. The old LTE session was stopped using the previous helper. The new one passed an off/on cycle. HTTPS bound to clover4g returned 200. The IMS check immediately after reconnection was too early for registration. Two later checks passed for the LTE and IMS mux IDs, routing, DNS isolation, registration and SMS domain. No additional SMS or calls were made.

Existing SMS records, keyboard layout, voice preferences, authorized keys, boot and recovery passed before/after hash checks. The active voice key passed offline readback. Two subsequent updater checks returned `current v0.7.0`. This verifies release discovery and the USB-assisted installation. A complete over-the-air download on this connection remains unverified.

### v0.7.0 reboot check

After a normal reboot of the component-upgraded tablet, the root filesystem, boot and recovery matched the previous installation. The Dock and wallpaper service ran from slot A. Wi-Fi was enabled and the hotspot was off. The mobile data session had not resumed at 59 seconds of uptime. Starting it manually restored 4G and IMS. HTTPS bound to clover4g returned 200 before, during and after hotspot sharing. The concurrent mobile services test passed at each stage.

The Settings toggle started the saved protected 2.4 GHz AP on channel 6. DHCP was listening, the hotspot DNS server resolved a hostname, both interfaces had forwarding enabled and NetworkManager installed the masquerade rule. Turning sharing off removed the rule. No client joined during this check. Messages launched and its receiver remained active after closing the window. SMS history matched the pre-reboot records. No live SMS was sent or received as part of this test. The voice keyring required a session unlock and then passed offline readback.

## Startup recovery after v0.7.0

Local ARM64 development binaries were installed on the existing v0.7.0 root along with an OpenRC local.d hook. The published tag is unchanged. All 48 ordinary tests in the UI, LTE and data suites passed. The privileged data handoff test ran separately with a synthetic vault and rejected an overly permissive unlock file. Three isolated logins tested session-only expiry, migration from a manual voice collection and automatic unlock with synthetic credentials.

The initial restore attempt waited for registration without waking the modem. DMS stayed in `shutting-down` across the wait. Reusing the manual bring-online operation before waiting for non-roaming registration fixed this. In two subsequent warm boots with mobile data enabled, clover4g and cloverims appeared by about 25 seconds of uptime. HTTPS through clover4g returned 200. On the last boot an early IMS assertion failed, then passed by 34 seconds including the registration, SMS domain, routing and DNS checks. With data explicitly off, neither interface nor the LTE worker appeared. With SMS-only selected, only cloverims appeared and it had no default route. The tablet was returned to ordinary data mode.

The active persistent voice service was migrated after backing up the existing encrypted collection and metadata. A readiness marker appeared before the verification command on the off and final data boots. Credential readback succeeded after reboot without manual unlock. No audio was sent, no calls were placed and no SMS was sent. These checks did not exercise a cold boot, roaming or a SIM change.

## Clover USB host readiness

The read-only [USB probe](../kernel/usb-check.rs) can be compiled with `rustc --edition 2021 -O kernel/usb-check.rs -o usb-check` on a development machine with the appropriate target. Run on the tablet with the cable connected and again after each connection change. It reports aggregate counts and power-supply status without printing device identifiers. The synthetic bus test separates root hubs, external hubs, HID, storage and network interfaces.

With the Mac connected, the on-device probe found a configured gadget, peripheral-only DWC3, no USB role or Type-C class entries and zero host root hubs. The charger was online and the battery full. This is a baseline only. No host or charge-through test was possible on that image.

The [pinned board tree](https://github.com/sdm660-mainline/linux/blob/36d4d5d5474c8c87fae54d06e3bfd12f0841d032/arch/arm64/boot/dts/qcom/sdm660-xiaomi-clover-common.dtsi) selects peripheral mode. The shipped configuration includes DWC3 dual-role and xHCI. Its [PM660 tree](https://github.com/sdm660-mainline/linux/blob/36d4d5d5474c8c87fae54d06e3bfd12f0841d032/arch/arm64/boot/dts/qcom/pm660.dtsi) lacks a USB connector and role graph. The pinned [Type-C driver](https://github.com/sdm660-mainline/linux/blob/36d4d5d5474c8c87fae54d06e3bfd12f0841d032/drivers/usb/typec/tcpm/qcom/qcom_pmic_typec.c) and [VBUS regulator](https://github.com/sdm660-mainline/linux/blob/36d4d5d5474c8c87fae54d06e3bfd12f0841d032/drivers/regulator/qcom_usb_vbus-regulator.c) do not list PM660 compatibles.

The [Clover Android PM660 description](https://github.com/MiCode/Xiaomi_Kernel_OpenSource/blob/clover-o-oss/arch/arm/boot/dts/qcom/msm-pm660.dtsi) references SMB2 VBUS. The [vendor charger code](https://github.com/MiCode/Xiaomi_Kernel_OpenSource/blob/clover-o-oss/drivers/power/supply/qcom/smb-lib.c) coordinates OTG with charging. The [community SMB2 Type-C driver](https://github.com/samcday/qcom-pmic-typec-smb2) uses an external boost for its PM660 reference phones. Confirm Clover's actual power path and interrupt ownership before enabling VBUS. First test detection and return to USB gadget mode on a temporary boot. Then test a directly attached mouse, storage and hubs. Charge-through needs concurrent host data and input power, verified with battery measurements below full charge and a compatible powered hub.

## Clover USB trial

The [test kernel](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52921211891), [extended USB tree](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52922331949) and [two alternative port modules](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52924191740) were built on Actions. The [trial procedure](../kernel/usb/README.md) keeps the normal kernel and rescue card intact. Rehearsed RAM packaging with the installed v0.5.0 base. The staging tool rejected a wrong digest, source revision and configuration in separate negative tests. The matching kernel, board tree and RAM module set booted via Fastboot on the LTE tablet. Verified the original eMMC root UUID, tmpfs module mount, labwc, Clover UI, USB networking, SSH, 4G and the IMS interface. The device role was active by default. The external trial modules are unsigned and must not be forced into kernels enforcing signed modules.

The default port probe bound with all three PMIC interrupt handlers and boost off. The Mac was recognized as a power source. The previous kernel's timed switch to battery power measured about −450 mA with the display on. The charger returned to automatic control. With the new kernel, the tablet measured about 5 V and 0.97 A at USBIN while the battery received about 0.44 A. This is a **device-mode baseline**, not evidence of simultaneous host and charging operation. The SMB2 power supply reports zero current and voltage at full charge. The probe also reads the separate PM660 RRADC channels when online.

The user tested an OTG adapter and mouse with boost **disabled**. Eleven Type-C interrupts covered removal of the Mac cable, an attachment held for about 28 seconds and reconnection. The stable PM660 sample was CC 0x91, DFP 0x24, no USBIN and no fault. The low nibble 0x4 indicates Rd/Ra, which the first Rd/Open-only classifier excluded. The [revised module](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52924890766) accepts both patterns and leaves VCONN off. After loading the revised driver with source detection armed, the Mac connection still reported device mode, external input present and OTG command zero.

### USB keyboard and mouse

With the revised port driver armed, the tablet entered host mode twice, for roughly 38 and 87 seconds. Both times it returned to device mode on removal. The user confirmed mouse movement. The kernel saw an external hub and a mouse interface, and the probe also saw a USB network interface. Ethernet traffic was not tested. Both OTG fault counters remained at zero. After reconnecting the Mac, USB networking and SSH worked, boost was off and the charger was back in automatic mode.

The user reported no keyboard input during the second test. A downstream low-speed device repeatedly failed descriptor reads (−32) and address assignment (−71). No keyboard registered. The device could not be identified from those errors. They do not establish a keyboard model or a power fault. Retest with a conventional wired keyboard when available. No model-specific quirk was added.

On the same tablet, [keyboard-check](../kernel/usb/keyboard-check.rs) verified udev keyboard classification and 17 key press/release cases through UHID. Three independent USB loopback cycles using the [Actions-built dummy host controller](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52927355013) also passed all 17 cases each. The probe counted one boot keyboard interface and no mouse on that virtual bus. The test includes the Linux USB host stack, usbhid, generic HID and evdev. It excludes the physical connector, hub, xHCI hardware and desktop shortcuts. The exclusive reader only received events from the test keyboard. Removed the dummy controller and confirmed the original USB network, charger mode and 4G remained available.

### Powered dock

The initial PD sink did not always receive a CC interrupt after TCPM reset. The [resampling build](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52928184683) rereads CC and VBUS after restoring Rd. The Mac reconnected as a USB network device link. With the powered hub in place, the dock requested a data role swap. TCPM reached SNK_READY with a 5 V, 1.5 A contract. The tablet was the USB host and power sink at the same time. The USB probe saw a hub, mouse and network interface. The user confirmed mouse movement. No local boost or user-space role request was required.

The first trial had about 30 seconds of sustained host activity with USBIN near 5 V and 0.43–0.58 A measured by the PM660 RRADC. The battery reported Full at 98% with only 10–16 mA indicated. That supports external power delivery, not a claim about net battery charging. The contract is an upper limit. The charger driver independently manages the actual input current.

The [combined build](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52930407327) shares the limited OTG boost path with the PD sink under an explicit module option. Verified module digest, kernel release and source before loading. On the Mac the controller returned to device mode, negotiated 5 V and left boost off. All experiments ran on the temporary kernel.

### Taskbar input controls

The local arm64 development binary ran in the tablet's labwc session at 150% scale. The test used a Wayland virtual pointer and taskbar screenshots. With the taskbar visible, the mouse, keyboard, optional microphone and edit toggle appeared at the leading edge. Manual dismissal moved the active mouse control into a floating strip. Clicking it there ended pointer mode. Clicking the centered grip restored the taskbar. Tested the edit panel, keyboard, landscape and portrait, a left-side taskbar, and automatic hiding after the pointer left. Restored the original compact bottom layout. The session retained sensor access. No voice recording or recognition request was used for these checks.

With the charger online at 96% and the PMIC reporting Full, the taskbar showed an external power badge. Suspending the charger input using the normal charge behaviour control removed the badge. Returning to automatic charging restored it. The on-device UI test binary passed 41 offline tests. Four tests requiring separate SIM, modem or keyring fixtures were skipped.

## v0.8.0 eMMC upgrade

The [desktop build](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52934077834) passed its boot and root filesystem checks. The existing LTE tablet kept its ext4 root, home and system packages. Staged the seven [ARM64 programs](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52933406031) in the inactive slot, verified each on the tablet and reproduced the release bundle byte for byte. The previous slot still reports v0.7.0. The mobile restore service was already installed.

Verified the boot, recovery, partition table and calibration backups and the effective boot-deploy setting. Repacked the matching Actions kernel and USB tree for the existing root UUID with an isolated initramfs build and the device-local Bluetooth adjustment. The new modules coexist with the previous ones. Tested the exact boot payload through Fastboot before installing it. Compared all 64 MiB of the boot partition after writing and again after an ordinary restart. Verified the original recovery, GPT, root identity and unmounted rescue card. No generic root filesystem was flashed.

- Both boots restored the saved mobile data mode, IPv4 on the data interface and the IMS interface. HTTPS to the project site over mobile data returned 200. The SMS receiver registered. No new SMS was sent. Bluetooth initialized and USB networking returned in device mode. The optional PD module was available and remained unloaded.
- Both cameras delivered three frames each using the app's input sizes. A one-second silent stereo stream opened at 48 kHz, S16_LE. Sound quality and live speech recognition were outside this check. The selected voice credential was readable offline after each login. Firefox profile selection, voice and keyboard preferences, SSH authorization and password database checksums matched.
- [Start](images/menu-080.png), [Settings](images/settings-080.png), [Quick Settings](images/quick-080.png) and [pointer mode](images/mouse-080.png) were captured on the installed system at 150% desktop scale. The screenshots use logical pixels.
- The preceding shutdown log contained three warnings in the IPA table cleanup path involving IOMMU unmap and DMA free. The restart completed. The subsequent boot restored 4G and IMS and had no kernel taint during acceptance. The cause of the shutdown warnings remains open.

### Automatic OTG startup after v0.8.0

Installed the [OpenRC hook](../kernel/usb/otg-start.sh) on the existing matching v0.8.0 kernel and module. No new kernel, boot image or root filesystem was flashed. Checked the installed module against the Actions digest. The driver bound to the PM660 with `source=Y` and repeated invocation left it alone. After an ordinary reboot the kernel reported passive detection armed at 17.25 seconds without an SSH load command. The Mac link was in device/sink mode, USB networking and SSH worked and the PM660 ADC read approximately 5.1 V at the input. Bluetooth, 4G and the IMS interface also returned.

On both a live load and the subsequent boot, the Mac connection logged two TCPM hard resets at initial negotiation. It then settled at Type-C current without an explicit PD contract. The controller did not request host mode while attached to the Mac. This external module is unsigned and the kernel logs the corresponding taint. No module verification policy was changed.

### Dual-role dock regression

With the original combined driver and passive detection enabled, the tester reported no mouse response and no charging indication on a powered dock. On the last attachment PM660 reported a debounced Rd/Ra signature with no input power. The tablet started local boost. The TCPM trace recorded three incoming hard resets and a controller reset, followed by another attempt to source. No downstream USB device enumerated during that connection. The overcurrent and OTG failure interrupt counts remained zero. Reconnecting the Mac restored the 5 V sink and USB networking.

The [revised module](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52947296184) first releases CC briefly and presents Rd for a one-second sink preference window before permitting a passive fallback. The hardware limit and fault handling are unchanged. Checked the artifact digest, module version and kernel source before loading it on the installed kernel. The Mac negotiated 5 V PD with the tablet in device mode. Checked the running module's ELF build ID and installed the matching file in the versioned module directory, retaining the original for rollback. The release boot image was unchanged.

On the next powered dock connection the tablet negotiated a 5 V sink contract, accepted a data role swap and enumerated the USB hub, mouse and Ethernet adapter. The tester confirmed operation. The charger stayed online while the mouse was present. PM660 input samples were 5.00–5.04 V and 0.43–0.63 A, with the battery reporting Full at 97%. No OTG fault or overcurrent interrupt was observed. The controller returned to device mode on reconnecting the Mac, with PD input, USB networking and SSH available. This attachment went directly to sink mode, so it did not exercise the new fallback after an initial Rd/Ra detection. Repeat with different plug orientations, a passive mouse and a lower battery level.

The same dock exposed a USB Billboard device. No USB graphics adapter enumerated. The tablet's active display configuration exposes only the internal DSI panel, with Type-C DP Alt Mode disabled. HDMI output was not tested with a monitor. The installed `udl` and `gud` drivers are potential options for compatible USB graphics devices.

### Clover LTE idle lockup and v0.8.2 mitigation

The previous boot's ramoops console showed ten watchdog hard-lockup reports on CPU 5 over 112 seconds. Multiple stacks were in cpu_idle_poll or tick_check_broadcast_expired. CPU 7 did not respond to four backtrace attempts. Two RCU warnings 73 seconds apart gave the same CPU 5 timer softirq count. RPM interconnect timeouts and an IPA runtime-resume warning followed the first lockup report. The most recent USB port event was nearly three hours earlier. There was no orderly shutdown or final panic message. The next boot replayed the ext4 journal and reported a clean filesystem. The last reset mechanism and original trigger are unknown.

The affected CPUs share the 0,5-7 cluster. Its pwr-power-collapse state stops the local timer, while pwr-retention and WFI remain available. The running kernel uses the arch_mem_timer broadcast device. The [boot guard](stability.md) restricts state2 on that cluster after checking the platform. It leaves the performance cluster untouched. This limits exposure to a suspected failure path and does not establish the cause.

#### Screen-off comparison

An on-device development probe switched PM660 from automatic charging to force-discharge for a single six-window comparison, then restored auto. USB stayed attached. Each window was 44 seconds with the first six samples excluded, one battery current and voltage sample per second, panel DPMS off and negative battery current. The numbers are whole-tablet estimates, rounded to mW. Windows ran in the order A B C C B A with radios unchanged.

| Configuration | Mean mW, first / second | Median mW, first / second |
| --- | --- | --- |
| A · original | 491 / 511 | 448 / 442 |
| B · limit state2 on 5,7 | 484 / 526 | 450 / 493 |
| C · limit state2 on 0,5,6,7 | 483 / 514 | 460 / 487 |

The chosen cluster policy averaged about 499 mW against 501 mW originally. The medians were higher under C. Short windows, background activity and gauge variance preclude a battery-life claim. Multi-hour idle and repeated daily use remain open.

#### Development installation and wake checks

Nine isolated tests passed on the Mac and again as an ordinary user on the tablet. They cover state selection, unexpected topology, write failure, recovery policy, panic cooldown, stale dumps, private storage, retention and symlink rejection. The development install only added the independent Rust executable and its OpenRC hook. The desktop remained at v0.8.0 with the v0.8.1 USB fixes, and no kernel, boot image or root partition was replaced.

The original console archive matched pstore byte for byte. It was readable only by root, repeated invocation produced no duplicate, and the copy survived a normal reboot after pstore changed. OpenRC applied the settings automatically. All eight CPUs remained online. After startup, state2 usage on CPUs 0,5,6,7 stopped increasing while the other four continued to use deep idle. The existing hard-lockup detector remained enabled with hardlockup_panic=1 and panic=15. No intentional panic, hard lockup or emergency reset was induced.

Two loginctl suspend requests with RTC alarms set for 18 and 28 seconds produced two successful s2idle cycles and zero recorded failures. The first followed manual blanking and reproduced the known mdss_ahb_clk warning. The second started with the display on and logged no new warning. Five additional Dock blank/power cycles passed. Both desktop process IDs were unchanged, the display was on, automatic charging was restored, and USB, Bluetooth, 4G and IMS interfaces were present. Physical key presses, actual mobile data transfer and long idle were not tested here. The previous shutdown still logged three IPA DMA cleanup warnings before a successful reboot.

## Clover sleep, network and voice trials

### Power key and network recovery

On the installed IPA2 kernel, the user confirmed a short power press turned the panel off and the next one turned it back on. During a separate login1 suspend the user woke the tablet with one press. The PM660 power key interrupt count rose by two, the display returned to On, and the 110-second RTC fallback was still pending. We cancelled that alarm. Across nine successful s2idle cycles the kernel reported zero failed transitions. Both cycles starting with the panel already off logged an mdss_ahb_clk warning. Seven starting with the panel on logged none. The desktop therefore hands a live display to login1. Blanking and then suspending through other means can still reproduce the warning.

Only [s2idle] appeared in /sys/power/mem_sleep. Neither vmin nor vlow reported residency during those tests. CONFIG_SUSPEND and CPU power collapse alone do not establish system suspend-to-RAM. The [pinned PSCI code](https://github.com/sdm660-mainline/linux/blob/36d4d5d5474c8c87fae54d06e3bfd12f0841d032/drivers/firmware/psci/psci.c#L582-L593) registers system suspend only when supported. See [Linux sleep states](https://docs.kernel.org/admin-guide/pm/sleep-states.html) and [SDM630 idle state limitations](https://lkml.iu.edu/hypermail/linux/kernel/2610.1/07131.html). No undocumented firmware power parameters were tried.

After resume the original session retained both modem interfaces and IMS registration, but NetworkManager dropped the generic IPv4 connection. Allowing automatic activation of the existing in-memory connection restored both the default route and HTTPS over clover4g. On a subsequent 24-second sleep the route returned automatically. The first request timed out, then two HTTPS requests succeeded. The Wi-Fi device remained disconnected despite a visible saved profile. Restarting the test Dock in the labwc session automatically associated and returned HTTP 200 over wlan0.

With [the updated Dock](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52986815219) mounted in RAM and launched by labwc, a 25-second and an 80-second alarm both ended with Wi-Fi and 4G automatically connected. HTTPS requests bound separately to wlan0 and clover4g returned HTTP 200 on each run. IMS voice and LTE SMS probes passed. With Wi-Fi explicitly disabled it stayed off across a separate 21-second alarm. Wi-Fi was restored afterwards. These checks used the original modem session with the new NetworkManager property applied in memory.

### Voice implementation

The experimental build imports [Q6Voice](https://github.com/msm8916-mainline/linux/commit/6d047e71eeeb1e1d47ac7c55fb4b5e6c7834f6ca) by pinned revision and file digest, and selects the Clover speaker and internal microphone ports. The GTK application uses [QMI VOICE](https://github.com/linux-mobile-broadband/libqmi/blob/main/data/qmi-service-voice.json) on QRTR node 0. The Dock subscribes to call indications. Answer and hang-up operations recheck the call ID, type, direction and number before acting. The dial pad accepts a single ordinary phone number and never interprets USSD codes. Call audio is intended to run on the DSP. No call recording or call history is implemented.

The [trial kernel](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52984740404) exposed CS-Voice as a duplex PCM. The first audio check hit EPIPE starting an empty playback ring. The virtual frontend has no sample buffer for a normal write. Advancing its virtual playback pointer allowed both streams to start. This verifies DSP session setup only. A second boot required loading the APR, machine and amplifier drivers manually before the sound card appeared.

One outgoing test to the carrier service used a disconnected microphone input and a local automatic hang-up. The modem reported LTE, VOICE_IP, origination. It never reported conversation in the 12-second window. End Call succeeded, zero calls remained, and the microphone selector was restored. Shortly afterwards the modem reported a packet length assertion in lte_pdcp_offload_protocol.c, followed by an IPA BAM offset assertion while restarting. The host stayed up. The registration check blocked another call. Causation is unconfirmed. Do not enable calling for routine use. Answering, rejecting, ringing from idle, speech and media after a connected call remain unverified.

### Temporary boot and IPA teardown

Both trials ran from Fastboot with the test modules and overlays for clover-ui and clover-lte in RAM. Wi-Fi and mobile data came back automatically on the first boot. Both stayed disabled on the second after explicit shutdown. Restoring both connections yielded HTTP 200 on each interface and the read-only IMS and SMS probes passed. The [matching USB driver](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52988225213) loaded from RAM in sink mode. The installed kernel had reported three warnings through ipa_table_exit. Neither the trial reboot with data disabled nor the return to the installed system with both mobile sessions active showed those warnings in the previous boot console. The installed boot image was never flashed.

A separate check ran the revised link watcher in an isolated network namespace on the tablet. Changes to link state and removing only the mux device were ignored. Removing and immediately recreating the parent with a new interface index triggered detection. This test did not provoke another real modem crash.

### Final desktop regression

The [final ARM64 build](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52989338490) passed 61 tests with 5 ignored. Nine independent stability tests passed. Back on the original installed kernel, the final desktop and LTE binaries were mounted temporarily over their installed files. The desktop reconnected a saved Wi-Fi profile. The data service started with automatic activation enabled for the temporary profile and a limit of two NetworkManager retries. After a further 26-second RTC suspend the compositor, Dock and LTE service retained their process IDs, the modem recovery path had not fired, and the display was on. Both HTTPS probes returned HTTP 200, IMS voice and the LTE SMS transport were registered, dialing was disabled and the modem had zero active calls. No new SMS was sent. The previous nine cycles and this final one cover ten successful transitions across two boots. Ordinary reboot discards the temporary overlays.

### v0.8.2 release preflight

The [release UI](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52991271182) passed 57 tests with 5 ignored. All seven programs passed their runtime checks on the tablet. The default build excludes the experimental call UI and listener. The [image workflow](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52992771051) passed 9 stability tests, checked IPA and USB startup, and verified both boot images against the new filesystem. See the [build inputs](release.md#v082-构建与安装).

For an in-place upgrade, the tablet used a separate module directory, the matching USB driver and the release IPA2 ramdisk. The kernel and DTB matched the Actions artifact before adapting the root UUID and Bluetooth settings locally. Fastboot loaded the result into RAM. The eMMC root, compositor, PD driver in device mode, audio card, 4G and IMS were available. The preceding old kernel logged three IPA teardown warnings.

A temporary release Dock launched over SSH could not restore Wi-Fi. Launching it through the active seat on desktop login restored a saved network without a manual selection. HTTPS returned 200 separately over Wi-Fi and 4G. A read-only probe reported IMS registration and the LTE SMS transport. The voice input configuration was readable offline. On this extra desktop logout and login, the old PipeWire session briefly left only a dummy output until the audio service was restarted. Speaker and microphone nodes then returned. Check both again on a normal system reboot.

### v0.8.2 on internal storage

The updater saw the [published release](https://github.com/GaryChangCN/clover-nura-pc/releases/tag/v0.8.2) and its GitHub digest. The direct download timed out. The seven Actions programs were transferred over USB, checked against the build manifest, verified individually and repacked on the tablet. Both the SHA-256 digest and the complete resulting bytes matched the public component package. The inactive slot was staged manually and the current symlink switched atomically. The prior v0.8.0 slot remained available. This checks package compatibility and slot switching, not an end-to-end network installation.

After the temporary boot passed, the tested image, zero-padded to partition size, was written to the internal boot partition and read back in full. A normal restart loaded the expected IPA2 release from eMMC. Both desktop and LTE executables matched the release binaries. The previous console ended with a normal restart and no IPA teardown warnings. The startup guard applied the four idle limits and a 15-second panic timeout. Recovery and GPT compared equal to the backups. The rescue card remained unmounted. Its unused pre-partition gap gave inconsistent reads. The partition table and sampled filesystem blocks were repeatable, kernel write counters were zero and a read-only ext4 check passed. The SSH authorized keys, Firefox profile index, voice settings and keyring files retained their hashes.

Wi-Fi and 4G restored automatically. Each returned HTTPS 200. IMS and the LTE SMS transport were registered. Bluetooth was powered, USB was in device mode with OTG detection enabled, and the selected voice input credentials could be read offline. Both amplifiers initialized. A startup ASoC warning preceded the working speaker and microphone routes. A silent 16-bit playback stream reached the hardware PCM in RUNNING state. No listening test, speech API request, new SMS, call or external accessory test was performed in this pass.

A 35-second RTC alarm woke the tablet from s2idle. The kernel reported one successful suspend and zero failures. The screen was on, and labwc, the Dock and the LTE service retained their process IDs. Both network probes, SMS transport, voice credential access and silent speaker playback passed again. This short test does not establish long-term idle stability or battery life.

### Desktop latency and session lifetime

Development build on the v0.8.2 eMMC installation, 8-inch LTE tablet, portrait, scale 1.5. The tablet had about 2.9 GiB available and no swap use at idle. The kernel exposed no CPUFreq policies. In a short, single-thread integer loop, CPUs 0 and 5–7 completed the same work in 61 ms, CPUs 1–4 in 141–143 ms. User-mode PMU counts were roughly 1,370 and 596 cycles per microsecond respectively. These are workload-specific observations on this boot. The topology's nominal capacities alone were a poor predictor of latency.

The new UI checks the model, topology, CPUFreq and inherited CPU mask. A short paired comparison runs once per applicable UI process. When both clusters are available and the lower-rated cluster takes less than two thirds of the time, the UI requests that cluster for Settings layout and for GTK frame clock updates in the Dock and Settings. The guard restores the full mask. Set `CLOVER_DEFAULT_SCHEDULING=1` before launching the application to opt out. Tested the main threads back on all eight CPUs between frames. No global frequency, idle, scheduler or thermal changes. Forcing all of Foot onto one cluster also affected commands it would launch, so the terminal and its shell retain the normal CPU mask. Varying Foot worker count did not show a reliable startup advantage.

A temporary Wayland client timed launching Settings → About until labwc advertised that window, then closed only the test window. This measures compositor mapping with a warm filesystem cache, not touch-to-photon latency. Original UI samples were 1,992, 1,977 and 1,968 ms. Two installed development launches with no Settings process took 1,705 and 1,681 ms. Four reopens in each run took 601–608 ms. A separate four-run comparison to the first Wayland buffer commit with the initial scheduling change alone took 1,431–1,459 ms versus 1,578–1,590 ms on the old UI. Do not compare different timing endpoints directly.

The window and its pages are discarded on close. Existing GTK and font mappings can be reused for up to 20 seconds, unless available memory is below 512 MiB at close. The retained process had about 13 MiB of anonymous PSS plus file-backed and shared memory on one run. It exited after the timeout. The session helper had 436 KiB PSS and blocked in poll with no periodic timer. The UI tests passed 45 checks with four environment-dependent tests skipped. A separate process-group isolation test passed on ARM64.

After confirming the desktop had no open applications or audio streams, we stopped the supervised PipeWire process. Its new private group recovered the speaker and microphone routes with the prior levels. Logging out through labwc left none of the tracked old session processes alive. The subsequent active login had one instance of each service. The guard watches the server process, not individual audio nodes or silent hangs. Two quick restarts are allowed before giving up until a later session.

A 35-second RTC wake from s2idle preserved the compositor, Dock, audio server, session helper, WirePlumber and LTE PIDs. Wi-Fi and 4G each returned HTTPS 200. The local voice keyring read succeeded. A silent 16-bit test reached the speaker PCM in RUNNING state. No additional suspend failure, lockup, RCU stall or kernel warning was observed. No overnight run, listening test or battery-life measurement was performed.

After a normal reboot the running UI and session binaries matched the development checksums. labwc and the Dock processes started around 17.2 and 19.9 seconds of kernel uptime respectively. Process creation is not equivalent to a usable first frame. A startup ASoC routing warning was still present. The built-in speaker and microphone subsequently appeared, silent playback reached ALSA and the previous volume levels were intact. Both network probes, automatic keyring access, Bluetooth and USB detection passed. Three simulated keyboard toggles changed the tested screen region on opening and restored it on closing. No screenshots were saved.

This is an in-place development installation. The official v0.8.2 release is unchanged. The old UI, Settings launcher, desktop autostart and checksums are retained in a private, root-only backup on the tablet. For this installation, roll back only while the same v0.8.2 component slot is still selected. Check the saved and installed digests, restore those three files using temporary files and atomic renames, then restart the desktop. The original autostart no longer launches the helper. A component-only rollback does not restore system launchers. No kernel, boot, recovery or SD image was written during this work.

### SDM660 CPU frequency scaling

The v0.8.2 IPA2 kernel has no CPUFreq policy on the 8-inch LTE tablet. The [Qualcomm CPRh and OSM v16 series](https://lore.kernel.org/lkml/20261219-cpr3-gfx-v16-0-34de6f321794@oss.qualcomm.com/) describes why SDM660 stays at the bootloader's rates. The optional `test_cpufreq` build backports the CPU portions and [two SAW fixes](https://lkml.iu.edu/2610.2/07335.html) to the pinned kernel. The [kernel patch](../kernel/sdm660-cpufreq.patch) records the revisions. It leaves the GPU driver alone.

| Cluster | DT CPU addresses | Linux CPUs on this tablet | OSM domain | CPRh thread |
| --- | --- | --- | --- | --- |
| Silver | 0–3 | 0, 5–7 | 0 | 1 |
| Gold | 0x100–0x103 | 1–4 | 1 | 0 |

Use the CPU masks reported by the running kernel when measuring. The DT labels cpu0–cpu3 correspond to Gold. The boot CPU is Silver. Neither a higher capacity value nor a driver frequency request proves that the hardware changed rate. Check CPUFreq policies, per-cluster throughput and user-mode PMU counts together. The speed bin and calibration come from the chip. Keep schedutil, TSENS and the existing idle-state guard enabled. The CPU zones request passive cooling at 70 °C.

For a RAM trial on v0.8.2, fetch the verified matching kernel and USB artifacts from Actions. Extract the unmodified compressed ramdisk from the matching generic release boot image. In a fresh temporary directory on the tablet as an ordinary user, run:

```sh
python3 -I ../stage.py --ram-trial ../kernel.zip "$kernel_sha" "$run_attempt" ../ramdisk --pd ../pd.zip "$usb_sha"
```

Use the two archive digests from GitHub and the kernel run ID with its attempt number. The PD module must have the matching source, release and vermagic. Only clover-pd enters the RAM module tree. Keep the resulting boot image and the Bluetooth derivative private. Use Fastboot temporary boot and verify that /usr/lib/modules is backed by tmpfs. A normal reboot discards that module tree and returns to the installed kernel.

#### Isolating the change

[Kernel 53006790359-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/53006790359) and [USB 53008463380-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/53008463380) were built on ARM64 Actions. The first RAM boot added qcom_cpufreq_osm to the module blacklist. Both SAWs and CPRh were bound. Before loading OSM explicitly, a pinned 12 million iteration integer chain took 142–144 ms on Gold and 61 ms on Silver. After loading, two passes took 39–42 ms and 45–47 ms respectively. Gold PMU counts rose from 592–597 to 2,019–2,176 user cycles per microsecond of wall time. These counts include the impact of preemption and frequency transitions.

On the second RAM boot, automatic probing initialized eight Silver and seven Gold OPPs at 10.3 seconds, before labwc and the UI. Both policies used schedutil. The exposed ranges were 300–1,843.2 MHz and 300–2,208 MHz. The scheduler reported capacities of 534 and 1,024. All five CPU thermal zones had a cooling device. No governors, voltages, thermal thresholds or minimum rates were forced for the comparison.

Compared with the installed v0.8.2 kernel on the same eMMC userspace and development UI. Integer workers ran checked chains of one million wrapping multiply, rotate and XOR iterations. The short single-worker tests lasted five seconds per cluster and six seconds unrestricted. The eight-worker test ran for twelve seconds. Five CPU sensors were sampled every 125 ms with an early stop at 67 °C.

| Workload | Installed kernel | Automatic OSM |
| --- | ---: | ---: |
| Gold, one worker, M iterations/s | 75.95 | 276.06 |
| Silver, one worker, M iterations/s | 196.17 | 261.39 |
| Unrestricted, one worker, M iterations/s | 76.30 | 275.75 |
| Unrestricted, eight workers, M iterations/s | 1,089.45 | 2,104.99 |
| Settings → About, first buffer commit | 1,967.5 ms | 649 ms |
| Foot, first buffer commit | 305 ms | 163.5 ms |

Application results are medians of four fresh-process launches with unrestricted scheduling, interleaved with opposite-order cluster-specific launches. A Settings warm-up was excluded. The measurement ends at the first Wayland buffer commit. The temporary UI placement workaround was disabled on both kernels. The eight-worker CPU temperature started at 29.5 °C and peaked at 36.3 °C on the installed kernel, versus 37.2 °C and 56.5 °C with OSM. These runs cannot predict sustained throughput or battery life.

On the automatic boot the first digital codec MCLK request failed with Q6AFE status 0x16 and -EINVAL. The sound card was missing until the same device was reprobed. Its speaker and microphone routes then appeared and silent playback reached ALSA. A 35-second RTC wake from s2idle preserved the desktop and audio processes and the new frequency policies. This prompted a Clover LTE-only bounded MCLK retry on the next kernel build.

On the same boot, deltas from CPUFreq time_in_state showed 97.8% Silver and 98.1% Gold residency at 300 MHz over 150 seconds without input, including automatic screen blanking. During another 180 seconds entirely screen-off, the figures were 98.6% and 98.0%. CPU sensor readings afterwards were 31.1–33.1 °C. USB remained connected. These are kernel policy counters, not direct measurements of energy consumption or time asleep.

#### Audio timing follow-up

[Kernel 53009279942-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/53009279942) and [matching USB module 53012342768-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/53012342768) passed the artifact checks. The DTB matched the previous trial byte for byte and the kernel configuration differed only by local version. The digital codec module contains the board check and retry path. A failed initial MCLK enable with -EINVAL permits five retries after 50, 100, 200, 400 and 800 ms. A persistent error still fails probe. No retries run during playback or idle.

#### CPU scaling on internal storage

The 53009279942-1 trial remained up for 6 h 39 min before the pre-install checks. The sound card appeared automatically. A 35-second RTC alarm woke the tablet from s2idle. Before and after suspend the speaker PCM reached RUNNING, and a local microphone test detected the 750 Hz and 1,250 Hz tones in order above baseline. Only aggregate signal levels were used. Neither the trial nor the subsequent eMMC boot logged an MCLK rejection, so recovery from that specific failure remains unexercised. The earlier ASoC startup routing warning still appeared once on each boot.

The permanent image retained the tested kernel, device-specific DTB, boot arguments and early modules. The temporary module tree and its mount hook were removed from the initramfs. All 821 module and index files were verified on the installed Linux filesystem. Take care when checking these archives on case-insensitive hosts. The two netfilter files named xt_TCPMSS and xt_tcpmss must stay distinct. The previous kernel modules and private rollback backups were retained. The padded boot partition was compared in full, including after a normal reboot. The active module path was on the eMMC ext4 root. GPT, Recovery, the unmounted rescue card partition table and the selected personal configuration hashes matched the pre-install checks.

The installed kernel repeated the audio test on both sides of an RTC wake from s2idle, with one successful suspend and no failures. The desktop, audio and LTE processes kept their PIDs. Both Wi-Fi and 4G returned HTTPS 200 after wake. IMS was up, Bluetooth was powered and the offline voice keyring check passed. Post-wake integer tests measured 40–43 ms on Gold and 45–47 ms on Silver. The unrestricted worker reached 275.58 M iterations/s for five seconds. Eight workers reached 2,152.25 M iterations/s over ten seconds with a 56.2 °C peak. This was an in-place kernel update on v0.8.2 with the development desktop. No public release, deep sleep, listening test or battery endurance test was part of this installation.

### v0.8.3 on internal storage

The [ARM64 UI workflow](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/53136208706) passed 59 tests and skipped five. The [image workflow](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/53136539748) passed the session helper test, nine startup guard tests and the image checks. The published tag points to the image build's source commit. Its kernel and PD module input digests match the installed CPU scaling build. The boot partition and 821 module and index files were verified, so this upgrade retained them in place.

The tablet detected the [stable release](https://github.com/GaryChangCN/clover-nura-pc/releases/tag/v0.8.3). The direct package download timed out and the old slot remained active. The seven USB-staged Actions programs passed their ARM64 checks. Repacking them on the tablet reproduced the public update byte for byte. We switched the inactive slot into service and updated the session helper and launchers separately. The v0.8.2 slot and private backups of both previous slots and startup files were retained. This was an in-place upgrade. A full online download and a clean installation of the new root filesystem remain unverified.

Following a normal reboot from eMMC, the running Dock, wallpaper and LTE programs came from the new slot. All seven component hashes and the session launch files matched. The update check reported v0.8.3 current and v0.8.2 available for rollback. The selected SSH, Firefox, voice configuration and keyring hashes matched the pre-install values. The two schedutil policies, the four idle limits and the watchdog were active.

A 35-second RTC alarm woke the tablet from s2idle. The system reported one success and no failures. The screen came on and the desktop, audio and LTE processes retained their PIDs. After wake both Wi-Fi and 4G returned HTTPS 200. IMS was up, Bluetooth was powered and the local voice keyring check passed. The prior single ASoC routing warning was still present at startup. Both before and after sleep, silent speaker playback and microphone capture to /dev/null reached ALSA RUNNING. No listening, recording quality, new SMS or endurance test was performed for this release.

## Clover OTA rehearsal

Development build for v0.9.0 on the 8-inch LTE tablet running the installed v0.8.3 system. The production boot, recovery, partition table, user home and rescue card were left in place. No new kernel build or real boot switch was performed.

- Compiled the updater and its test harness for ARM64 musl on the Mac. Tested on the tablet in a private tmpfs as a non-root account. A separate root-only, read-only preflight checked the eMMC root, model, UUID, boot and recovery devices, boot-deploy guard, battery and running IPA2 modules. The GTK app passed cross-target type checking with native probes skipped. It has not been linked or exercised through the settings window in this round.
- Reused the v0.8.2 boot copy and v0.8.3 components, kernel, device tree, module tree, session and startup files. Included the development guard and boot helpers. The test archive was about 34 MiB, with 810 module and index records. It was a fixture, not a candidate for distribution. Compared the generated kernel, appended device tree and command line against the installed generation. Unpacked ramdisks had identical path sets, contents, modes and ownership, despite the compressed sizes differing.
- The tablet fetched public v0.8.3 metadata. Direct release downloads intermittently timed out. The official GitHub asset API served a 64 KiB range, then the updater resumed into the same file and verified all 8,291,568 bytes against the release digest and local artifact. This network run took about six minutes. Tested the later pause/percentage implementation separately with a pipe, without a second network transfer.
- Exercised low battery, malformed and duplicate records, mismatched digests, verification of the seven ARM64 programs, download pause through a pipe, service replacement and a failure injected after writing a regular file representing boot. Verified restoration of the old boot and services, retention of private test files, and no writes to the simulated recovery. Tested a v1 bootstrap followed by the same-tag system upgrade. With the same kernel ABI, the boot file modification time stayed unchanged across install and rollback.
- Simulated the next boot with fixture processes and a different boot ID. A matching kernel and desktop cleared the journal. The wrong running kernel and interrupted activation restored the prior generation. A damaged backup failed validation. This does not exercise bootloader behavior, physical power loss, the real OpenRC startup sequence or recovery before userspace.

### Screen-off inhibitor costs

The original distribution configuration polled two plugins every six seconds. The new Rust check reads the apk database lock identity and SSH session titles in one process. Both implementations allowed idle sleep for a non-interactive management connection and blocked it for an interactive PTY. The new check was installed with the prior guard and configuration saved privately under `/var/backups/clover-ota090.*/` on the tablet and the distribution service restarted. Verified the actual elogind sleep inhibitor appeared while the terminal was open and disappeared after disconnect. Lock matching was tested with simulated data, without taking the live package database lock.

| 65-second samples with backlight at zero | Original | Combined check |
| --- | --- | --- |
| Inhibitor and waited-for children, CPU seconds | 0.82, 0.85 | 0.16, 0.16 |
| System-wide process creations | 272, 175 | 87, 15 |

CPU seconds use the sum of the four CPU counters in the service's proc stat entry at 100 ticks per second. System-wide process counts include unrelated activity and setup traffic. USB power remained connected and the battery was full. This is a reduction in the service's CPU cost. Battery life, long-idle energy and deep suspend were not measured. The kernel still exposed only s2idle.

### v0.9.0 eMMC OTA

During preparation, before any candidate installation, v0.8.3 rebooted following a hard lockup after 107,360 seconds of uptime. CPU 1 was in a cross-CPU wait during a kernel text update. CPU 2 did not acknowledge the panic stop request. This does not identify the original cause. The v0.9.0 startup guard also limits performance-cluster power collapse on the matching OSM topology. WFI, retention, cpufreq and cooling remain available. A short test cannot establish long-term reliability or battery impact.

The [ARM64 program build](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/53336801547) passed 61 tests and skipped nine. The [image build](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/53337794529) passed one session and 11 guard tests and checked both boot images against the generated root. The firmware-bearing images are excluded from public attachments. The package manifest moved to FFmpeg 9.1-r2. Candidate code and build inputs are pinned in build.txt.

After checking backups, the seven programs ran on the tablet and repacked to the same v1 digest as Actions. Staged the verified v2 package via USB and used the Actions updater's privileged candidate entry for the real eMMC transaction. The running kernel, device tree and modules matched. Verified boot, recovery, GPT, rescue card partition table and the beginning of the SD filesystem, selected Firefox and SSH files, voice configuration and mobile preferences. The unpartitioned SD gap outside those regions returned inconsistent data across reads. Linux reported zero sectors written to the SD card. No rescue card files were mounted or modified.

On the first normal reboot, the startup check cleared its journal automatically. Verified the new programs and startup services against the build. Settings displayed the v0.8.3 rollback entry. An RTC alarm woke the tablet from s2idle. The compositor, session, PipeWire and LTE processes survived. After waking, both wlan0 and clover4g returned HTTPS 200. IMS remained active and the voice keyring lookup succeeded. Silent playback and microphone capture to /dev/null reached ALSA RUNNING.

Used the installed rollback command and rebooted from eMMC. The v0.8.3 slot, seven program hashes, previous services and previous rollback target matched the baseline. Verified network traffic, IMS, Bluetooth power, USB driver, audio endpoints and local voice secret lookup again. The original four-core idle policy was restored at boot. Reapplied the temporary performance-cluster guard until the final installation. No boot write, destructive reinstall, OTA kernel transition, phone call or test SMS was involved.

After publication, the v0.8.3 updater downloaded the full [v1 release asset](https://github.com/GaryChangCN/clover-nura-pc/releases/tag/v0.9.0) from GitHub. Rebooted and confirmed that the new updater offered the same release's v2 system package. To exercise resumption, USB supplied the first 35,127,296 bytes. The tablet fetched the remaining 195,062 bytes from GitHub and verified the full 35,322,358-byte package. Ran both steps through the installed updater CLI.

After the second reboot the startup check cleared the journal. The updater reported current v0.9.0 and previous v0.8.3. Rechecked the rollback programs and backup hashes, active services, both CPU clusters' idle guards, personal file samples and voice keyring access. Wi-Fi and 4G each returned HTTPS 200, IMS was active, Bluetooth was powered and both ALSA streams reached RUNNING. Removed the download cache and candidate files while retaining the rollback data.

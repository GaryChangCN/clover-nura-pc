# 构建、试用与发布

## 启动安全

即使根分区在 microSD 上，系统仍然可以访问 eMMC。曾有一次安装 iio-sensor-proxy 时，软件包触发了重建 initramfs，随后 boot-deploy 向内置 boot 写入了发行版镜像。即使使用 `fastboot boot` 临时引导，这条自动写入路径也可能存在。

**在现有设备执行任何 apk 安装、删除、升级或 mkinitfs 操作之前**，先保留原设备 boot、recovery、分区表、校准和需要的用户数据备份，验证镜像长度与 SHA-256。以下只读检查适用于本项目的 boot-deploy 版本。

```sh
(
  set -e
  findmnt -no SOURCE,FSTYPE /
  lsblk -o NAME,SIZE,TYPE,PARTLABEL,MOUNTPOINTS
  . /usr/share/boot-deploy/boot-deploy-functions.sh
  source_deviceinfo
  source_boot_deploy_config
  printf 'flash_kernel_on_update=%s\n' "$deviceinfo_flash_kernel_on_update"
  test "$deviceinfo_flash_kernel_on_update" = false
)
```

值不是 `false`、路径缺失或运行失败时停止包操作。新镜像在 `/etc/deviceinfo` 添加 `deviceinfo_flash_kernel_on_update="false"` 并验证加载结果。旧系统必须另行处理。此检查针对当前部署脚本，不是物理写保护。需要更新的启动文件只在隔离环境生成。

若内置 boot 已经改变，不能假设重启会回到 Android。先确认原机备份和已验证的临时引导方案。不要硬编码 mmcblk 编号，Linux 与 recovery 的枚举可能不同。

## 首次登录与管理员权限

| 账号 | 原始镜像中的状态 |
| --- | --- |
| `user` | TinyDM 自动登录，属于 `wheel` 组。初始密码锁定，无默认密码。自行设置后，用自己的密码执行 `sudo` 或确认管理操作。 |
| `root` | 密码锁定，禁止 SSH 登录。正常使用无需开启。 |

**全新安装**时，先校验镜像，在可信的 ARM64 Linux 维护环境中确认目标根分区已离线挂载到 `/mnt/new`。检查目标设备、UUID 和系统信息，确认不是维护环境自身的根分区，再交互式设置密码。

```sh
findmnt --mountpoint /mnt/new
cat /mnt/new/etc/os-release
sudo chroot /mnt/new /usr/bin/passwd user
```

不要将密码作为参数、构建变量或日志内容。SSH 只接受密钥，按[安装说明](#可选的干净-microsd-验收)配置自己的公钥。自动登录不提供物理访问保护。**保留数据重刷**时先按下文恢复快照，勿提前修改新镜像的账户、密钥或主目录，否则会破坏出厂校验。迁移后沿用原密码。

## 这台平板怎么运行 Linux

原厂解锁后的引导程序加载 Android 格式的启动镜像，镜像里装的是 Linux 内核、设备树和 initramfs。initramfs 按 UUID 查找 eMMC 或 microSD 上的 ext4 根分区，由 OpenRC 启动系统服务。桌面直接使用 Linux 的显示、输入和网络接口，无需启动 Android 用户空间。设备仍依赖原厂引导链、基带和硬件固件。

```mermaid
flowchart LR
    F[临时 Fastboot 引导] --> K[内核 · 设备树 · initramfs]
    B[内置 boot] --> K
    K -->|内置根 UUID| E[eMMC userdata]
    K -->|RC1 UUID| R[microSD 救援卡]
    R --> O[OpenRC]
    E --> O
    O --> L[TinyDM → labwc]
    O --> N[BlueZ · NetworkManager]
    L --> U[Dock · 设置 · 键盘]
    L --> A[Firefox · PCManFM-Qt · Alacritty · Foot]
    L -. 旧应用按需 .-> X[XWayland]
```

**boot 决定加载哪个内核，根分区决定系统和应用主要从哪里读写。** 把 boot 写到内置存储，应用仍会从它指定的根分区加载。样机只读测试中，eMMC 顺序读取为 204.0 MiB/s，测试卡为 69.9 MiB/s。4 KiB 随机读分别为 1,762 和 887 次/秒。[测试方法与限制](bring-up.md#resource-use-on-one-4-gb-tablet)

## Clover 终端构建

UI 工作流按 [SHA-256](../ui/alacritty.sha256) 校验 Alacritty 0.17.0 源码，应用 [Wayland 补丁](../ui/alacritty.patch) 后使用上游 Cargo.lock 构建。升级时一并更新工作流的下载地址、版本校验、摘要和补丁，并重做[实机对照](bring-up.md#alacritty-wayland-presentation)。旧版 UI 产物缺少终端和许可文件，不能用于这版镜像。

镜像保留发行版的 `/usr/bin/alacritty`，桌面和交互式命令使用 `/usr/local/bin/alacritty`。可用 `readlink -f "$(command -v alacritty)"` 核实。回退时先恢复 Dock、labwc 的 rc.xml 和 menu.xml、OpenCode 入口，再移除本版新增的本地 Alacritty.desktop 和用户命令链接，最后移除本地终端程序。不要改动个人终端配置。

## RC2 内置安装记录

8 英寸 LTE 样机使用 RC2 构建 及本机生成的 IPA2 蓝牙启动镜像。RC1 救援卡在迁移前完成两次冷启动，分别验证了移动数据和蓝牙控制器。安装前已验证原 boot、TWRP 及卡的启动文件。

1. 核对两块存储的硬件标识、GPT 分区名称和范围。RC1 和 RC2 使用不同的根分区 UUID。不得依赖 Linux 和 TWRP 之间的块设备编号一致。
2. 在救援卡上运行时，单独将 RC2 分区镜像写入未挂载的 userdata，清缓存后核对完整镜像，离线检查并扩展 ext4。为本机设置用户凭据和单独的 SSH 主机密钥。
3. 暂时保留原 boot，用 Fastboot 临时启动 RC2，检查根分区、桌面、基带及实际联网。验证通过才更新内置 boot，并逐字节读回。未改动 GPT、引导程序、recovery、system、vendor 或固件分区。
4. 普通重启后无需发送启动镜像，根文件系统来自 eMMC，约 44.7 GiB 可用。桌面、蓝牙控制器、Wi-Fi 扫描、SIM 数据和 HTTPS 可用。运行超过 110 秒无基带崩溃。复核 boot 和 recovery 通过。

**userdata 中的 Android 应用和数据已清除。** Linux 根分区未加密，桌面自动登录。原 boot 备份无法还原 Android 用户数据。需要救援时优先用 Fastboot 临时引导配套 RC1 卡。切勿在 TWRP 中格式化 data。安装后尚未验证拔卡断电冷启动或回刷原系统。

## 一个版本的构建顺序

公开仓库使用三套手动工作流，无需添加个人访问令牌。要复现 v0.3.1 的硬件功能，在 IPA2 工作流中关闭 `trees_only`，开启 `test_speakers`、`test_camera_bus` 和 `test_camera_sensors`。Rust 与 IPA2 可分别运行，两者成功后再组装桌面镜像。旧版记录中的运行号不能用于本仓库。

复现 [v0.8.3](#v083-构建与安装) 时，在 v0.8.2 的 IPA2 选项基础上再开启 `test_cpufreq`。必须用这次构建的 ABI 生成配套 USB 模块。临时引导时核对两个 CPUFreq 策略、温控设备、声卡和休眠恢复。复现 v0.8.2 时保持此选项关闭。

1. 整理一批功能，更新 [CHANGELOG](../CHANGELOG.md)。记录上一次已验证的环境，未验证项单列。推送不会触发系统或桌面构建。项目官网由 GitHub Pages 从 main 分支的 docs 目录自动发布。
2. 需要 LTE 时，优先复用同仓库、主分支、人工触发且成功的 [IPA2 工作流](https://github.com/GaryChangCN/clover-nura-pc/actions/workflows/ipa2.yml) 产物。产物过期或修改内核时，先重新运行该工作流。记录 `RUN_ID-ATTEMPT`，例如运行号 12345 的第二次尝试写作 `12345-2`。
3. 手动运行 [Rust UI 工作流](https://github.com/GaryChangCN/clover-nura-pc/actions/workflows/ui.yml)。编译和单元测试成功后记录 `RUN_ID-ATTEMPT`。同一份产物包含 clover-ui、clover-rotate、clover-wallpaper、clover-lte、clover-bt-unblock、clover-data、clover-update 和 Clover 修正版 Alacritty。六个辅助程序独立运行，不链接 GTK。二进制不包含个人配置。测试用的 layer-shell 库仅供开发机临时验证，镜像通过 apk 安装系统库。
4. 在 [桌面工作流](https://github.com/GaryChangCN/clover-nura-pc/actions/workflows/build.yml) 的 main 分支选择 Run workflow。将上一步的编号填入必填项 `ui_run`。`ipa_run` 留空只生成发行版内核，填写后还会生成同一根分区可用的 IPA2 引导镜像。如需实验性 USB 支持，在 `ipa_run` 使用启用 `test_usb` 的内核，`usb_port_run` 指定使用该内核 ABI 的驱动。仅当原内核包缺少配套的 USB 设备树时，再用 `usb_tree_run` 指定同源同配置的诊断树。从 v0.8.0 后的构建起，提供 `usb_port_run` 时会核对模块构建提交中的驱动源码，并安装[自动识别入口](../kernel/usb/README.md#自动识别与回退)。两项 USB 编号均使用 `RUN_ID-ATTEMPT`，构建方法见 [USB 说明](../kernel/usb/README.md)。只需要 Actions 产物时将 `draft_version` 留空。
5. 创建双内核候选草稿时，将 `draft_version` 设为与 CHANGELOG 二级标题完全相同的标签，例如 `v0.1.0-rc.1`。工作流验证文件与源码提交后生成 **Draft + Pre-release**，不会自动公开。Actions 的普通产物保留三天，草稿附件单独保存。
6. 新一批优化使用新候选编号，不覆盖上一版的下载文件。实机复测完成后补上实测记录、已知问题和回退方式，经维护者确认再发布。公开前逐项检查许可证、内核对应源码、补丁、构建配置与第三方组件再分发条件。

构建在 GitHub ARM64 执行器上运行。脚本固定 pmbootstrap、pmaports、字体、雾凇输入和 OpenCode 版本。发行版仍从滚动仓库取二进制包。保留每次实际产出的校验值和版本清单，不能保证未来同一提交的二进制逐位相同。

### 镜像文件

完整镜像包含第三方设备固件。公开版本提供源码与构建清单，使用 Actions 自行构建后请核对同一批次的 `SHA256SUMS`。两个引导镜像共用一份根文件系统。

| 文件 | 用途 |
| --- | --- |
| `cloverlte-system-v1.bin` | Clover 系统组件更新包，仅用于已经安装更新工具的版本 |
| `cloverlte-ota-v2.bin` | Clover 系统 OTA，配套 IPA2 和 USB 驱动构建才会生成 |
| `rootfs.ext4.zst` | 解压后是单个 ext4 分区镜像，不能当作带分区表的整卡镜像 |
| `boot.img` | 发行版内核，用于基础桌面和对照测试 |
| `boot-ipa2.img` | 可选 LTE 测试内核。模块已经装进同一份根文件系统 |
| `build.txt`、`packages.txt` | 源码提交、构建编号、软件包版本和输入校验信息 |
| `ipa2.config`、`ipa2.release` | 使用 IPA2 时的内核配置和模块版本 |

**不要混用不同批次的 boot 和根分区。** 通用镜像不含个人 SSH 密钥、可复用登录密码、SIM 信息或蓝牙地址。带有设备地址的蓝牙测试镜像必须单独生成，不能上传。

### Clover 组件发布

从 v0.6.1 正式版开始，UI 工作流将七个 ARM64 程序打包为 `cloverlte-system-v1.bin`，桌面工作流核对同一批产物并将更新包加入校验清单和发布草稿。发布正式版时，标签必须与 Cargo 版本一致（如 `v0.6.1`），保留该附件。检查附件、第三方依赖许可和实际安装结果后再发布。不要把含固件的镜像、个性化文件或备份随包公开。

[更新工具](../ui/src/update.rs) 只查询本仓库最新非预发布版本。安装时重新读取版本和 GitHub 提供的 SHA-256，比对下载长度、摘要、包头版本及 ARM64 类型。信任边界为 GitHub HTTPS 和本仓库发布权限，没有另外的离线签名。更新程序不接受自定义地址。v1 只含固定的七个程序。

程序目录位于 `/usr/local/lib/clover/slot-a` 和 `slot-b`，共用 `current` 链接。安装前逐个执行 `--verify`，检查完成后原子切换链接。回退仅在有更早的可用目录时开放。已运行的程序要重启才会全部切到目标版本。桌面异常时，可从本机终端或 SSH 执行 `/usr/local/sbin/clover-update previous`，再用 `sudo /usr/local/sbin/clover-update rollback vX.Y.Z` 指定上一步显示的版本。

没有更新工具的设备需先[保留数据升级](#保留数据升级和重刷)。v1 不升级内核、固件、Alpine 软件包、终端或会话配置，不运行 apk、不写 boot。

### Clover 系统 OTA

v0.9.0 针对已在 eMMC 的 userdata 上运行 IPA2、配有完整启动服务的 8 英寸 LTE 版。**只管理 Clover 自身的系统组件**。不替换根文件系统，不改变分区表，不装基础发行版软件包、固件、浏览器和第三方 CLI。跨发行版升级或缺少运行依赖时仍须使用保留数据安装。不要删除独立救援卡和设备原始备份。

1. 构建时提供匹配的 UI、IPA2 和 USB 驱动工作流编号。[镜像脚本](../scripts/ipa-image.sh) 从同一批次打包 v1、内核、设备树、配套模块、会话程序、引导工具和固定服务文件。模块路径只允许规定的内核目录和索引输入。构建后核对清单、许可和候选版本，公开包不得含 ramdisk、整份 boot、设备地址或用户数据。
2. 更新器优先读取 v2，拒绝降级与损坏的 v2。只有 v1 的老更新器先换桌面，下一次检查可完成同标签 v2。更新器再次核对正式版元数据，以附件 ID 和固定仓库发布地址下载，校验完整长度与摘要。两类更新分别确认。下载缓存及每个槽位的备份保存在仅 root 可访问的 `/usr/local/lib/clover/.ota/`。
3. 写入前核对机型、MMC 设备、分区名、ext4 UUID、运行内核、boot-deploy、60% 电量和下载后至少 1 GiB 可用空间。备份当前 boot、recovery 和服务文件，校验后在本机用[引导工具](../kernel/stage.py)复用原 ramdisk、替换早期模块，保留根 UUID 和已有蓝牙策略。新驱动按内核版本并存。内核版本未变时，要求内核、设备树与配套模块匹配并跳过 boot 写入。
4. 安装期间使用 elogind 阻止正常关机与睡眠，记录切换阶段，读回核对引导后切换桌面。重启后由 OpenRC 的 `00-clover-ota.start` 启动独立检查器，核对运行内核、boot 摘要及程序，最多等待约 90 秒确认 labwc 和新任务栏。通过后清除待确认状态，不常驻检查。
5. 写入中报错时尝试立即恢复。设备能进入 OpenRC 时，检查器处理未完成的切换和启动检查失败，恢复备份后需再重启才能运行旧内核。电量过低、备份损坏、分区身份无法确认或引导已被其他工具更改时停止。手动回退使用上一节的命令，按整套组件回退，不能只切换 `current`。

**恢复边界**　双目录只覆盖用户空间。设备只有一个 boot 分区。引导写入时断电、内核卡在进入 OpenRC 之前或根文件系统不可用时，设备无法自行运行检查器。可通过救援介质检查 `ota-pending` 所指目录中的 `before.img` 和 `before.img.sha`，按[启动安全](#启动安全)核对本机备份与分区。不要用其他设备的 boot。同一内核下的 OTA 验收不覆盖写入不同内核时的掉电恢复。[隔离测试记录](bring-up.md#clover-ota-rehearsal)

### v0.9.0 构建与安装

[正式版](https://github.com/GaryChangCN/clover-nura-pc/releases/tag/v0.9.0) 复用 v0.8.3 的内核配置、内核和 USB 模块。v1 和 v2 两个附件需要同时保留。旧更新器完成组件升级并重启后，请再次检查更新以安装 v2。两次更新均需管理员确认。系统 OTA 不替换 FFmpeg，新的完整镜像匹配 9.1-r2。

| 输入 | 工作流 |
| --- | --- |
| ARM64 程序 | [53336801547-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/53336801547) |
| IPA2 内核 | [53009279942-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/53009279942) |
| USB 模块 | [53012342768-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/53012342768) |
| 桌面、镜像和 OTA | [53337794529-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/53337794529) |

[设备验收](bring-up.md#v090-emmc-ota)使用同版本内核。维护者可以在正式发布前，用核对过 Actions 摘要的候选程序和 v2 包验收。专用入口 `test-candidate` 只接受 root 私有目录 `/usr/local/lib/clover/.ota/candidate/` 中的配套程序和包，并要求指定包的 SHA-256、版本更新且内核 ABI 相同。它不出现在普通更新界面中。

### 终端工具的版本与验证

curl、Git 和 OpenSSH 客户端随 apk 安装，实际版本见 `packages.txt`。OpenCode 单独安装到 `/usr/local/bin/opencode`，许可证位于 `/usr/share/licenses/opencode/LICENSE`。更新时核对[官方发布附件](https://github.com/anomalyco/opencode/releases)，在 [fetch-inputs.sh](../scripts/fetch-inputs.sh) 同时更新版本、ARM64 musl 压缩包、解压后程序和对应许可证的 SHA-256。三项校验均通过后才进入镜像组装，摘要写入 `build.txt`。组装阶段检查文件与输入一致，并用镜像内的 musl 加载器解析依赖。

在新镜像上用普通用户运行 `curl --version`、`git --version`、`ssh -V`、`opencode --version`，再到空目录启动 `opencode --standalone`，检查输入提示并退出。不要在发布镜像中登录或保存 API 密钥。

## 安装与验收

根据授权选择 eMMC 或 microSD，使用 eMMC 时无需另备空白卡。两种路径都要核对目标硬件、根分区 UUID、引导镜像与校验清单，保留独立救援卡。

### 保留数据升级和重刷

v0.5.0 的 [clover-data](../ui/src/data.rs) 在离线文件系统之间交接个人数据。现有 eMMC 的 userdata 是单个 ext4，系统与 /home 仍共用空间。逻辑分离不改变 GPT。覆盖 userdata 前必须把私人快照放到独立的受保护 Linux 文件系统上。整盘清空、直接写镜像和丢失快照没有自动恢复保证。

在可信的 ARM64 musl 维护环境使用配套版本的 /usr/local/sbin/clover-data、libgcc 和支持 cp -a 的工具。目标需要带本版构建生成的 /etc/clover-factory.sha256。旧版可以作为来源。不要在正在运行的根目录执行，也不要在 TWRP 中直接运行依赖 musl 的程序。停止所有写入，核对分区、挂载点和容量，旧系统只读挂载，卸载其内部的额外挂载。这里只接受可信、独占、没有其他写入者的离线目录。以下路径均为示例，执行前按本机设备替换。新系统必须是已校验并扩容的独立可写副本，不能与原系统或备份重叠。

- 普通桌面程序热更新保留用户目录和登录会话。完整版本升级若旧、新根目录可同时挂载，使用 `clover-data upgrade /mnt/old /private/unique-snapshot /mnt/new`，一次完成保存、复验和合入。保留原系统，验证后再切换。
- 同一 userdata 保留数据重刷时，在下节第 1 步执行 `clover-data save /mnt/old /private/unique-snapshot` 和 `clover-data verify /private/unique-snapshot`。快照目录须不存在。确认独立根备份、配套 boot 和私人快照均可恢复后，再按下节处理 userdata。第 2 步用 `clover-data restore /private/unique-snapshot /mnt/new` 完成迁回。任一步出错都禁止切换 boot。中断后丢弃未完成的目标副本，重新从原镜像和完好快照开始，或恢复配套根备份与 boot。
- 仅迁移固定用户 user（UID/GID 10000）的完整 /home/user、该用户的 shadow 记录、NetworkManager 连接、蓝牙和 SSH 主机密钥。保留新版服务账户。Firefox 新旧配置目录、扩展、个人词库、用户 SSH 和登录密钥环都随主目录迁移。请用相同或更新的 Firefox 打开。目标中覆盖个人目录的出厂种子文件不另行合并。额外挂载、外置配置和软链接指向的外部内容须单独备份。
- 用 SHA-256 复核文件内容、路径、权限、属主和符号链接。套接字不参与，ACL、扩展属性和硬链接拓扑未验证。摘要检测损坏，不能证明来源。快照不是加密容器，包含登录凭据和密钥环，仅存放到本地受保护的加密介质，绝不作为发布文件。恢复前验证出厂摘要、用户身份和目录，校验错误停止，提交途中遇到普通写入错误时尝试撤回已替换文件。不能替代断电回退备份。
- 第 3 步启动后打开 Firefox，核对个人资料和扩展，复查桌面与词库。按[语音说明](voice.md)解锁独立语音密钥环。仅本次登录的密钥不迁移，需要长期保存时必须在注销前主动选择。

### 直接更新 eMMC

1. 核对启动安全设置和设备身份。备份 boot、TWRP、GPT、校准分区及个人配置。进入维护环境，卸载 userdata 和救援卡，按分区名、硬件标识、容量和 UUID 复核。离线保存旧根分区，按[保留数据升级和重刷](#保留数据升级和重刷)保存并校验回退副本与私人快照。
2. 仅向已确认且未挂载的 userdata 写入根镜像。扩容前完整读回校验，检查文件系统并扩容。迁回原有用户文件、账户凭据、SSH、网络和蓝牙配置，保留新系统的服务账户。再次核实禁止自动刷写 boot 的设置。
3. 用配套引导临时启动并检查桌面、网络、音频与设备驱动。通过后才更新内置 boot，完整读回核对。普通重启后检查根分区、内核模块、boot、TWRP、GPT 和救援卡。回退时将旧根分区与原 boot 配对使用。

### 可选的干净 microSD 验收

- 校验同一份附件中的所有文件。在 macOS 下载目录可运行 `shasum -a 256 -c SHA256SUMS`。容量有限时只在主机保留临时引导所需的小文件，将大文件下载到有空间的测试介质，逐项比对已核实的清单。
- 使用另一张已确认可清空的卡。把解压后的 ext4 镜像写入目标分区，核实卷标与 UUID。现有开发卡保持不动。不要同时挂接相同 UUID 的根分区。
- 镜像保留 TinyDM 本地自动登录，锁定 `user` 的默认密码，禁用 SSH 密码登录。首次启动前在可信环境离线设置用户专属密码和 SSH **公钥**。用户目录内 `.ssh` 为 0700，`authorized_keys` 为 0600。不要上传配置过个人账户的镜像。
- 仅通过解锁后的原厂引导程序临时引导，例如 `fastboot -s SERIAL boot boot.img`。测试 LTE 时使用同批次 `boot-ipa2.img`。不提供自动写入 eMMC 的命令。
- 检查内核、根分区、模块、USB、显示、触控、键盘、Wi-Fi 和 4G。用四个方向检查旋转、锁定和触摸，测试 Firefox、雾凇和键鼠。复核 boot、recovery 散列，确认可以独立恢复和再次冷启动。
- 通用 IPA2 引导不包含设备蓝牙地址。首次测试前查阅[蓝牙启动限制](bring-up.md#optional-ipa2-bluetooth-startup-workaround)。需要专用镜像时用本版 `boot-ipa2.img` 作为 `kernel/bt.py` 输入，在对应设备本地生成；旧版示例中的目录名不适用于新卡。禁止公开该镜像。
- 桌面迭代先校验独立构建的程序与源码树，保留旧程序、用户配置和词库。旧版拨号进程必须先用同一版工具断开。网络切换遵循[本机测试授权](../AGENTS.md#实机与发布边界)。根文件系统镜像用于干净安装，不能直接覆盖日常系统进行增量升级。

## 基带启动记录

RC1 第一次从 TWRP 经 Fastboot 启动时，内核在第 19 秒收到基带运行事件，第 35 秒记录了 `Task starvation: cfcm`，随后出现 IPA 清理超时和两次 `ipa_bam.c` 断言。第二次使用同一个引导文件，接口正常出现。两次都在约第 33 秒加载蓝牙，失败那次在蓝牙初始化前就缺少正常的 Wi-Fi QMI 响应。日志无法单独证明触发条件。

内核中，[基带启动事件](https://github.com/sdm660-mainline/linux/blob/36d4d5d5474c8c87fae54d06e3bfd12f0841d032/drivers/net/ipa/ipa_modem.c)和 [IPA 完成 QMI 握手](https://github.com/sdm660-mainline/linux/blob/36d4d5d5474c8c87fae54d06e3bfd12f0841d032/drivers/net/ipa/ipa_qmi.c)是两个不同阶段。仅有启动事件不能证明数据接口就绪。

`clover-ipa-boot` 仅在 8 英寸 LTE 和 IPA 2.6L 上生效。它在 `rmtfs` 启动前临时阻止 IPA 自动挂起，后台每秒检查一次 `rmnet_ipa0` 和 `wlan0`。连续三次就绪或等待 25 秒后恢复原有的自动省电。已有数据接口或已禁用自动挂起时不改动策略。没有常驻进程，不发起数据连接。RC1 草稿不含该脚本。

在同一张 RC1 卡上单独安装脚本后，两条路径均通过实机测试。下表为开机后的秒数。

| 启动路径 | 暂停自动省电 | 基带运行 | 恢复省电 | SIM 联网 |
| --- | ---: | ---: | ---: | --- |
| TWRP → Fastboot → Linux | 14.55 | 16.36 | 23.58 | 未拨号观察 110 秒无崩溃，再连接 HTTPS 成功 |
| Linux → Fastboot → Linux | 14.93 | 16.74 | 22.96 | 桌面启动期间拨号，HTTPS 成功 |

测试保留了已初始化的文件系统和校准后的时钟。未重刷空白卡，未验证彻底断电后的冷启动。未打补丁时也有成功启动记录，因此暂按启动时序问题的缓解措施处理。

复测时查看 `/run/clover-ipa-boot.log` 和 `/sys/bus/platform/devices/147c0000.ipa/power/control`。确认恢复 `auto`，在未拨号状态下观察至少 100 秒，检查基带是否重启以及接口是否消失。随后在[已授权的开发平板](../AGENTS.md#实机与发布边界)测试实际移动数据。不要仅凭 `remoteproc` 的 `running` 状态判断 4G 可用。

## v0.2.0 构建与维护

桌面构建 52527592017-1 使用 Rust 构建 52527415774-1 和 IPA2 内核 52451445706-1。版本说明和实机验收记录在主分支补充。发布时保留全部 8 个通用附件及其摘要，设备地址仅加入本地的引导文件。

样机从 v0.2.0-rc.1 迁移时，使用原有救援卡临时启动并停止桌面。仅临时转存用户目录、凭据、SSH 身份、蓝牙和网络状态。新系统写入前逐项核对，写入后再次校验。原救援卡保留的是更早的 v0.1.0-rc.2 根分区，不含 v0.2.0-rc.1 的完整副本。切换 boot 前务必确认根分区 UUID 匹配。

安装程序每写 32 MiB 同步一次，直接读回完整镜像核对 SHA-256，确认一致后才扩容和迁回文件。旧文件系统曾有一条待清理的孤立 inode。即使用 ro,noload 挂载，内核也执行了清理。需要严格保持源数据不变时应对离线源设备启用块级只读并验证。校验值发生变化时先停止、核对内核日志和文件系统，再比对迁移条目。

后续日常修改先在分支中测试。更新 Rust 代码需重新构建 UI。制作新镜像时检查 IPA2 产物是否过期。桌面和内核更新均需核对实际生效的 boot-deploy 设置。重启后可在「设置 → 移动数据」手动连接 4G。

两次启动均从内置 userdata 挂载根文件系统。第一次由 Fastboot 临时启动，超过 110 秒后检查桌面、蓝牙、4G 和内核日志，随后更新内置 boot 并逐字节读回。第二次普通重启没有发送引导文件，超过 110 秒后再次核实 boot、TWRP 和系统版本。两轮均通过 clover4g 访问 HTTPS，返回 200。救援卡保持插入且未挂载。仍需验证拔卡冷启动、蓝牙键鼠实际使用、休眠与唤醒。

## v0.3.0 构建与维护

桌面镜像 52583276682-1 使用 Rust 52578883637-1 和 IPA2 52578878304-1。内核构建启用了双扬声器、摄像头总线和双摄选项。八个通用附件在草稿和正式版之间的大小及 SHA-256 完全一致。

样机由 v0.2.0 迁移。TWRP 启动时自动挂载了 userdata 和救援卡。卸载后先设置块设备只读，再复核两块介质的硬件标识、UUID、分区名、原 boot、TWRP 和两端 GPT。救援卡未作为写入目标。备份包括旧根分区的 ext4 元数据和已用块，另存了用户与系统配置。旧根分区副本在 Mac 通过只读文件系统检查，关键文件与迁移归档一致。回退时须把旧根分区与对应的原 boot 成对恢复，不能只换 boot。回退副本包含私人数据，必须留在受保护的本地目录。

只对卸载的 userdata 写入新版，按 32 MiB 分段同步。清缓存后完整读回 3395 MiB 并核对摘要。因恢复环境时间偏早，扩容前文件系统检查修正了时间戳，再扩容并复检。迁回用户文件、登录和网络配置，保留新版的服务账户。旧版试用入口保存在平板的 /var/backups/clover-v020-trial 下，避免覆盖系统程序。重新检查 boot-deploy 的禁止自动写入设置。

先用本机专用引导临时启动，确认桌面、网络、相机和音频后才写入 boot。完整 64 MiB 读回与预期一致。从电源菜单正常重启，未再次发送引导文件。复核内核、挂载源、root UUID、boot、TWRP 和两端 GPT。两轮都在开机 110 秒后通过 SIM 访问 HTTPS。实测及限制见[硬件记录](bring-up.md#v030-internal-boot)。

## v0.3.1 构建与维护

桌面镜像 52708558744-1 使用 Rust 52703359800-1 和 IPA2 52702957089-1。公开仓库中的 v0.3.1 标签是源码快照。旧构建编号仅用于核对原始清单，不能在新仓库中复用。内置验收沿用候选版的八个通用附件，本机蓝牙引导单独保管。

样机从 v0.3.0 迁移。在 TWRP 中卸载旧根分区后，备份 ext4 元数据和已用块，另存用户资料与系统配置。原分区与副本只读检查均报告 15 条孤立 inode 记录。保留原件，在另一份副本上修复并通过只读复检。回退须同时恢复旧根分区和配套 boot，使用前校验本机备份。

写入 userdata 后，在扩容前完整读回并校验 3395 MiB 根镜像。恢复个人资料、账户登录、SSH、蓝牙和网络配置，迁移清单中 5415 个文件摘要均匹配。确认禁止自动刷写 boot 的配置生效。临时引导通过验收后才写入本机专用 boot，完整读回 64 MiB 并逐字节比较。正常重启后重新检查根 UUID、内核和模块、boot、TWRP、两端 GPT 及救援卡状态。详见[实机记录](bring-up.md#v031-internal-boot)。

## 移动数据启动恢复

移动数据恢复需要新版 `clover-lte` 和 [OpenRC 启动入口](../kernel/mobile-start.sh)。新镜像安装在 `/etc/local.d/clover-mobile.start`，旧系统仅替换组件不会安装此文件。启用 local 服务后，首次主动连接或断开时写入 root 专用的 `/var/lib/clover/mobile`，只记录模式和两项连接偏好。保留主目录重刷不迁移该系统状态，重刷后首次连接需重新确认。回退到不记录开关的旧版前先关闭移动数据，避免再次升级时沿用过期状态。

使用自动解锁的语音服务需要新版 UI 和迁移工具。回退到旧 UI 前，先在新版切回手动解锁并保存。完整快照包含自动解锁材料，按[语音说明](voice.md)保护。

## v0.8.1 构建与安装

[v0.8.1 正式版](https://github.com/GaryChangCN/clover-nura-pc/releases/tag/v0.8.1) 修复 OTG 自动检测和带电扩展坞识别。v0.8.0 原版 IPA2 用户只需按 [USB 补丁安装与回退指南](usb-upgrade.md) 更新驱动和启动入口。已安装这两项修复的设备可跳过。设置中的在线组件更新独立进行。

[ARM64 组件](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52949852050)通过 54 项自动检查，另有 5 项跳过。[镜像工作流](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52950292750)使用提交 `0b2a2ca`。版本标签另含安装说明和官网更新。下表记录本次构建输入，Actions 产物过期后请按[构建顺序](#一个版本的构建顺序)重新生成配套产物，勿将本版 USB 补丁用于重建后的不同内核。

| 工作流输入 | 本次使用的产物 |
| --- | --- |
| `ui_run` | `52949852050-1` |
| `ipa_run` | [52921211891-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52921211891)，沿用 v0.8.0 内核 |
| `usb_tree_run` | [52922331949-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52922331949)，沿用 v0.8.0 设备树 |
| `usb_port_run` | [52947296184-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52947296184)，修订版 `clover-pd.ko` |

完整镜像保存在桌面工作流的 `cloverlte-desktop` 产物中。`cloverlte-components` 只包含组件包和构建清单。公开附件另含 USB 补丁、对应源码和许可信息。校验时可仅筛选已下载文件对应的条目。

[样机记录](bring-up.md#dual-role-dock-regression)来自在 v0.8.0 系统上部署启动入口和修订模块的分步验证。未对新组装的完整镜像另行刷机验收。

## v0.8.0 构建与安装

[ARM64 组件 52933406031](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52933406031) 通过 54 项测试，另有 5 项需要单独环境，未运行。[桌面镜像 52934077834](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52934077834) 使用提交 `a73e6d9`，检查发行版和 IPA2 两套引导与同一份 ext4 根文件系统。版本标签另含验收记录和实机截图，构建输入相同。

| 工作流输入 | 本次使用的产物 |
| --- | --- |
| `ui_run` | `52933406031-1`，七程序组件包为 8,226,024 字节 |
| `ipa_run` | [52921211891-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52921211891)，启用双摄、扬声器和 USB |
| `usb_tree_run` | [52922331949-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52922331949)，补齐 USB 设备树 |
| `usb_port_run` | [52930407327-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52930407327)，仅安装可选的 `clover-pd.ko` |

上表所列的旧版 USB 驱动仅适用于复现原版镜像。当前分支请用 [52947296184-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52947296184) 或基于相同驱动源码和对应内核 ABI 的新构建。

v0.7.0 可直接在线更新组件。移动数据开机恢复另需[启动服务](#移动数据启动恢复)。USB 驱动仅随配套 IPA2 镜像提供，默认不加载。[实机验收](bring-up.md#v080-emmc-upgrade)采用保留原有根分区的原地升级，复用同一批内核、设备树、驱动和组件。未将新镜像的整份 ext4 写入样机。

## v0.7.0 构建与安装

[正式版 v0.7.0](https://github.com/GaryChangCN/clover-nura-pc/releases/tag/v0.7.0) 对应提交 `de1025c`。[ARM64 组件 52913814631](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52913814631) 通过 51 项常规测试，跳过 5 项需单独环境的测试。[桌面镜像 52914134340](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52914134340) 复用 IPA2 52770341771-1，在 Actions 验证两套引导与 ext4 的 UUID 和文件完整性。公开的七个附件均已核对 GitHub SHA-256。组件包大小为 8,160,488 字节。

v0.6.1 出厂软件包清单和 IPA2 配置与本版相同。组件更新可直接从开始菜单使用短信和移动热点。组件包不安装独立的 `clover-sms` 命令、桌面启动文件或 labwc 菜单项，这些文件随新镜像安装。原地升级保留主目录与基础系统。[平板升级记录](bring-up.md#v070-component-update)

## v0.6.1 构建与安装

[正式版 v0.6.1](https://github.com/GaryChangCN/clover-nura-pc/releases/tag/v0.6.1) 对应提交 `3a3fb52`。[桌面镜像 52889820305](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52889820305) 校验了[组件 52889460543](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52889460543) 的源码树与锁文件，复用 IPA2 52770341771-1。两种引导和 ext4 在 Actions 通过检查。公开附件含七程序组件包、第三方许可说明、四份构建清单和 SHA256SUMS，不包含设备固件。

出厂镜像的 htop 为 3.5.3-r0，OpenSSH 服务随系统启动。已部署 v0.6.0 开发版的平板能直接检查到 v0.6.1，组件更新不会改动既有 SSH 配置，也不调用 apk。独立安装 htop 前须核实[启动安全](#启动安全)。[实机记录](bring-up.md#v061-component-update)

## v0.5.0 构建与安装

[源码 3d01e94](https://github.com/GaryChangCN/clover-nura-pc/commit/3d01e94909c6ada5d0aaef92da0c5a6e2044ab96) 对应 [桌面组件 52793584634](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52793584634) 和 [完整镜像 52794716251](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52794716251)。沿用 IPA2 构建 52770341771 的第 1 次运行。Actions 附件有保留期限。

校验了附件摘要、SHA256SUMS 和解压后的 ext4 文件系统。镜像包含出厂摘要，禁止自动刷写内核。样机通过增量安装更新 `clover-ui` 和 `clover-data`，两者与完整镜像中的文件逐字节一致。此次没有重写 userdata 或 boot。保留数据重刷在[隔离副本上测试](bring-up.md#v050-internal-update)。

## v0.4.0 构建与维护

[镜像 52774441067-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52774441067) 使用 [Rust 52771083974-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52771083974) 和 [IPA2 52770341771-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52770341771)。构建提交为 8595775，正式标签只额外修改了文档和开发约定。候选草稿的八份附件均与 Actions 下载文件的 SHA-256 匹配。公开版提供源码和五份构建与校验文件。设备固件的再分发条件尚未确认。

内置安装从 v0.3.1 迁移。旧系统和离线根分区备份均通过只读检查，保留配套 boot、校准数据和个人资料。TWRP 自动挂载的 userdata 和救援卡先卸载，救援卡设为只读。首次使用 TWRP 自带的 dd 通过管道写入时出现读取错误，完整读回摘要不一致。经临时文件验证后改用 BusyBox dd 和 iflag=fullblock 重新写入。清缓存后完整读回 3395 MiB 与原镜像一致，随后才扩容。迁回的 5531 个文件校验通过。保留新版服务账户，确认禁止自动刷写 boot 的配置生效。

临时启动实测后写入本机专用 boot 并读回完整 64 MiB。普通重启后再次核对 boot、TWRP、GPT、存储身份和内核模块。回退时将旧根分区和旧 boot 配套使用。详见[实测与已知限制](bring-up.md#v040-internal-boot)。

## 组件来源与许可

仓库根目录的 [MIT 许可证](../LICENSE) 适用于未另行标注的原创部分。构建镜像时还会引入上游组件。分发前请按所用版本核对各组件的许可及源码要求。

- 设备支持基于 [Nura 设备包](https://gitlab.nura.eco/nura/pmaports/-/tree/main/device/testing/device-xiaomi-clover) 和 [SDM660 社区内核](https://github.com/sdm660-mainline/linux)，构建使用 [pmbootstrap](https://docs.nura.eco/pmbootstrap/main/)。[相机驱动](../kernel/camera/README.md) 和设备树片段保留各文件的 GPL 声明。
- [Alacritty 补丁](../ui/alacritty.patch) 和 [FFmpeg 补丁](../scripts/ffmpeg-venus.patch) 涉及上游代码，保留原项目的许可要求。设备固件不在本项目 MIT 授权范围内。
- [雾凇拼音](https://github.com/iDvel/rime-ice/tree/1b6b7d8f02889df9a7fb17e6597bcb4b3835c8f9) 按 GPL-3.0 提供。镜像保留词库来源和许可证。[Noto Sans SC](https://github.com/google/fonts/tree/a85815a42757630ce188fdad368c2dfc444d4773/ofl/notosanssc) 使用 SIL OFL，随镜像安装许可文本。

## v0.8.3 构建与安装

[正式版](https://github.com/GaryChangCN/clover-nura-pc/releases/tag/v0.8.3) · [镜像工作流](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/53136539748) · [样机升级与唤醒复测](bring-up.md#v083-on-internal-storage)

本版配套 IPA2 内核按芯片校准值控制大小核频率和电压，启用 CPU 温控，并在音频 DSP 暂时拒绝主时钟请求时有限重试。[调频实测](bring-up.md#sdm660-cpu-frequency-scaling)记录了测量方法、温度和唤醒结果。

| 工作流输入 | 本版构建 | 复现选项 |
| --- | --- | --- |
| `ui_run` | [53136208706-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/53136208706) | 默认功能 |
| `ipa_run` | [53009279942-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/53009279942) | 开启 `test_cpufreq`、`test_usb`、`test_speakers`、`test_camera_bus`、`test_camera_sensors`，关闭 `test_voice` 和 `trees_only` |
| `usb_port_run` | [53012342768-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/53012342768) | `usb_abi_run` 指向上行内核，桌面工作流的 `usb_tree_run` 留空 |

产物过期后按上表重新构建并填写新的运行编号。公开附件中的 `build.txt` 记录镜像源码提交和各项输入摘要。完整系统请按[安装与验收](#安装与验收)使用同批次镜像。

「设置 → 关于与更新」安装七个桌面组件。要获得内核调频、音频时钟修复和桌面会话恢复，还需要相应内核、设备树、模块、`clover-session` 及会话启动文件。维护包中的 `boot-ipa2.img` 指向新镜像的根分区，**不能直接写入现有系统**。桌面组件回退只切换程序目录，内核和会话文件需要各自的备份。

## v0.8.2 构建与安装

新版改善 Wi-Fi 和 4G 恢复，修复 IPA 退出时的重复释放。设置中的桌面更新只安装七个用户空间程序。要使用内核修复和[待机保护](stability.md)，需同时使用本版 IPA2 内核、匹配的模块与设备树、独立启动程序和 OpenRC 入口。

[镜像工作流](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52992771051)使用提交 `0c9e73a`。重新构建时按[构建顺序](#一个版本的构建顺序)生成新编号，使用下表的选项。

| 工作流输入 | 构建记录 | 选项 |
| --- | --- | --- |
| `ui_run` | [52991271182-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52991271182) | 默认功能，57 项通过、5 项跳过 |
| `ipa_run` | [52990724862-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52990724862) | 开启 `test_usb`、`test_speakers`、`test_camera_bus` 和 `test_camera_sensors`，关闭 `test_voice` |
| `usb_port_run` | [52992552466-1](https://github.com/GaryChangCN/clover-nura-pc/actions/runs/52992552466) | `usb_abi_run` 指向上行内核，桌面工作流的 `usb_tree_run` 留空 |

完整镜像在 `cloverlte-desktop` 中。公开附件只含组件、清单、内核配置和许可信息。`cloverlte-maintenance` 供本地维护使用，包含与完整镜像相同的 IPA2 引导镜像、独立的 `clover-stability` 和校验值。它不包含模块，不能单独安装。**请勿将其中的 boot 直接写入已有系统**，它引用新镜像的根分区 UUID。首次安装请按[安装与验收](#安装与验收)操作，换用完整系统前先阅读[保留数据升级和重刷](#保留数据升级和重刷)。旧版 USB 补丁仅适配对应的旧内核。

[样机升级记录](bring-up.md#v082-on-internal-storage)　平板直连 GitHub 下载超时，改用 USB 传入正式组件，在平板重打包后与公开附件逐字节比对，再切换组件目录。配套内核先临时引导，随后更新内置 boot 并读回。普通重启和浅睡眠唤醒后的联网检查均通过。此次保留原根文件系统，未验证完整镜像全新安装。

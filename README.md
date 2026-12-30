# Clover Nura PC · 小米平板 4 LTE 的 Linux 桌面

把 **8 英寸小米平板 4 LTE** 用作一台能触控、能接键鼠的轻量电脑。系统基于 postmarketOS / Nura，使用社区 Linux 内核、Wayland 和为这块屏幕改写的桌面组件。

[项目官网](https://garychang.cn/clover-nura-pc/) · [实机记录](docs/bring-up.md) · [版本变更](CHANGELOG.md) · [手动构建](https://github.com/GaryChangCN/clover-nura-pc/actions/workflows/build.yml) · [版本发布](https://github.com/GaryChangCN/clover-nura-pc/releases) · [开发约定](AGENTS.md)

![小米平板 4 LTE 上的开始菜单、任务栏和输入浮标](docs/images/menu-050.png)

*上图和本文的界面截图均来自 v0.5.0 开发版实机，横屏 150% 缩放。*

## v0.5.0 · 任务栏、虚拟鼠标和个人数据

8 英寸 LTE 样机已通过 [v0.5.0 增量安装与重启验证](docs/bring-up.md#v050-internal-update)。[完整镜像构建记录](docs/release.md#v050-构建与安装)包含构建来源和校验范围。

点居中的「开始」打开应用搜索。点右侧网络与电量可直接调亮度、音量和静音。左侧的输入浮标可以拖动，点键盘打开或收起屏幕键盘。按 Super + I 打开设置，在「键盘与语音」选择是否显示麦克风。

![设置窗口和可拖动输入浮标](docs/images/settings-050.png)

**小按钮点不准时**，点任务栏中英文左边的鼠标图标。图标变蓝后，整个工作区都可以当触摸板。慢移微调，快滑跨屏，松手后指针留在原处。键盘、输入浮标和任务栏仍可直接触摸。

| 手势 | 操作 |
| --- | --- |
| 单指轻点、连续点两次 | 左键、双击 |
| 点两次，第二次按住移动 | 拖拽，松手释放 |
| 双指轻点、上下滑动 | 右键、滚动 |
| 三指同时触摸、再次点蓝色鼠标按钮 | 退出，恢复直接触摸 |

息屏、旋转或改变缩放后会退出虚拟鼠标。也可运行 `clover-dock touch`。详见[实机手势测试](docs/bring-up.md#touchpad-and-taskbar)。

**保留个人数据**。桌面组件更新沿用原主目录。完整升级或保留数据重刷使用 [clover-data](docs/release.md#保留数据升级和重刷)，将 Firefox、输入法、个人文件和用户身份单独保存、校验和迁回。要保留语音密钥，注销前在[语音设置](docs/voice.md)中主动选择长期保存，自动登录后解锁一次。

> [!WARNING]
> 仅适用于 **8 英寸 LTE 版**。Wi-Fi 版和 10 英寸 Plus 的设备树不同。样机已通过 [v0.4.0](docs/bring-up.md#v040-internal-boot) 临时引导和 eMMC 普通重启验证。microSD 上保留 v0.1.0-rc.1 救援系统和旧版根分区备份，内置 recovery 保留 TWRP。[早期内置安装记录](docs/release.md#rc2-内置安装记录)只适用于该样机。建议先用 microSD 临时引导，覆盖 userdata 会删除 Android 的应用和用户数据。
>
> **旧卡上的普通软件包更新也可能改写内置 boot。** 样机曾在安装传感器服务时由 apk 触发 mkinitfs 和 boot-deploy，写入了 eMMC。仓库为新镜像添加了禁止自动刷写的覆盖项。旧卡不会自动获得这项保护。[先检查启动安全](docs/release.md#启动安全)。

## v0.4.0 · 电源、语音输入和终端

[v0.4.0](https://github.com/GaryChangCN/clover-nura-pc/releases/tag/v0.4.0) 优化了开机时的显示设备交接和蓝牙初始化，修复了 Alacritty 在 OpenCode 持续输出时的画面回跳。终端继续使用 Adreno GPU。[对照测试和功耗记录](docs/bring-up.md#alacritty-wayland-presentation)

在「设置 → 显示与外观」里可以关闭默认开启的「空闲时调暗」。电池供电时，默认空闲 1 分钟调暗、3 分钟息屏。选择「永不」会同时停用这两项。手动睡眠位于快捷面板或「全部应用」右上角的「电源」。睡眠暂停应用，网络可能断开，不会锁屏。当前内核仅提供浅休眠，定时唤醒已经实测，实体键唤醒仍待验证。详见[开发版实测](docs/bring-up.md#v040-power-and-startup)。

[语音输入](docs/voice.md)默认关闭。在新版「设置 → 键盘与语音」开启「语音输入」后，拖动麦克风即可调整位置，也可以离线使用方向键、退格、向前删除和回车。语音识别需选择讯飞、Azure Speech 或 OpenAI 并填写自己的密钥。点停止或录满 30 秒会把录音上传给所选服务，可能产生费用。

## v0.3.1 · 蓝牙开关与 Firefox 硬解

本版 [IPA2 内核](kernel/)修复了关闭蓝牙后无法重新开启的问题，保留内置双扬声器和前后摄像头支持。通过桌面入口启动 Firefox，H.264 视频可用高通 Venus 硬件解码。详见[迁移及验收](docs/release.md#v031-构建与维护)。

[独立 UI 工作流](.github/workflows/ui.yml) 在 GitHub 的 ARM64 机器上使用 Alpine musl 和 Cargo.lock 编译与测试。Dock 和屏幕键盘共用一个进程，设置和触控检测在打开时启动。窗口切换使用 Wayland foreign-toplevel，普通按键由 virtual-keyboard 发送。共用的 [GTK4 样式](ui/src/style.css) 不依赖实时模糊或动画。

主分支的同一工作流还独立编译旋转、壁纸、4G 和蓝牙启动辅助程序。它们不链接 GTK。[镜像工作流](.github/workflows/build.yml) 只安装验证通过的产物。将 UI 运行号和尝试次数填入 `ui_run`，LTE 内核运行号填入 `ipa_run`。两个输入都使用 `RUN_ID-ATTEMPT` 格式。版本、校验、蓝牙个性化与回退见[构建说明](docs/release.md)。旧截图只代表标注的开发版本。

## 获取源码

安装 Git 和 Rust 工具链后，签出主分支并检查格式和启动策略。

```sh
git clone https://github.com/GaryChangCN/clover-nura-pc.git
cd clover-nura-pc
git status -sb
cargo fmt --manifest-path ui/Cargo.toml -- --check
sh scripts/test-ipa-boot.sh
```

- **桌面与系统**　先读 [AGENTS.md](AGENTS.md)。Rust 桌面和后台程序在 [ui/src](ui/src)，会话、字体与启动入口在 [desktop](desktop)，镜像集成在 [scripts](scripts)，LTE 和蓝牙适配在 [kernel](kernel)。主分支包含最新验收说明。
- **连接样机**　通过 USB 连接。新电脑可生成独立 SSH 密钥，将公钥加入平板用户的 `~/.ssh/authorized_keys`。首次连接前在平板本地核对主机公钥指纹。项目不存储登录凭据。
- **构建与安装**　日常 UI 迭代可单独测试。正式构建走 [GitHub Actions](.github/workflows)，普通 push 不触发系统和桌面构建。官网由 GitHub Pages 从 main 分支的 `docs/` 目录自动发布。刷机前先看[启动保护和验收](docs/release.md)。救援卡和对应的本机引导文件应成套保管，不能直接使用另一台设备的蓝牙镜像。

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

**boot 决定加载哪个内核，根分区决定系统和应用主要从哪里读写。** 把 boot 写到内置存储，应用仍会从它指定的根分区加载。样机只读测试中，eMMC 顺序读取为 204.0 MiB/s，测试卡为 69.9 MiB/s。4 KiB 随机读分别为 1,762 和 887 次/秒。[测试方法与限制](docs/bring-up.md#resource-use-on-one-4-gb-tablet)

## 为小屏幕做的改变

![任务栏上的蓝色鼠标按钮表示虚拟鼠标已启用](docs/images/mouse-050.png)

- **[任务栏](ui/src/dock.rs)** 把启动和窗口切换合在一起。点一次切回，再点最小化。多个窗口可按标题选择或另开窗口。开始菜单提供搜索、已固定、全部应用和本次会话最近使用的应用。托盘提供中英切换、快捷设置和日历。
- **[电源](ui/src/power.rs)** 点「开始」或网络和电量区域，再点底部「电源」。保存文件后选择关机、重启、重启到 Recovery 或重启到 Fastboot，再次确认。后两项需要管理员验证。短按实体电源键仍用于息屏和亮屏。临时引导的内核只在本次启动有效。
- **[任务栏与壁纸](ui/src/desktop.rs)** 选择左侧、底部或右侧，大小有三档。常显时点末端箭头收起，从居中短条向屏内滑动即可恢复常显。自动隐藏时也可将鼠标停在短条上，Dock 浮在当前窗口上方。壁纸支持 Bing 每日图片和本地 JPEG、PNG。系统保留一份自选图片的副本。
- **[设置](ui/src/settings.rs)** 用 Rust + GTK4 做触控界面，通过 elogind 调亮度，BlueZ 搜索和配对，libnm 管理 Wi-Fi。外观、文件关联和区域格式复用现有 LXQt 工具。单实例工具再次打开时，优先将原窗口带回前台。
- **[触摸与显示](desktop/rc.xml)** 把 8 英寸版 FT5X06 直接映射到 DSI-1，由 labwc 同步旋转。保留单位校准矩阵，避免二次旋转。[自动旋转](ui/src/rotate.rs)使用加速度计，手动选择方向后锁定。
- **[输入](ui/src/keyboard.rs)** 点可拖动输入浮标的键盘按钮，或按 Super+K。在「设置 → 键盘与语音」管理浮标、麦克风和识别服务。点键盘左下角的「中」或「英」切换输入法，点右上角「收起」隐藏键盘。倒 T 形方向键支持长按。触控键盘通过 Wayland 发键，不抢焦点，收起后立即断开连接。Fcitx5 和雾凇在候选窗中显示拼音，确认选词后才将中文写入网页。默认使用 Noto Sans SC，可按需启动 XWayland。
- **[图形](scripts/firefox.sh)** 通过 Mesa Freedreno 驱动 Adreno 512。Firefox 原生运行在 Wayland 上，保留 GPU 渲染，并用 `noblit` 规避刷新黑块。labwc 保留局部重绘，使用[隐式同步](docs/bring-up.md#search-suggestions-alternating-between-frames)缓解搜索建议闪动。
- **[蜂窝与蓝牙](kernel/)** IPA2 内核提供移动数据通道。LTE 工具检查 SIM、注册和非漫游状态，读取运营商 APN，建立 QMAP 数据链路。蓝牙测试配置延后 WCN3990 初始化，避免重复上电。设备地址只在本机生成。

<details>
<summary>快捷设置实机截图与常用快捷键</summary>

![任务栏快捷设置、亮度和音量](docs/images/quick-050.png)

| 快捷键 | 功能 | 快捷键 | 功能 |
| --- | --- | --- | --- |
| Super + I | 设置 | Super + B | 蓝牙 |
| Super + K | 屏幕键盘 | Ctrl + Space | 中英切换 |
| Super + N | Wi-Fi | Super + R | 轮换并锁定方向 |
| Super + E | 文件管理器 | Super + W | Firefox |
| Super + Enter | Alacritty | Super + Shift + Enter | Foot |

</details>

## 终端开发工具

开发版的 Dock、Super + Enter 和 OpenCode 都使用 [Clover 修正版 Alacritty](docs/bring-up.md#alacritty-wayland-presentation)。终端保留 GPU 渲染，提交完整窗口画面，解决流式输出时局部反复回跳的问题。直接在新终端输入 `opencode` 也使用该修正。按 Super + Shift + Enter 或从菜单打开备用终端 Foot。两者均使用 [12 pt JetBrains Mono](desktop/alacritty.toml)，中文用 Noto Sans Mono CJK SC，命令行图标用 Symbols Nerd Font Mono。桌面普通文字仍使用 Noto Sans SC。个人设置分别放在 `~/.config/alacritty/alacritty.toml` 和 `~/.config/foot/foot.ini`。

| 快捷键 | 操作 |
| --- | --- |
| Ctrl + 加号 / 减号 / 0 | 放大、缩小、还原字号 |
| Ctrl + Shift + C / V | 复制、粘贴 |
| Ctrl + Shift + F | 在 Alacritty 搜索历史输出 |
| Super + Enter | 新开 Alacritty 窗口 |

v0.2.0 默认包含 curl、Git、OpenSSH 客户端（含 scp 和 sftp）及 [OpenCode TUI 2.7.0](https://github.com/anomalyco/opencode/releases/tag/v2.7.0)。按 Super + Enter 打开终端，进入项目目录运行 `opencode --standalone`。使用独立会话可以避免退出后留下共享服务。运行 `opencode models --standalone` 查看当前可用模型。镜像不带模型密钥或个人账号。

OpenCode 的 ARM64 musl 可执行文件约 251 MiB，启动无需另外安装 Node.js。具体项目、插件和语言服务器可能需要自己的运行环境。版本与校验规则见[构建说明](docs/release.md)。

## 哪些功能已经验证

早期的[平板控制实测](docs/bring-up.md#tablet-controls)使用 v0.2.0 样机热更新。下表包含 v0.3.0 和 [v0.3.1 内置安装](docs/bring-up.md#v031-internal-boot)后的复测结果。

| 项目 | 8 英寸 LTE 开发机实测 | 还要验证 |
| --- | --- | --- |
| 显示与触控 | 横屏铺满，三点触控、Dock、日历可操作 | 新镜像冷启动、四向旋转及方向锁定 |
| Firefox | v0.3.1 重启后实测 Venus 硬解本地 720p、1080p H.264 | [视频实测](docs/bring-up.md#firefox-venus-h264)、其他编码及长时间在线播放 |
| 中文输入 | 雾凇候选词可点击上屏，触控键盘可切换中英 | 组合键、字体与密码框 |
| Wi-Fi | 开关、扫描、连接已保存的网络、HTTPS 访问和断开均已实测 | 重启后自动重连和与 4G 切换 |
| 4G LTE | v0.3.0 两次启动均通过 SIM 访问 HTTPS。早期 RC1 曾丢失数据接口，见[基带启动记录](docs/release.md#基带启动记录) | 多次冷启动、流量统计、计费提示与路由优先级 |
| 蓝牙 | v0.3.1 配套 IPA2 内核已实测关闭、开启和搜索。原版 v0.3.0 关掉后请重启平板恢复 | [蓝牙开关实测](docs/bring-up.md#wcn3990-power-cycle)，实体键鼠配对与重连未测 |
| 电源 | 可读电量与充电状态。实测模拟电源键、空闲息屏、电源菜单重启，开发版通过电池调暗与浅休眠定时唤醒测试 | 菜单实际关机及特殊重启、实体按键唤醒、长时待机 |
| 声音 | 临时引导后用户确认内置扬声器出声，内置启动后复核播放格式和麦克风电平 | 左右分离、耳机插拔、语音质量 |
| 相机 | 前后镜头实拍、切换和 960 × 720 PNG 保存通过。息屏后停止取景。可用 Ctrl+Tab 切换镜头、Ctrl+S 拍照 | 画质、方向、持续使用和冷启动 |

## 选择镜像

公开版 v0.4.0 提供源码和构建清单。完整镜像含第三方设备固件，公开附件不含可刷写镜像。下表列出通过 Actions 自行构建的文件。两个启动镜像共用一份根文件系统。先读[构建与验证说明](docs/release.md)，下载同一批次的文件并核对该批次的 `SHA256SUMS`。

| 文件 | 用途 |
| --- | --- |
| `rootfs.ext4.zst` | 解压后是单个 ext4 分区镜像，不能当作带分区表的整卡镜像 |
| `boot.img` | 发行版内核，用于基础桌面和对照测试 |
| `boot-ipa2.img` | 可选 LTE 测试内核。模块已经装进同一份根文件系统 |
| `build.txt`、`packages.txt` | 源码提交、构建编号、软件包版本和输入校验信息 |
| `ipa2.config`、`ipa2.release` | 使用 IPA2 时的内核配置和模块版本 |

**不要混用不同批次的 boot 和根分区。** 通用镜像不含个人 SSH 密钥、可复用登录密码、SIM 信息或蓝牙地址。带有设备地址的蓝牙测试镜像必须单独生成，不能上传。

## 上游与参考

[postmarketOS / Nura 设备包](https://gitlab.nura.eco/nura/pmaports/-/tree/main/device/testing/device-xiaomi-clover) · [SDM660 社区内核](https://github.com/sdm660-mainline/linux) · [pmbootstrap](https://docs.nura.eco/pmbootstrap/main/) · [labwc](https://github.com/labwc/labwc) · [LXQt](https://github.com/lxqt)

感谢 [Mi Pad 4 Plus 桌面项目](https://github.com/zhoulei135770/xiaomipad4plus_postmarketos_Desktop_linux) 提供的旋转、触摸与面板经验。8 英寸 LTE 版使用独立的面板、触摸和设备树配置。

[雾凇拼音](https://github.com/iDvel/rime-ice/tree/1b6b7d8f02889df9a7fb17e6597bcb4b3835c8f9) 按 GPL-3.0 提供。镜像保留词库来源和许可证。[Noto Sans SC](https://github.com/google/fonts/tree/a85815a42757630ce188fdad368c2dfc444d4773/ofl/notosanssc) 使用 SIL OFL，随镜像安装许可文本。

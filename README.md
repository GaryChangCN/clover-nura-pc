# Clover Nura PC

为 **小米平板 4（8 英寸 LTE 版，代号 `clover`）** 打造的原生 Linux 桌面。用触屏浏览网页、输入中文、拍照，接上键鼠后也能在终端里开发。

[项目官网](https://garychang.cn/clover-nura-pc/) · [使用指南](docs/usage.md) · [构建与安装](docs/release.md) · [更新日志](CHANGELOG.md) · [反馈问题](https://github.com/GaryChangCN/clover-nura-pc/issues)

![小米平板 4 LTE 实机上的开始菜单、任务栏和左侧操控中心](docs/images/menu-080.png)

[v0.8.3 正式版](https://github.com/GaryChangCN/clover-nura-pc/releases/tag/v0.8.3) · v0.8.0 横屏实机截图 · [系统设置](docs/images/settings-080.png) · [快捷设置](docs/images/quick-080.png)

## 桌面体验

- **触控与键鼠**　从居中的开始菜单搜索应用。点任务栏左端的鼠标图标，整块屏幕就能当触摸板，三指触摸即可退出。
- **中文输入**　屏幕键盘可在[全键盘和九宫格拼音](docs/usage.md#键盘与语音)之间切换。启用[语音输入](docs/voice.md)后，麦克风和键盘并排显示在左侧操控中心。收起任务栏时，操控中心会变成可拖动的浮标。
- **移动网络**　用 [2.4 GHz 热点](docs/usage.md#移动热点)分享 4G，在独立的[短信应用](docs/usage.md#短信)里收发中文短信。短信依赖运营商 IMS 服务，暂不支持接打电话。
- **浏览与开发**　Firefox 使用 GPU 渲染，已实测[本地 720p 和 1080p H.264 硬解](docs/bring-up.md#firefox-venus-h264)。默认终端为 Foot，另有 Alacritty、Git、htop、[OpenSSH](docs/usage.md#远程登录) 和 OpenCode 命令行。
- **个人数据迁移**　日常桌面更新沿用原主目录。重刷前可用 [clover-data](docs/release.md#保留数据升级和重刷) 离线备份文件、Firefox 配置和密钥环，校验后迁回新系统。

[常用快捷键](docs/usage.md#快捷键) · [硬件支持范围](docs/usage.md#硬件支持范围) · [实机测试记录](docs/bring-up.md) · [开发路线图](docs/roadmap.md)

## 开始使用

> [!WARNING]
> 仅适用于 **8 英寸 LTE 版**，不支持 Wi-Fi 版或 10 英寸 Plus 版。覆盖 `userdata` 会清除原有数据。从 microSD 启动时，系统更新也可能写入内置 `boot`。

**首次登录与管理员账号**　桌面自动登录 `user`。原始镜像锁定了 `user` 和 `root` 的密码，**没有通用默认密码**。全新安装请先[设置自己的密码](docs/release.md#首次登录与管理员权限)，之后用 `sudo` 并输入 `user` 的密码。保留数据升级沿用原账号密码。

1. **准备备份。** 先阅读[启动安全](docs/release.md#启动安全)，备份个人数据、原机引导和恢复分区，确认能够回退。
2. **构建镜像。** [公开版本](https://github.com/GaryChangCN/clover-nura-pc/releases)提供源码、Clover 组件更新包、构建清单和校验文件。完整镜像包含第三方固件，需按[构建指南](docs/release.md#一个版本的构建顺序)自行生成。
3. **先试启动。** 核对同一批次的引导镜像、根文件系统和校验值。建议先用 [microSD 临时引导](docs/release.md#可选的干净-microsd-验收)，确认显示、触控和网络可用后再考虑内置安装。

安装后，可在「设置 → 关于与更新」检查 [Clover 组件更新](docs/usage.md#关于与更新)。v0.8.3 的组件包保留现有内核和启动服务。开发中的 [v0.9.0 系统 OTA](docs/release.md#clover-系统-ota) 将配套内核、驱动和启动服务纳入同一次更新。要恢复上次的 4G 开关状态，请确认已安装 [OpenRC 启动入口](docs/release.md#移动数据启动恢复)。

[USB OTG 和 Hub](kernel/usb/README.md) 在 v0.8.1 配套 IPA2 镜像上自动识别插拔。使用 v0.8.0 原版 IPA2 镜像时，请另装 [USB 补丁](docs/usb-upgrade.md)，无需重刷。已实测带电扩展坞接鼠标，实体键盘和边用边充的电池净充入仍待验证。

当前内核支持浅睡眠。样机可短按电源键唤醒，登录和唤醒后会尝试重连允许自动连接的 Wi-Fi。v0.8.3 配套 IPA2 镜像支持[大小核动态调频与温控](docs/bring-up.md#sdm660-cpu-frequency-scaling)，保留[待机稳定性保护](docs/stability.md)。这些功能需要配套内核和启动文件。

## 参与开发

系统基于 postmarketOS / Nura，使用 Wayland 和 labwc。桌面组件采用 Rust 和 GTK4，后台工具独立编译。源码按职责分在 [桌面与工具](ui/src/)、[会话配置](desktop/)、[硬件适配](kernel/) 和 [镜像构建](scripts/)。

安装 Git、Rust 和 rustfmt 后，可在本地运行两项基础检查，无需连接平板。

```sh
git clone https://github.com/GaryChangCN/clover-nura-pc.git
cd clover-nura-pc
cargo fmt --manifest-path ui/Cargo.toml -- --check
sh scripts/test-ipa-boot.sh
```

提交改动前请阅读[开发约定](AGENTS.md)。欢迎通过 [Issues](https://github.com/GaryChangCN/clover-nura-pc/issues) 报告问题，请附上机型、系统版本、启动方式和复现步骤，并移除日志中的密钥和设备标识。

## 致谢与许可

感谢 [postmarketOS / Nura](https://gitlab.nura.eco/nura/pmaports/-/tree/main/device/testing/device-xiaomi-clover)、[SDM660 社区内核](https://github.com/sdm660-mainline/linux)、[labwc](https://github.com/labwc/labwc)、[LXQt](https://github.com/lxqt) 和 [Mi Pad 4 Plus 桌面项目](https://github.com/zhoulei135770/xiaomipad4plus_postmarketos_Desktop_linux) 提供的基础组件和适配经验。

除另有声明外，本项目原创代码和文档采用 [MIT 许可证](LICENSE)。内核驱动、设备树、上游补丁和第三方组件沿用各自许可。详见[组件来源与许可](docs/release.md#组件来源与许可)。

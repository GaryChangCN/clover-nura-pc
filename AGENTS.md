# 小米平板 4 LTE 开发约定

目标是让 8 英寸 LTE 版小米平板 4（clover，4 GB）兼顾触控和蓝牙键鼠操作。系统为原生 postmarketOS / Nura，使用 OpenRC、apk 和 musl。优先复用支持 aarch64 和 musl 的社区组件。

## 全局约定

- 自研应用、后台服务、命令行和新增构建工具只用 Rust。GUI 使用 **Rust + GTK4**，统一采用轻量的 **Windows 11 Fluent Design**。后台程序独立编译，不链接 GTK。
- Shell 只用于会话、环境和系统集成。现有镜像校验、词库和引导工具沿用原工具链，不用 Python 或 Shell 新写应用逻辑。保留发行版依赖。
- 桌面使用 **Wayland + labwc + 精选 LXQt 组件，XWayland 按需启动**。适配 150% 缩放和横竖屏，避免常驻轮询与重复进程。
- 日常开发可以在 Mac 编译和测试 Rust 程序，临时产物用完清理。正式出镜像时，配套 Rust 程序和系统镜像都在 GitHub Actions 构建。只按用户明确要求触发工作流、构建内核或刷机。

## 按任务读取

只读本次改动涉及的条目。跨目录任务合并对应规则。目录内的 AGENTS.md 补充全局约定。

| 任务或路径 | 开工前阅读 |
| --- | --- |
| `ui/` 中的界面、新应用、设计或交互 | [Fluent 界面和组件规范](docs/ui.md) |
| `desktop/`、会话、输入法、方向、显示或桌面服务 | [桌面集成](desktop/AGENTS.md) |
| `kernel/`、IPA2、4G、蓝牙或设备树 | [设备适配](kernel/AGENTS.md) |
| `scripts/`、`.github/workflows/`、打包或发布 | [构建与集成](scripts/AGENTS.md) |
| 实机更新、权限排查、触控和性能验收 | [桌面实测](docs/desktop-checks.md) |
| 包操作、引导、安装和回退 | [启动安全与发布流程](docs/release.md) |

## 实机与发布边界

- **保护内置 boot 和救援卡。** 即使从 microSD 运行，apk、udev 和 mkinitfs 也可能触发写入。操作前按[启动安全](docs/release.md#启动安全)核实备份及实际加载的 `deviceinfo_flash_kernel_on_update=false`。用挂载源、UUID 和分区名确认目标。
- 这台 8 英寸 LTE 开发平板已获蓝牙、Wi‑Fi 和移动数据测试授权。可直接开关蓝牙、搜索附近设备、开关 Wi‑Fi、使用已保存的网络、连接或断开非漫游移动数据、切换上网路径并使用 SIM 流量，无需逐次询问。先记录初始状态，保留 USB 管理连接，测试后恢复原有连接和偏好。授权不含配对，也不延伸到其他设备。
- 未经用户明确授权，不刷写内置分区、不覆盖救援卡、不切换其他无线电、不配对设备。保留 TWRP、引导链、分区表、固件和个人配置。
- 本仓库公开可见。发布镜像和更改仓库可见性分别需要授权。设备专属镜像、备份、口令、密钥、标识符和含个人信息的日志或截图不得提交。
- 验收说明区分自动化、实机观测和用户反馈。版本进度写入 [CHANGELOG](CHANGELOG.md)，硬件实验写入[实机记录](docs/bring-up.md)。开发约定只保留可复用的规则。

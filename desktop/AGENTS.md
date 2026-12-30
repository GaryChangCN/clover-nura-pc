# 桌面集成

适用于会话配置、输入、显示及相关 Rust 服务。界面交互见[组件规范](../docs/ui.md)，实机操作见[桌面实测](../docs/desktop-checks.md)。

## 会话和启动入口

- TinyDM 通过 `dbus-run-session -- labwc` 启动会话。[autostart](autostart) 管理桌面常驻进程，[rc.xml](rc.xml) 管理快捷键和触摸，[menu.xml](menu.xml) 管理菜单。避免依赖完整 LXQt 会话、Openbox、Xorg 或 systemd 用户服务。
- TinyDM 的 PATH 可能不完整。自研入口使用 `/usr/local/bin/` 或 `/usr/local/sbin/` 下的绝对路径。热更新后由本机活动会话启动 Dock 和设置，保留 polkit 权限边界。
- 保持单一 Dock 和托盘宿主。权限提示用 lxqt-policykit-agent，文件管理用 PCManFM-Qt。检查用户的 labwc 和 LXQt 覆盖配置，保留个人修改。
- Qt 使用 Wayland 平台插件，GTK 使用原生 Wayland。保留 Firefox 启动器的 Freedreno `noblit` 规避措施。显示、截图、剪贴板分别使用 wlr-randr、grim 和 wl-clipboard。

## 输入与兼容

- 保留 xwayland 包和 DISPLAY。沿用 labwc 的按需启动行为，不启用 `xwaylandPersistence`，不让后台工具周期性探测 X11。
- Fcitx5 走 Wayland input-method-v2，保留 `--disable=xcb,xim`。GTK 和 Qt 使用 Wayland 输入协议。仅支持 XIM 的旧程序单独评估兼容方案。
- 雾凇全拼的 PreeditMode 保持 `Do not show`。拼音留在候选窗，由合成器跟随光标定位。不要全局拦截网页按键。输入法和屏幕键盘独立开关。
- 界面和候选窗使用 Noto Sans SC，回退 Noto Sans CJK SC，终端保留等宽字体。主题见 [Clover](Clover/theme.conf)。
- [Foot](foot.ini) 和备用终端 [Alacritty](alacritty.toml)与 [Fontconfig 等宽回退](35-clover-ui.conf)保持一致。更换字体时验证中英文列宽、粗斜体、框线和命令行图标。保留用户自己的终端配置。

## 显示与后台服务

- DSI-1 原生 1200×1920，出厂配置锁定 90°、缩放 1.5，横屏逻辑尺寸 1280×800。FT5X06 映射到 DSI-1，保持单位校准矩阵和原生触摸，避免叠加第二次旋转。
- [rotate.rs](../ui/src/rotate.rs) 订阅 SensorProxy，安装矩阵由服务处理。方向稳定后再旋转，手动选择方向或 Super+R 锁定方向，保留当前缩放。
- [wallpaper.rs](../ui/src/wallpaper.rs) 驱动 swaybg，[background.rs](../ui/src/background.rs) 管理本地副本和每日缓存。离线时保留可用背景。

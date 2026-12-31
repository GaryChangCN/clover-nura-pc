# 桌面实测与排障

按改动选用对应检查。先核实挂载源和根分区 UUID。涉及包、内核、引导或分区时，先看[启动安全](release.md#启动安全)。仅测试桌面无需重刷镜像。

## 热更新和权限

1. 核对独立构建的程序和校验值，保留旧程序、用户配置和词库。替换运行中的服务前核对进程、路径及用户正在进行的操作。
2. 在活动的 labwc 桌面重新启动 Dock 和设置。SSH 里即使导入 Wayland 和 D-Bus 环境变量，进程仍可能属于远程登录会话，无法申请传感器或网络权限。不要放宽 polkit 规则。
3. 确认旧实例退出后，可由 labwc 的 Super+K 启动 Dock，再按一次收起键盘。Super+I 打开设置。验证首次打开、切回和从最小化恢复，再实际使用受权限控制的功能。

## 自动旋转开启后又锁定

先核对 Dock、设置、旋转进程与 labwc 的登录会话。以下命令在平板桌面终端运行。关闭自动旋转时没有 watch 进程是正常现象。

```sh
for pid in $(pidof labwc clover-ui clover-rotate); do
    printf '%s ' "$pid"
    cat "/proc/$pid/cgroup"
    pkcheck --action-id net.hadess.SensorProxy.claim-sensor --process "$pid"
    echo "pkcheck=$?"
done
cat "$HOME/.config/clover/orientation"
gdbus call --system --dest net.hadess.SensorProxy \
    --object-path /net/hadess/SensorProxy \
    --method org.freedesktop.DBus.Properties.GetAll net.hadess.SensorProxy
/usr/local/bin/clover-rotate current
```

- `pkcheck=0` 表示有权申请传感器。若 labwc 有权限而 Dock 或设置没有，先按上节恢复本机会话。单独从 SSH 运行 monitor-sensor 被拒绝，无法说明桌面也没有权限。
- 开启后偏好应为 `auto`，且 `clover-rotate watch` 持续运行。仅有 `HasAccelerometer=true` 只能确认服务识别到了硬件。
- 让屏幕朝向自己，四个方向分别停留约两秒，复查传感器和显示输出。normal、left-up、bottom-up、right-up 分别对应 normal、90、180、270。确认文字朝上、缩放不变、触摸能点中。再验证手动锁定，结束后恢复用户选择。

## XWayland 按需启动

关闭测试中的 X11 客户端，在桌面终端执行。原生应用启动前后均应检查空闲状态。

```sh
pidof Xwayland
xprop -root _NET_SUPPORTED >/dev/null
pidof Xwayland
sleep 15
pidof Xwayland
```

预期只有中间一次返回 PID。xprop 会主动触发 XWayland，当前版本通常在最后一个客户端断开约 10 秒后退出。若仍常驻，用 XRes 排查客户端，注意探测工具自身也会连接 X11。仅凭 DISPLAY 或链接 libxcb 无法判定应用正在使用 X11。

## 界面与资源

- 在实际壁纸和窗口上检查空闲、焦点、按下、禁用、加载和失败状态。覆盖中英文长文本、多窗口、150% 缩放、横竖屏和键盘遮挡。用触摸及键鼠检查常用路径，区分模拟输入与真人反馈。
- 分别将 Dock 放在底部、左侧、右侧，从居中短条向内滑动，确认其余边缘不触发。测试常显模式下手动收起再唤回，等待后仍常显。自动隐藏时检查悬停、弹层保留和离开收起。对比最大化窗口呼出前后的位置。旋转或改变缩放后确认短条居中。
- 检查任务栏左端的操控中心，分别测试编辑键、键盘开关和 Super+K。手动收起与自动隐藏后，确认只出现一份可拖动的浮标，唤回后按钮归位。虚拟鼠标开启时验证托盘和浮标仍可直接点按，开启状态随按钮移动，三指、旋转和息屏均可退出。检查字母与符号页的方向键对齐、中英切换与 Dock 同步。
- 屏幕键盘检查组合键、连续退格、隐藏后停止发键和实体键盘共存。分别记录首次与重复展开的布局、首帧延迟。
- 在 Firefox 验证中英切换、整句拼音和选词上屏。拼音阶段不触发网页 `input`，选词后只提交一次。移动窗口、旋转和开合键盘后检查候选窗位置。
- 增加常驻进程前后，在相同应用、蓝牙扫描和网络状态下对比空闲 CPU、进程 PSS 与系统 MemAvailable。注明测量条件，分别报告进程和系统数据。

# 待机稳定性保护

适用于小米平板 4 LTE 和配套 IPA2 内核。一次实机故障中，CPU 5 多次卡在空闲循环，定时器计数连续 73 秒没有前进，CPU 7 多次无法响应回溯请求。两者都属于同一处理器簇。故障涉及 CPU 空闲与定时器唤醒的可能性较高，具体原因仍在排查。息屏、CPU 空闲和手动系统休眠是三种不同的状态。

v0.8.3 样机连续运行约 29 小时 49 分钟后又发生一次硬锁死。CPU 1 在等待跨核同步，进入 panic 时 CPU 2 未响应停机请求。这两个核心都在性能簇。现有日志无法确认最初丢失响应的原因。v0.9.0 在识别到配套动态调频策略后，也限制性能簇的最深空闲。代价可能是息屏功耗上升，需通过长时间离电测试量化。

## 开机时做什么

[OpenRC 入口](../kernel/stability-start.sh)在本地文件系统就绪后运行一次独立的 [Rust 程序](../kernel/stability.rs)。启动检查结束后退出，不轮询电池或温度。只有机型、内核、空闲驱动、广播时钟和核心拓扑匹配时才调整电源策略。

- 限制 CPU 0、5、6、7 的 `pwr-power-collapse` 深空闲。检测到对应的 OSM 调频策略时，一并核对 CPU 1–4 的拓扑，并限制其 `perf-power-collapse` 深空闲。保留 WFI 和 retention。CPU 保持在线，频率、网络、系统自动休眠和充电策略不变。
- 沿用内核已启用的 [硬锁死检测](https://docs.kernel.org/admin-guide/lockup-watchdogs.html)。开启 `hardlockup_panic`，让检测到硬锁死的内核进入 panic。将原系统的 120 秒 panic 重启等待缩短为 15 秒，**对所有内核 panic 生效**。此时间从内核进入 panic 后开始计算，检测和收集现场也需要时间。保留其他已配置的正数延时。检测器或重启计时已关闭时不强制启用。普通告警、RCU 停滞和软锁死均不单独触发本策略。
- 如果全部核心同时失去响应，或内核无法完成 panic，自动重启可能不生效。意外重启可能丢失未保存的工作。发现上次 panic 记录时，本轮启动沿用系统原有的看门狗策略，降低循环重启风险。
- 从 [ramoops](https://docs.kernel.org/admin-guide/ramoops.html) 复制异常内核控制台及崩溃记录，保留原始 pstore。仅在本机 `/var/lib/clover-stability/` 留存最近 4 组，单组最多 2 MiB，目录权限 0700，文件权限 0600。不收集 pmsg，不上传。硬断电可能导致没有可恢复的日志。日志可能含设备信息，切勿直接公开。

## 查看和回退

安装在系统目录中的工具独立于桌面组件槽。v2 系统 OTA 会同步更新并备份该工具，v1 桌面组件包不含此保护。原版 sleep-inhibitor 配置匹配时，系统改用同一工具的独立子命令合并 SSH 会话和 apk 锁检查。检查实际状态时请以设备上的输出为准。

```sh
sudo /usr/local/sbin/clover-stability status
sudo cat /run/clover-stability.log
sudo ls -lt /var/lib/clover-stability/
```

最后一个目录仅在有异常记录后创建。可在下次重启前执行 `sudo touch /etc/clover-no-auto-reboot`，让启动入口跳过看门狗设置。若需停用全部保护，执行 `sudo chmod -x /etc/local.d/clover-stability.start`，保存工作后正常重启。恢复执行权限并重启可重新启用。运行时设置不会写入 boot、设备树或系统 sysctl 配置。

开发机可用 `rustc --edition 2021 --test kernel/stability.rs -o /tmp/clover-stability-tests` 编译离线测试，在临时目录模拟内核接口。正式配套工具由 IPA2 镜像组装流程在 ARM64 上编译，并在构建清单中记录摘要。

[实机对照记录](bring-up.md#clover-lte-idle-lockup-and-v082-mitigation)包括六个息屏功耗窗口、普通重启、两次 RTC 定时唤醒和五轮屏幕开关。未主动制造死机，未验证整夜耗电。

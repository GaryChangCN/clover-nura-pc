# Clover LTE USB 试验

仅用于 8 英寸 LTE 版。v0.8.1 配套 IPA2 镜像通过 [OpenRC 启动入口](otg-start.sh)自动启用插拔检测。v0.8.0 原版 IPA2 镜像请按 [USB 补丁指南](../../docs/usb-upgrade.md)同时更新驱动并添加启动入口。组件更新包不更换内核和驱动。

## 自动识别与回退

进入桌面后，把普通有线鼠标插到无源 OTG 转接头上，再接入平板即可。接回电脑后会恢复外设模式。普通 OTG 由平板供电，使用期间会阻止系统休眠，使用完请拔下转接头。边充边用仍属实验功能，见[验收依据](#验收依据)。

启动入口只在配套机型、设备树、内核模块和空闲端口上请求 `modprobe -b clover-pd source=1`。插拔检测使用内核中断。连接电脑时不强制切换为 USB 主机。带电扩展坞由 TCPM 处理数据角色协商。原版合并驱动曾把带电扩展坞当作无源外设。自动加载请使用[修订后的驱动](../../docs/bring-up.md#dual-role-dock-regression)，首次检测到下游设备时先留出约一秒供扩展坞提供电源。无需另加 udev 规则、轮询服务或单独加载 `clover-port`。

已安装 v0.8.0 配套 IPA2 内核、上述修订驱动且启用 OpenRC local 服务的设备，可在核对本机模块和[启动安全](../../docs/release.md#启动安全)后，在平板的本仓库根目录执行以下命令。首次加载可能短暂中断 USB 连接。

```sh
sudo install -m755 kernel/usb/otg-start.sh /etc/local.d/clover-usb.start
sudo /etc/local.d/clover-usb.start
readlink -f /sys/bus/platform/devices/800f000.spmi:pmic@0:typec@1300/driver
sudo cat /sys/module/clover_pd/parameters/source
cat /sys/class/usb_role/*/role
```

检查驱动路径以 `/clover-pd` 结尾，`source` 为 `Y`。连接电脑时角色为 `device`，接无源 OTG 鼠标时为 `host`。若要回到手动加载，先安全卸载外接存储并拔下外设，运行 `sudo chmod -x /etc/local.d/clover-usb.start` 后重启。测试其他模块前也应先停用该入口。

## 构建和回退

1. 在 [IPA2 工作流](../../.github/workflows/ipa2.yml) 中选 `test_usb`。使用扬声器和双摄的设备同时选 `test_speakers`、`test_camera_bus` 和 `test_camera_sensors`。保留本次构建的内核包和 `clover-usb-abi`。
2. 内核构建成功后，用同一个工作流的 `usb_abi_run` 传入该次 main 构建的 `ID-尝试次数`。此模式只生成用于手动加载的实验模块。检查工作流来源、源码提交、Actions 存档摘要、文件清单和目标内核版本。模块使用同一份配置和符号表。不要在设备上关闭签名检查或强制加载。
3. 按[启动安全](../../docs/release.md#启动安全)核对备份。已支持的 eMMC 系统可在平板上用普通用户和空临时目录执行 `stage.py --ram-trial 内核包 SHA256 ID-尝试次数 原版IPA2压缩内存盘`。仅测试同源码同配置的新版设备树时，可在末尾追加带双摄、扬声器和 USB 的诊断树存档及其 SHA-256。用 [bt.py](../bt.py) 在设备本地生成蓝牙专用引导文件。仅使用 Fastboot 临时启动，检查根 UUID、内核版本和内存中的模块挂载。普通重启返回原内核。
4. 先确认连接电脑时的 USB 网络、SSH 以及无外接设备时的状态。用 [usb-check](../usb-check.rs) 做单次检测，或用 `usb-check --watch 180` 在换线前开始限时记录。记录仅含设备数量、角色与电池读数。设备标识、密钥、原始内核日志与专用引导文件留在本机。

## 两个互斥的实验模块

- `clover-port.ko` 默认只观察 PM660 的 CC 和故障中断。仅在确认接线及供电方向后，才使用加载参数 `source=1` 测试普通无源 OTG 转接头。仅识别稳定的 Rd/Open 或 Rd/Ra，不开启 VCONN，拒绝音频、调试附件、已有输入电压和异常状态。先暂停输入，以 250 mA 限流软启动，成功后限到 500 mA。故障时停止供电，不递增限流重试。先接单个低功耗鼠标，再测无源 Hub。拔出后检查 USB 网络是否恢复。
- `clover-pd.ko` 默认仅用于带电扩展坞测试。先卸载另一个模块。采用内核 TCPM 和固定版本的 Qualcomm PD PHY 实现，限制为 5 V 受电端，支持协商数据角色，不申请电源角色交换。仅在已确认接入支持 PD 的扩展坞后测试数据角色交换。不能对电脑或普通充电器强制切主机。不能用分线并接两个电源。
- 在同一轮临时启动中对比两类转接头，可单独加载 `clover-pd.ko source=1`。启用后由 PM660 检测无源插头，复用前述 OTG 限流和故障保护。TCPM 仍只作为 5 V 受电端协商，在检测到上游供电时先停止本机升压。普通 OTG 不建立 PD 合约，不能只看 TCPM 的默认受电角色判断实际供电方向。检查 DWC3、USBIN 和外设枚举。
- 两个模块会竞争同一个平台设备。每次都要核对实际绑定的驱动，不能仅凭 `insmod` 返回值判断成功。更换模块前先拔下外设、卸载已挂载的存储，确认本机不再输出 VBUS。

## 通用键盘测试

在开发机用 `rustc --edition 2021 --target aarch64-unknown-linux-musl -O kernel/usb/keyboard-check.rs -o keyboard-check` 编译测试程序，需要已配置的目标链接器。以下测试在平板本地使用管理员权限，不读取实体键盘按键。

- 直接运行 `keyboard-check`，通过 UHID 创建临时键盘。只有 udev 将它识别为键盘、设备路径和随机标记均匹配且成功独占该设备后，才发送测试报告。
- 测试 USB 枚举时使用同一 ABI 的 Actions 测试模块 `dummy_hcd.ko`。确认没有其他模拟控制器或 HID gadget 占用后，加载 `insmod ./dummy_hcd.ko is_high_speed=0` 并运行 `keyboard-check --usb-loopback`。只绑定 `dummy_udc.0`，不会改动连接电脑的控制器。确认临时 gadget 已清理，再运行 `rmmod dummy_hcd`。测试模块不随镜像安装。
- `usb-check` 分别统计 HID 总接口数和声明键盘、鼠标启动协议的接口数。复合接收器可能同时报告多种接口，未声明启动协议的键盘也可能正常使用。实物测试还需确认键盘能在应用中输入。

## 验收依据

测试带电扩展坞时，先接充电器到专用 PD IN 口，再接鼠标，最后连接平板。由扩展坞发起数据角色交换。拔下平板端后才能改变供电接线。禁止使用 Y 形供电线。协商电流上限、USBIN 实测输入和电池净电流是三个不同读数。

分别记录直连、总线供电 Hub、自供电 Hub 和充电扩展坞。主机根集线器与外接 Hub 分开计数。鼠标需确认光标可移动，存储需确认实际读取。边充边用需同时看到主机数据角色、受电角色、已枚举的外设、充电输入和非满电时持续为正的电池电流。仅凭充电图标、单个电流样本或扩展坞亮灯无法验收。实测进度见[硬件记录](../../docs/bring-up.md#clover-usb-host-readiness)。

[小米 SMB2 供电时序](https://github.com/MiCode/Xiaomi_Kernel_OpenSource/blob/clover-o-oss/drivers/power/supply/qcom/smb-lib.c) · [原厂 PM660 设备树](https://github.com/MiCode/Xiaomi_Kernel_OpenSource/blob/clover-o-oss/arch/arm/boot/dts/qcom/msm-pm660.dtsi) · [内核 PD PHY](https://github.com/sdm660-mainline/linux/blob/36d4d5d5474c8c87fae54d06e3bfd12f0841d032/drivers/usb/typec/tcpm/qcom/qcom_pmic_typec_pdphy.c) · [USB Type-C 角色定义](https://www.usb.org/sites/default/files/USB%20Type-C%20Spec%20R2.0%20-%20August%202019.pdf#page=161)

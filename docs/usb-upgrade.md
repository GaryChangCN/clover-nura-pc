# v0.8.0 原版 IPA2 系统的 USB 补丁

仅适用于小米平板 4 **8 英寸 LTE** 的原版 v0.8.0 IPA2 内核 `7.4.0-clover-ipa2-52921211891-1`，且已装原版 USB 设备树、驱动，未自行配置启动入口。即使已在线更新桌面，仍可按内核和原模块摘要判断。v0.8.1 配套镜像已包含此修复。其他内核请按[构建说明](https://github.com/GaryChangCN/clover-nura-pc/blob/v0.8.1/kernel/usb/README.md)重新匹配模块，切勿强制加载。

本补丁更新 `clover-pd.ko` 并添加 OpenRC 启动入口。保留个人数据和原内核，不写 boot。先按[启动安全](https://github.com/GaryChangCN/clover-nura-pc/blob/v0.8.1/docs/release.md#启动安全)确认备份和启动配置。安全卸载 USB 存储并拔下扩展坞。安装期间无需拔插 USB 线或卸载正在使用的驱动。

## 下载与安装

从 [v0.8.1 正式版](https://github.com/GaryChangCN/clover-nura-pc/releases/tag/v0.8.1) 下载 `clover-usb-0.8.1.tar.gz` 和 `SHA256SUMS`，放在平板上同一个空目录中。在该目录执行以下命令。任何检查失败都应停止，保留已有配置。

```sh
(
  set -eu
  grep '  ./clover-usb-0\.8\.1\.tar\.gz$' SHA256SUMS | sha256sum -c -
  tar xzf clover-usb-0.8.1.tar.gz
  cd clover-usb-0.8.1
  sha256sum -c SHA256SUMS
  rel=7.4.0-clover-ipa2-52921211891-1
  test "$(uname -r)" = "$rel"
  test "$(cat release)" = "$rel"
  test "$(tr -d '\000' </proc/device-tree/model)" = 'Xiaomi Mi Pad 4 LTE'
  test -x /etc/runlevels/default/local
  mod=/lib/modules/$rel/extra/clover-pd.ko
  hook=/etc/local.d/clover-usb.start
  backup=/var/backups/clover-usb-0.8.0
  test ! -e "$hook" && test ! -L "$hook" || exit 1
  echo "8ecc98049876d21947e8a29b09f967eef363f2efff6d8ec1412790f5df0bcac3  $mod" | sha256sum -c -
  sudo mkdir -p /var/backups
  sudo mkdir -m 700 "$backup"
  sudo cp -p "$mod" "$backup/clover-pd.ko"
  sudo install -m 644 clover-pd.ko "$mod.new"
  sudo mv "$mod.new" "$mod"
  sudo depmod "$rel"
  sudo install -m 755 clover-usb.start "$hook"
  echo 'USB 补丁已安装，保存工作后重启。'
)
```

重启后执行 `sudo cat /sys/module/clover_pd/parameters/source` 应显示 `Y`。电脑连接时保留 USB 网络，使用无源 OTG 时平板向外设供电，影响休眠。带电扩展坞优先尝试向平板供电。外接电源在线时，电池仍可能处于满电或放电状态。

## 回退

仅适用于通过以上步骤安装且保留原备份的设备。拔下外设，执行下列操作，成功后重启。

```sh
(
  set -eu
  rel=7.4.0-clover-ipa2-52921211891-1
  test "$(uname -r)" = "$rel"
  mod=/lib/modules/$rel/extra/clover-pd.ko
  saved=/var/backups/clover-usb-0.8.0/clover-pd.ko
  echo "8ecc98049876d21947e8a29b09f967eef363f2efff6d8ec1412790f5df0bcac3  $saved" | sudo sha256sum -c -
  echo "2f761bcbf523d87ad77d453bec0bc8630bd629cd499f254426fbb69db362f0b8  $mod" | sha256sum -c -
  if test -f /etc/local.d/clover-usb.start; then
    echo "d599eb623fc96a2b05f58fd45f0de535921ac780e8f8b4c4276d62fbdded160e  /etc/local.d/clover-usb.start" | sha256sum -c -
    sudo mv /etc/local.d/clover-usb.start /var/backups/clover-usb-0.8.0/
  fi
  sudo install -m 644 "$saved" "$mod.new"
  sudo mv "$mod.new" "$mod"
  sudo depmod "$rel"
)
```

## 源码

包内 `src/` 提供 GPL-2.0-only 驱动源码和许可证。高通 PHY 文件来自 [Linux 36d4d5d](https://github.com/sdm660-mainline/linux/tree/36d4d5d5474c8c87fae54d06e3bfd12f0841d032/drivers/usb/typec/tcpm/qcom)，编译前按 [build.sh](https://github.com/GaryChangCN/clover-nura-pc/blob/v0.8.1/kernel/usb/build.sh) 应用 `pdphy-rx.patch`。配套内核配置见发布附件 `ipa2.config`。OpenRC 入口沿用项目 MIT 许可证。

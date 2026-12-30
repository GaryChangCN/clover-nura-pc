# Clover LTE camera experiment

These are GPL-2.0 Linux sensor drivers from the linux-media mailing list.
Only the two sensor files are imported. In particular the unrelated Kconfig
changes from the S5K5E8 series are excluded.

- [OV13855 by Mathesh Velayudan](https://lore.kernel.org/lkml/20261229091725.345469-4-123v.mathesh@gmail.com/), original git blob `c3e658e57df1dbe0ad11cfee4e7cfe6234e86473`.
- [S5K5E8 by Hikmah Gumelar](https://lore.kernel.org/lkml/20261125123146.379057-4-hikmahgumelar@gmail.com/), original git blob `d25b978d7eda63c7ba24292cb4c1cdbbfaaea333`.

Board wiring is derived from [Xiaomi clover-o-oss](https://github.com/MiCode/Xiaomi_Kernel_OpenSource/blob/2bfc48656a37ba6fbc380425ea98b4c445ad2315/arch/arm/boot/dts/qcom/sdm660-camera-sensor-mtp.dtsi).
The 8-inch LTE vendor configuration declares an OV13855 on CCI0 and an S5K5E8
on CCI1. Sensor identity must still be read on the device. No vendor binary,
calibration file or image is required in this directory.

The pinned kernel has SDM660 ISPIF resources but omits ISPIF allocation at
probe. The opt-in CAMSS patch enables the CSID → ISPIF → VFE path and balances
the nested domain references used by ISPIF reset. The shared PHY clock and VFE
power ordering follow the hardware findings in the
[Plus bring-up log](https://github.com/zhoulei135770/xiaomipad4plus_postmarketos_Desktop_linux/blob/main/docs/CAMERA-FINDINGS.md).
The board wiring and sensor drivers are specific to this LTE experiment.

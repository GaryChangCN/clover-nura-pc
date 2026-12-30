# 构建和系统集成

适用于本目录及 [GitHub Actions](../.github/workflows)。构建、验收和发布步骤见[发布流程](../docs/release.md)。

## 工作流边界

- 保持三个工作流仅支持 `workflow_dispatch`。日常迭代可以在 Mac 交叉编译 Rust，目标为 `aarch64-unknown-linux-musl`，在平板验证二进制。正式出镜像时使用同批 Actions 编译和校验的程序，不打包本地测试文件。大产物优先直接下载到平板或指定介质，校验并使用后清理临时文件，保留回退材料。
- [ui.yml](../.github/workflows/ui.yml) 在 ARM64 上按 Cargo.lock 编译和测试。[fetch-ui.sh](fetch-ui.sh) 校验工作流来源、下载摘要、`HEAD:ui`、锁文件和各程序清单。保持 `ui/` 只包含构建输入，开发规范放在 docs，避免文档调整使已有产物失效。
- [ipa2.yml](../.github/workflows/ipa2.yml) 单独生成 LTE 内核。[build.yml](../.github/workflows/build.yml) 用 `RUN_ID-ATTEMPT` 接收 ui_run 和可选的 ipa_run。优先复用有效、已验证的产物，缺失或过期时按授权重新构建。两个 boot 都要匹配同版 ext4 UUID。

## 镜像与发布检查

- 变更程序入口时同步核对打包、安装路径、运行依赖、校验清单和会话启动配置。保留禁止自动刷写 boot 的配置及验证。桌面相关改动同时检查[会话规则](../desktop/AGENTS.md)。
- 镜像校验 Noto Sans SC 字体及 OFL 许可证，禁止嵌入 Mac 系统字体。雾凇版本与摘要见 [rime-ice.py](rime-ice.py)。镜像预生成索引，更新设备时保护用户词库和个人短语。
- 发布前同步 README、CHANGELOG 和实测状态。需要草稿时使用与 CHANGELOG 一致的候选标签，保留 Draft 和 Pre-release。经授权可直接在 eMMC 上安装验收，空白 microSD 为可选路径。按[安装与验收](../docs/release.md#安装与验收)备份、校验和试启动，保护救援卡。公开发布仍需明确授权。逐张检查截图隐私和版本标注。

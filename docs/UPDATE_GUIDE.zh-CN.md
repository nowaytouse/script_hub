# 维护

[English](UPDATE_GUIDE.md) · [简体中文](UPDATE_GUIDE.zh-CN.md)

本地构建和 CI 通过 `rust-toolchain.toml` 跟随 Rust nightly。处理器要求 Rust 1.100 或更高版本。

请从仓库根目录执行，并替换 sing-box 路径。

```sh
cargo run --release --locked --bin update -- --root . --execute --singbox /path/to/sing-box
cargo run --locked --bin validate -- --root .
```

`--quick` 仍联网；更新不自动提交或推送。失败后检查日志与工作区，不删除恢复备份。

`--exports-only --execute` 从当前列表重建客户端格式，不拉取上游；搭配 `--singbox` 同时生成 SRS。
`--classify-only --execute` 还会在导出前重新执行本地分类收束。

`--ipgeo-only --execute --singbox /path/to/sing-box` 仅刷新两份 MMDB、上游署名及国家列表和 SRS。定时全量更新也会执行转换。已校验的同一版本仅需请求一次发布清单。

各威胁清单的覆盖范围，以及如何按需设置限频通知，见[威胁情报源与 Surge 通知](THREAT_FEEDS.zh-CN.md)。

`--tools-only --execute` 拉取 Script Hub、Sub-Store Beta 的模块定义和面板来源，并在本地生成 Surge、小火箭的工具合集及其 GitHub 镜像。定时全量更新也会刷新这些来源和 Crush Cloud 的限定域名解析。未知脚本或无效 DNS 端点不会覆盖上次有效输入。手写规则、安全边界和受限快照（如 Kelee 测速）不属于滚动源。

AdBlock Helper 在 Surge 模块的 `[Host]` 中引用[专用 LocalDNS 规则集](../rulesets/AdBlockHelper/LocalDNS.list)，命中后交给系统 DNS。路由器管理域名按完整名称匹配，局域网及反查区按已审核的范围匹配子域。FlClash RS 和 Shadowrocket 使用同源生成的逐项映射；规则集删除域名时，同步刷新模块即可移除旧条目。各家 DoH 的 IPv4/IPv6 引导地址和分域 DNS 继续由模块提供。

完整更新会刷新五个响应脚本，也可使用 `--scripts-only --execute` 单独运行。全家、CoCo 和青桔按已核对的字段删除规则生成。EMS 和美团在上游代码与审核样本一致时生成优化版；不一致时会报告对应来源，并保留该脚本上次验证通过的版本。运行 `node --test .github/scripts/response-scripts.test.cjs` 可检查生成的脚本和 X 时间线过滤。

## 模板规则集上游

在官方仓库工作区打开 **资源库 → 规则集 → 模板来源**，解锁内置示例，先选模板实际使用的最终规则集，再选贡献来源的清单。增删公开上游后先看差异并记录到本地，再刷新全部产物。发布需要单独确认，且只接受已验证、已审阅的版本。刷新失败或版本已变化时不能发布。手工输入、编译快照和模板以外的资源不在此处编辑。

## 桌面应用翻译

同时更新英文、简体中文和日文 JSON 字典。三个字典使用相同的键和占位符名称，Rust 调用使用生成的 `Text` 枚举。[翻译字典](../crates/processor/assets/locales/)

运行 `cargo check --locked -p rust_processor --features gui` 校验字典。构建会拒绝重复、缺失或多出的键、空译文以及不一致的占位符。

## 桌面许可声明

依赖、桌面功能或目标平台变化后，用 cargo-about 0.9.3 生成清单并审阅差异：

```sh
cargo fetch --locked --manifest-path crates/processor/Cargo.toml
cargo about generate --offline --locked --fail --features gui \
  --manifest-path crates/processor/Cargo.toml \
  --config crates/processor/about.toml \
  --output-file /path/to/scratch/THIRD_PARTY_LICENSES.txt crates/processor/about.hbs
```

保留完整许可与声明。发布前核对捆绑资产和上游许可、随包声明，以及 `SOURCE.txt` 所指的确切源码。

[入口](../README.zh-CN.md) · [工作流](../.github/workflows/update_rulesets.yml)

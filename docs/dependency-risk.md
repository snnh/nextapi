# 依赖风险与审计口径

> 更新时间：2026-12。记录 `cargo audit` / `npm audit` 的当前结论、无法立即修复的
> 信息类公告，以及后续迁移方向。新增或消除风险时同步更新本文件与 `.cargo/audit.toml`。

## 当前结论

- `cargo audit`：0 个漏洞；3 条 unmaintained 信息类公告已显式接受（见下）。
- `npm audit`：0 个漏洞（生产依赖与完整依赖树均为 0）。
- Rust 中已修复的安全公告：
  - `curve25519-dalek` 5.0.0 → 5.1.0（RUSTSEC-2026-0620，AVX-512 标量乘法缺陷）；
  - `sha2` 0.11.2 → 0.11.3（0.11.2 曾被 yank）。

## 已接受的信息类公告

| 公告 | crate | 结论 | 迁移方向 |
|---|---|---|---|
| RUSTSEC-2026-0543 | chrono 0.4.45 | 无已知漏洞，维护者停止维护；项目依赖其日期/时区 API | 评估迁移到 `time` 或 `jiff`，需覆盖配置文件、日志、计价与 sqlx 类型 |
| RUSTSEC-2026-0555 | chrono-tz 0.10.4 | 无已知漏洞，随 chrono 生态停止维护；仅用于计价时区 | 与 chrono 迁移一起处理，或改用 IANA 时区数据 crate |
| RUSTSEC-2024-0449 | unsafe-libyaml 0.2.11 | 无已知漏洞，由 `serde_yaml` 间接引入 | `serde_yaml_ng` 仍依赖同库；待 `noyalib` 等纯 Rust 解析器稳定后评估替换 |

## 处理原则

- **漏洞（vulnerability）不进入 ignore 列表**：必须升级或替换。
- **unmaintained / yanked 才允许显式接受**：需要在 `.cargo/audit.toml` 写明理由，
  并在本文件记录迁移路径与复审时间。
- 每次发版前运行：
  - `cargo audit`
  - `cd web && npm audit`
- 迁移依赖后，删除对应的 `ignore` 条目，确认 `cargo audit` 输出不再出现该公告。

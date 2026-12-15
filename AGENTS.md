# AGENTS.md — NextAPI

> 本文件供 AI 编码代理阅读。假设读者对本项目一无所知。

## 项目概述

**NextAPI** 是一个**自托管（开源）的 LLM 网关**：协议转换（OpenAI Chat Completions / OpenAI Responses / Anthropic Messages / Gemini 四协议互转）+ 多上游聚合路由 + 日志/成本统计 + 图片生成透传（视频为占位 501）+ 上游余额/额度只读监控 + 管理后台 API，定位为「轻量、快速、适合个人自托管的工具型网关」。

仓库为 Rust + axum 单体服务（PostgreSQL 存储），管理后台前端在 `web/`（Vue 3，构建产物经 rust-embed 内嵌进二进制，Docker 多阶段自动构建）；模块划分见「代码组织」。

其他文件说明：

- `PLAN.md` — 里程碑与开发顺序；`CHANGELOG.md` — 版本变更记录。
- `docs/` — `protocol-matrix.md`（协议能力矩阵）、`reverse-proxy.md`（反向代理/子路径部署指南）、`upstream-balance.md`（上游余额/额度监控）。
- `contracts/` — 模块设计契约（m4 日志 / m5 计价 / m6 媒体 / m7 预设 / m8 前端）。
- `.owc/memory.md` — AI 代理的会话记忆（非项目文档）。
- `.owc/venv/` — AI 代理工具链的 Python venv，与项目无关，勿动。

### 明确不做（硬约束）

- 如非极为必要，不新增测试；测试规模硬上限：`tests/` 独立测试文件与源文件内联 `#[cfg(test)]` 模块合计 ≤ 100 个，单个 ≤ 2000 行；测试必须无外部依赖（不连真实 PG / 上游，DB 逻辑用纯函数覆盖）。
- 不做任何用户侧运营售卖功能：充值、用户余额、积分、兑换码、邀请、套餐、支付、账单、发票；上游供应商余额/额度只读监控不属于用户侧余额语义；
- 不做终端用户账号体系：仅单管理员登录，无用户/角色/分组；
- 不做倍率体系：后端只存直接价格（倍率仅为纯前端试算工具）；
- v1 不做 Embeddings / Rerank / Audio / Moderation / Fine-tuning 端点。

## 技术栈

| 层 | 选型 |
|----|------|
| 后端语言 | Rust (stable) + tokio (multi-thread) |
| Web 框架 | axum 0.8 |
| HTTP 客户端 | reqwest (rustls)，按代理/直连分池 |
| 数据库 | PostgreSQL 15+，sqlx（运行时校验，rustls）|
| 配置 | YAML（serde_yaml）+ ArcSwap 热加载 |
| 精度 | 计价全程 `rust_decimal`（DB `NUMERIC(20,10)`）|
| 观测 | tracing；Prometheus `/metrics`（管理员 JWT 鉴权） |
| 前端 | Vue 3 + TypeScript + Vite + Element Plus + ECharts，rust-embed 嵌入二进制 |
| 部署 | 单 Docker 镜像（后端 + 内嵌前端）+ docker-compose（含 PG）|

## 构建与测试命令

- 构建：`cargo build`；检查：`cargo check`；运行：`cargo run`（需要 PostgreSQL：本机 PG 或 `docker-compose up postgres`）
- **前端（web/ 已存在）**：`cd web && npm install && npm run build`（产物 `web/dist`，经 rust-embed 编译进二进制）。**注意：`cargo build/test` 编译期读取 `web/dist`，目录缺失会编译失败**——本地改完前端后先 `npm run build` 再 cargo；Docker 多阶段已自动保证顺序（rust-embed 内嵌，运行期无需 dist）。构建前置自检 `web/scripts/check-api-paths.mjs` 校验 API 路径前缀（防 `/api/api/...` 双拼回归，v0.3.1 事故）。
- 测试：`cargo test`（单元测试内联在 `src/**` 各模块，无外部依赖；`tests/` 集成测试目录尚未建立）
- 前端开发：`cd web && npm run dev`（vite 5173，`/api` 代理到 127.0.0.1:3220，可用 `VITE_PROXY_TARGET` 覆盖）；类型检查 `npx vue-tsc --noEmit`
- 部署：`docker-compose up -d`（默认拉 GHCR 发布镜像 `ghcr.io/snnh/nextapi` + `postgres:16`，自动迁移；首次先 `cp config.example.yaml config.yaml`；本地构建见 compose 内注释）
- 发布：先跑 `cargo fmt -- --check`、`cargo clippy --all-targets --all-features -- -D warnings`、`cargo test --all-targets` 与前端 `npm run typecheck && npm run build`，同步 `Cargo.toml`/`Cargo.lock`/`web/package.json`/`web/package-lock.json` 版本号并更新 CHANGELOG；推送 `v*` 标签即触发 `.github/workflows/ci.yml` 发布流程（rust 检查兜底 + 原生 runner 分布式构建 amd64/arm64 多架构镜像推 GHCR）；GitHub Release 用 `gh release create` 另行创建（不触发构建）；发布前宜跑 `cargo audit` / `cargo deny` 依赖审计

**注意**：所有 SQL 用 sqlx **运行时校验**（`sqlx::query`，禁用 `query!` 宏），保证无数据库环境也能 `cargo check`。

## 代码组织

```
src/
├── main.rs          # 启动流程：配置→加密→DB→迁移→种子→设置引擎→路由→热加载监听→serve
├── config.rs        # YAML 加载 + hot/seed/derived 分类 + hot_flat/apply_overrides/掩码/文件监听
├── settings.rs      # system_settings 持久化 + 优先级引擎（hot: UI>YAML；启动类: env>UI>YAML）
├── db.rs            # sqlx 连接池 + 迁移（sqlx::migrate!）
├── seed.rs          # app_meta.seeded_at 标记 + admin/proxies/fx_rates 种子（argon2）
├── crypto.rs        # AES-256-GCM（NEXTAPI_SECRET_KEY，env-only）
├── mem.rs           # glibc malloc_trim（登录后 + 周期回收，非 glibc 平台空操作）
├── tls.rs           # rustls CryptoProvider 幂等安装（reqwest 0.13 需显式选择）
├── error.rs         # ApiError 统一错误
├── state.rs         # AppState（PgPool / ArcSwap<HotConfig> / SettingsEngine / Crypto / Jwt / Metrics / LogSink）
├── security.rs      # 全局安全响应头（nosniff/frame/referrer/CSP/HSTS）+ 管理 API/探针 no-store
├── metrics.rs       # Prometheus /metrics（prometheus-client；requests/errors/latency/tokens + 日志队列深度/溢出）
├── entities.rs      # 业务实体行结构（api_keys/upstreams/model_routes/proxy_configs/usage_logs/usage_hourly）
├── cache.rs         # 实体内存快照（RwLock<Arc<Snapshot>>，写路径失效刷新）
├── routing/mod.rs   # 模型通配匹配、优先级分组 + 加权随机、熔断状态机（含半开探活/指数退避；
│                    # 自动禁用默认关闭：全局 gateway.auto_disable_upstreams（默认 false）
│                    # + 渠道 extra.auto_disable=false 排除）
├── limit/mod.rs     # RPM 滑窗、TPM 预检、quota_usage 用量上限（含判定缓存）
├── upstream/mod.rs  # reqwest 按代理/直连分池、透传改写（模型/鉴权头/头体覆盖）、SSE 流处理
├── upstream/params.rs # 渠道参数整形（extra.params：thinking_style / effort_field / strip /
│                    # max_tokens_field / include_thoughts / reasoning_object / by_model 模型规则；
│                    # 透传与转换两条路径都生效；不注入默认 max token 上限）
│   ├── devin/       # Devin Connect 渠道：proto wire 编解码 + Responses↔Devin 转换 +
│   │                # CLI 形态请求（工具循环三形态消息：f3 正文 / f6 工具 / f11 思维链）
│   │                # + 响应双流分流（f9 思维链→reasoning、f3 回答→output_text）
│   │                # + CLI 环境模拟（extra.cli_emulation 默认开：cli_prompt.txt 头
│   │                #   提示词按模型渲染为 f2 + 调用方 instructions 追加 + sentry-trace 头
│   │                #   + <system_info> 模板注入，变量可被 X-System-Info-* / metadata 覆盖）
│   │                # + PKCE 兑换 + GetUserStatus 探测
├── upstream/cred.rs # 凭证失效（token 失效）：错误文本→鉴权失效识别 + 内存守卫
│                    #（冷却期内跳过该上游）+ extra.auth_state 落库（后台可见）
├── upstream/usage.rs # 4 协议 usage 提取（非流式 JSON / 流式 SSE / 请求参数元数据）
├── upstream/balance.rs # 通用上游余额/额度适配器（DeepSeek/Kimi/OpenRouter/Zenmux/
│                     # OpenAI billing/智谱/MiniMax Token Plan/自定义；云厂商适配器
│                     # 拆到 balance/cloud.rs：阿里云/百度/腾讯云/火山 AK-SK 签名；
│                     # 凭证回退、SSRF 校验、点路径解析）
├── upstream/quota.rs # 上游额度快照存取（codex：x-codex-* 响应头解析 + 节流落库；
│                    # devin：GetUserStatus；通用 balance 快照同槽位）→ upstreams.extra.quota
├── upstream/codex.rs # Codex OAuth 渠道：auth.json 解析、ensure_token 临期刷新（single-flight
│                     # + 轮换回写）、官方客户端指纹模拟（预设 UA/originator/会话头 + body 字段
│                     # 补齐；extra.codex_fingerprint 可配）、传输选择（extra.codex_transport）
├── upstream/codex_ws.rs # Codex Responses-over-WebSocket 传输（握手头、response.create 单帧、
│                     # 事件→SSE 重编码、错误帧映射、非流式聚合；v1 不走代理）
├── netguard.rs      # SSRF 防护：私网段拦截 + DNS 钉住（URL 导入/媒体下载/代理探测）
├── idempotency.rs   # 计费幂等键（quota_usage 与日志写库的 request_id 去重）
├── media/           # 图片通道：mod（4 种图片 API 形状适配：Openai 透传/Gemini generateContent/
│                    # Dashscope 同步 multimodal-generation/Dashscope 异步 text2image+tasks；size 映射）
│                    # + tasks（media_tasks poller 轮询计费闭环 + /v1/images/tasks/{id} 归属校验查询）
│                    # + resolve（图片引用解析/data-URL）+ download（远程图下载，netguard 防护）
├── presets.rs       # 供应商预设（18 个内置预设：含 OpenAI/Anthropic/Google 三家官方 +
│                    # devin OAuth 免 Key；一键接入 provision 写入 extra.params 渠道参数声明
│                    # + Preset.auth_kind（api_key/oauth）+ media_base_url /
│                    # protocol_base_urls / models_path / params / balance_adapter；
│                    # 含百度/腾讯/阿里 Token Plan 专属根地址与 MiniMax Token Plan 额度；
│                    # dashscope 含阿里云百炼统一域名 unified_domain / 业务空间专属域名 workspace_domain）
├── embed.rs         # 前端静态资源内嵌（rust-embed 读 web/dist）+ SPA fallback（API 前缀保持 JSON 404）
├── gateway.rs       # 网关入口与请求主链路（/v1/chat/completions 等 + /v1/responses/compact
│                    # 凭证失效联动：命中鉴权失败 → 502 upstream_auth_failed + 临时跳过该上游
│                    # 直接转发 + /v1/images/* + 视频 501 占位）
│                    # + 打点（tee 收集/失败记账）
├── protocol/        # IR + 4 协议适配器（chat/responses/anthropic/gemini）+ sse + errors + 降级收集
│                    # + server_tools（server tool 按形状统一识别，声明/多轮产物→同协议透传）；
│                    # 思考强度四协议原样互转（不换算档位）、Gemini thoughtSignature 双向保真、
│                    # 入口专有字段仅同源协议回写（跨协议记降级）、Gemini 3.6+ 模型级参数规则
├── text.rs          # 文本截断工具（字节/字符上限 + UTF-8 边界安全，单一实现）
├── stats.rs         # 统计聚合查询（summary/series/model_rank；长区间优先 usage_hourly，dimension 非 model 回退明细；
│                    # cost_display 展示币种合计 + cost_na_count 缺失计数；Token 全量口径
│                    # total = prompt+completion+cache_read+cache_write，命中率 = cache_read/输入侧合计）
├── billing/         # 计价引擎（只统计不扣费）：mod（规则匹配/分段命中/成本计算/price_batch 回填；
│                    # 计价模型名 = 上游实际模型名 upstream_model ?? 入口 model）、
│                    # fx（manual 优先 + auto stale + 逆汇率 + frankfurter/ecb/custom 拉取）、
│                    # transfer（价格表 XML/JSON 导入导出）
├── logging/         # 日志核心：LogSink（有界 mpsc + 满则写 WAL）、writer 批量写者（同事务
│                    # usage_logs UNNEST 多行 + usage_hourly upsert + quota_usage tokens 累加 +
│                    # last_used_at 批量更新）、wal（JSONL+CRC 滚动/重放/归档）、partition（30 天
│                    # epoch 对齐分区 ensure/list/drop_covered）、redact（debug 脱敏 64KB 截断）、
│                    # headers（请求/响应头采集与脱敏）
├── auth/mod.rs      # 单管理员 JWT（登录有效期热可配）+ 登录防爆破（内存滑窗，复用
│                    # limit::window_allow）+ require_admin 中间件 + 审计写入
├── auth/totp.rs     # TOTP 二次验证（绑定/校验/恢复）
└── admin/
    ├── mod.rs       # /api 路由聚合
    ├── keys.rs      # /api/keys CRUD + rotate（完整 Key 仅创建/轮换时展示一次；debug 开关）
    ├── upstreams.rs # /api/upstreams CRUD + 连通性测试（api_key / balance_key 加密、
                     # 掩码回传=保持；codex 渠道 auth_json 创建 + /{id}/oauth/refresh 手动刷新
                     # + /{id}/quota 余额/额度快照读取/探测（codex/devin + 通用 balance 适配器，
                     # ?force=true 跳过缓存）+ /{id}/devin/reauth 重新授权（PKCE + 解隔离））
    ├── model_sync.rs # /api/upstreams/{id}/models 拉取（协议/codex 适配）+ 同步引擎
                     #（auto 全量对账仅动 managed_by='auto' 托管路由；manual 勾选创建）+ 周期任务
    ├── routes.rs    # /api/model-routes 批量替换
    ├── aliases.rs   # /api/aliases CRUD（单跳、禁链式；与非通配路由 pattern 冲突 409；
                     # 运行时先于路由匹配，白名单/路由/计价均按解析后实际模型）
    ├── proxies.rs   # /api/proxies CRUD（密码加密、掩码回传=保持原值、连通性测试）
    ├── settings_api.rs # /api/settings + /api/config(+reload)
    ├── logs.rs      # /api/logs 查询（默认当天）/ {request_id} 详情 / cleanup 手动整分区 DROP /
    │                # export.csv（列表/详情/CSV 展示「入口名 → 上游名」）
    ├── stats_api.rs # /api/stats/summary + /api/stats/series + /api/stats/model-rank（模型 Top-N 排行）
    ├── pricing.rs   # /api/pricing CRUD + preview + suggest + unpriced + export/import（XML/JSON）
    ├── fx.rs        # /api/fx 查询/手动 upsert/refresh（代理矩阵）
    ├── presets.rs   # /api/presets 列表 + /{name}/provision 一键接入
    ├── system.rs    # /api/system/version + check-update（GitHub Releases，代理矩阵）+ 定时检查任务
    └── audit.rs     # /api/audit 分页查询
migrations/          # 0001_init ~ 0018_upstream_balance_key（sqlx::migrate! 启动自动执行；
                     # 含分区/计价/媒体/加固/别名/幂等/TOTP/模型同步/Codex OAuth/
                     # 日志索引与游标/请求头/上游模型名 upstream_model/汇总表缓存列与回填/
                     # 上游余额查询独立凭证加密列）
tests/               # 集成测试目录（当前不存在：测试全部为 src/** 内联 #[cfg(test)]，
                     # 无外部依赖；建立集成测试需 PG + mock 上游）
web/                 # Vue3 管理后台：src/views 9 页面（含模型别名）+ components/{pricing,settings,upstreams,stats}/
                     # 页面私有组件 + api/（types.ts 接口类型唯一事实源、index.ts 分组函数、http.ts 401 拦截）
                     # + scripts/check-api-paths.mjs 构建前置自检
                     # dist/ 构建产物 rust-embed 内嵌（gitignore，先 npm run build 再 cargo）
```

## 核心架构约定（开发时必须遵守）

- **请求链路**：鉴权 → 限流/用量上限 → 协议解析 → 路由决策 → 透传/转换 → 上游调用 → （旁路）usage 提取 → 计价 → 异步批量写库（只统计，绝不阻塞主链路）。
- **透传优先**：上游支持入口协议则原样转发（仅改写模型名、替换鉴权头、应用用户配置的请求头/体 add/set 覆盖；SSE 边转发边改写 `model/id`）；默认透传 `anthropic-beta` / `openai-beta`，响应回带上游 `Retry-After` / 限流头，上游 request-id 记为 `x-upstream-request-id`。官方工具（web search / code execution / computer use、DeepSeek `deepseek_web_search` / `deepseek_read_url` 等）只走同协议透传：`protocol::server_tools` 按形状统一识别声明与多轮产物（不维护名称白名单），把候选限制为支持入口协议的上游；命中后直接发送原始请求体，不重建 tools。缺失同协议上游时直接报错，不静默丢弃。不支持则走内部 IR 换协议（转换失败只能转移到下一候选，无「回退透传」路径）。
- **配置单一事实源**：DB 为运行态事实，YAML 仅首次初始化种子（`app_meta.seeded_at` 标记，不靠"表空才写入"）。热参数优先级 **UI > YAML**；启动类参数 **env > UI > YAML**；`NEXTAPI_SECRET_KEY` 为 env-only 例外（不落 DB/YAML）。
- **日志存储**：`usage_logs` 按 `ts` 声明式分区（每 30 天一个分区），**不自动清理**，管理员手动整分区 DROP（支持 dry_run）；`usage_hourly` 滚动聚合与明细并存；配额用独立 `quota_usage` 计数器（与日志清理解耦，request_id 幂等）。
- **计价**：`cost = matched_price × quantity`；价格规则按「上游 + 模型名」绑定，**模型名取上游实际模型名**（`upstream_model`：路由 `override_model` 改写后的名字；未改写 = 入口名）——按别名/入口名查价属回归（v0.3.3 修复）；未设价格即不计价（记 NULL）；分段有序第一命中（时间 ∧ 上下文长度条件），无命中回落 `base_price`；CNY/USD 双币种快照 + `price_used`/`fx_snapshot` 入账；展示统一舍入 6 位小数；视频秒数向上取整至少 1 秒。
- **模型名三段语义**：`requested_model`（客户端原始名，仅别名命中时记录）→ `model`（网关侧入口名，别名解析后）→ `upstream_model`（`override_model` 改写后真正发往上游的名字，仅与入口名不同时记录）；白名单/路由按 `model`，计价按 `upstream_model ?? model`，日志页展示「入口名 → 上游名」。
- **路由容灾**：重试参数只在 `model_routes` 维护；熔断连续失败自动禁用 + 冷却 + 半开探活；手动禁用不被自动恢复；SSE 首字节后不可换上游。**自动禁用默认关闭**：全局热配置 `gateway.auto_disable_upstreams`（默认 false，需手动打开）+ 渠道级 `extra.auto_disable=false` 可再排除，两者都开才生效——关闭后该渠道失败不计连续失败、不冷却、不写 `disabled_by='auto'`（仍在候选池，失败照常记日志与故障转移；手动禁用仍优先）；关掉全局总开关会立即解除全部历史自动禁用状态。
- **Codex 渠道**：`kind='codex'` 走 OAuth（auth.json）→ Responses；出站默认按官方客户端做**指纹模拟**（UA/originator/session-id/thread-id/x-client-request-id/x-codex-window-id/x-codex-turn-metadata + body 补齐 client_metadata/include/prompt_cache_key/reasoning/parallel_tool_calls/tool_choice；用户 overrides 与入站既有值优先）；传输默认 `auto`（先 Responses WebSocket，握手/首事件失败回落 HTTP SSE，代理下自动只用 HTTP），可用上游 `extra.codex_transport`（auto/ws/http）与 `extra.codex_fingerprint`（false 关闭或对象覆盖）调整。服务端 compact（`/v1/responses/compact`，兼收单数拼写）为**直接转发**通道：不进 IR，候选限 codex/支持 responses 的上游，codex 仅 HTTP、body 只补 client_metadata，上游 404 故障转移、其余 4xx 原样回错（客户端自行回落本地压缩），日志 `protocol_in=openai_responses_compact`。
- **usage 口径**：四协议原始字段的缓存语义不同——Chat `prompt_tokens`、Responses/Codex `input_tokens`、Gemini `promptTokenCount` 含缓存命中，Anthropic `input_tokens` 不含 `cache_read`；入库统一归为「未缓存输入」（`usage_logs.prompt_tokens`），历史数据不回填；字段缺失 / cached 大于 prompt / 负值等脏数据一律钳制或忽略，不得 panic。
- **请求与响应保真**：流式 `id` 一律保真（透传、转换、非流式聚合均不改写）；**协议转换时非必要不加默认上限值**——不得擅自注入 `max_tokens` / `max_output_tokens` / `max_completion_tokens` / `maxOutputTokens` 等默认上限，只有目标协议语法强制必填（Anthropic `max_tokens`）时才允许沿用既有 65536 兜底并记录降级；渠道特有默认值必须由管理员显式配置，不得硬编码成新默认。两字段并存取 `max_completion_tokens`；Responses 输入中 assistant 只接受 `output_text`/`refusal`，user 用 `input_text`。
- **上游多根**：`base_url` 为主根，`extra.protocol_base_urls` 按协议覆盖、`extra.media_base_url` 为图像原生根、`extra.models_path` 为模型列表路径；URL 拼接统一走 `UpstreamRow` 的既有方法（如 `models_url()`），不在调用点手拼。
- **Anthropic 兼容根写到 `/v1`**：`endpoint_path` 只拼 `/messages`，故覆盖根须写到 `…/apps/anthropic/v1`（官方 SDK base_url 为 `…/apps/anthropic` + `/v1/messages`，两者等价）。
- **供应商地址不可跨套餐复用**：各 Token Plan 的 Base URL 独立——千帆 Token Plan 必须用订阅专属 Key（普通千帆 Key 会 401）、模型列表在 `/v1/models`；阿里百炼 Token Plan 仅华北 2 地域（国际站是另一套地址）。
- **上游余额只读**：`extra.balance` 配置 + `balance_key_enc` 独立凭证；`/api/upstreams/{id}/quota` GET 读缓存、POST `?force=true` 强制刷新；余额查询失败不写 `auth_state`、不熔断、不影响推理链路。

## 工作约定

- 文档与注释使用**中文**。
- 实现与设计文档冲突时先确认是改文档还是改实现，不擅自扩散改动范围。
- 前端 API 调用统一走 `apiBase()` 拼接前缀，不手写 `/api`（构建前自检脚本会拦截 `/api/api/...` 双拼，v0.3.1 事故）。
- 前端 secret 输入框（上游 API Key / 代理密码 / Token 等）必须带 `autocomplete="new-password"` 与 `data-lpignore`/`data-1p-ignore` 标记：浏览器自动填充会把管理后台登录密码写进 Key 框并在保存其它字段时静默覆盖（v0.3.2 事故，务必遵守）。
- 品牌标识统一用 `web/src/components/common/AppLogo.vue`（`size`/`monochrome`，颜色走 CSS 变量）；`web/public/logo.svg`、`logo-mono.svg`、`favicon.svg` 分别供彩色、黑白灰与站点图标使用，不引入外部字体/图片依赖。
- 增删 `usage_logs` / `media_tasks` 表列时，必须同步更新 `logging::LOG_COLS`+`LOG_ARRAY_TYPES`、`entities` 行结构与 `admin/logs.rs` 查询列（sqlx 运行时校验，编译期不检查）。
- **本文件会随仓库公开**：只写项目技术内容，不写部署环境细节（主机 / 宿主路径 / 端口映射 / 凭据 / 内网与代理信息）；这类信息写到 `.owc/memory.md`（已 gitignore，不随仓库发布）。

## 安全考虑

- 网关 Key：DB 只存 SHA-256 哈希 + 前 8 位前缀，完整 Key 仅创建时展示一次。
- 管理员密码 argon2；JWT 短期 access token；登录接口防爆破限速（默认 10 次/分钟）。
- 敏感字段（上游 api_key、余额查询凭证 balance_key、JWT secret、代理密码）落库前 AES-256-GCM 加密，密钥来自 env `NEXTAPI_SECRET_KEY`；导出/展示一律掩码，掩码值回传语义 = 保持原值；余额凭证接口只返回 `has_balance_key`。
- 脱敏：永不记录 `Authorization` / `x-api-key` / `x-goog-api-key` / `Cookie` / `Proxy-*`；debug 模式完整记录限 64KB 且强制脱敏，最长 1 小时自动过期。
- SSRF 防护：URL 导入/媒体下载默认仅 https、限制大小与超时、禁内网地址；代理连通性测试只允许固定探测地址白名单。
- 任务查询校验归属 Key（防跨 Key 遍历）；`/v1/upstream/*` 透传需 Key 显式授权。
- 生产环境 `admin_jwt_secret` 缺失且非 debug 模式拒绝启动（无 change-me 默认值）。

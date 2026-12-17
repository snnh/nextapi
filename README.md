<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="./web/public/logo-mono.svg">
    <img src="./web/public/logo.svg" alt="NextAPI" width="248">
  </picture>
  <p>自托管 LLM 网关，支持 OpenAI / Anthropic / Gemini 协议互转与成本统计</p>
  <p>
    <a href="https://github.com/snnh/nextapi/releases"><img src="https://img.shields.io/github/v/release/snnh/nextapi" alt="Release"></a>
    <a href="./LICENSE"><img src="https://img.shields.io/badge/license-Apache%202.0-blue" alt="License"></a>
    <img src="https://img.shields.io/badge/platform-Docker%20%7C%20Linux-informational" alt="Platform">
  </p>
  <p>
    <a href="#功能">功能</a> ·
    <a href="#截图">截图</a> ·
    <a href="#部署">部署</a> ·
    <a href="#调用方式">调用方式</a> ·
    <a href="#配置说明">配置说明</a> ·
    <a href="#从源码构建">源码构建</a>
  </p>
</div>

---

NextAPI 是一个面向个人自用的 LLM 网关。后端使用 Rust（axum）+ PostgreSQL，管理后台使用 Vue 3，通过 `rust-embed` 直接打进单个二进制。

客户端用 OpenAI（Chat Completions / Responses）、Anthropic Messages 或 Gemini 任一协议接入，网关按配置转发给不同上游。

> **定位说明**：只做自用网关和成本记录。不做用户注册、充值、余额扣费、兑换码、倍率体系等运营功能。

## 截图

页面数据均为测试环境生成的示例数据；界面支持浅色 / 深色 / 跟随系统、6 套主题色与 4 档显示大小，点击可查看原图。

**桌面端**

<p align="center">
  <a href="docs/screenshots/usage.png"><img src="docs/screenshots/usage.png" width="31%" alt="用量与日志"><br><sub>用量与日志</sub></a>
  <a href="docs/screenshots/request-logs.png"><img src="docs/screenshots/request-logs.png" width="31%" alt="请求日志"><br><sub>请求日志</sub></a>
  <a href="docs/screenshots/keys.png"><img src="docs/screenshots/keys.png" width="31%" alt="密钥"><br><sub>密钥管理</sub></a>
</p>
<p align="center">
  <a href="docs/screenshots/upstreams.png"><img src="docs/screenshots/upstreams.png" width="31%" alt="上游供应商"><br><sub>上游供应商</sub></a>
  <a href="docs/screenshots/routes.png"><img src="docs/screenshots/routes.png" width="31%" alt="模型路由"><br><sub>模型路由</sub></a>
  <a href="docs/screenshots/aliases.png"><img src="docs/screenshots/aliases.png" width="31%" alt="模型别名"><br><sub>模型别名</sub></a>
</p>
<p align="center">
  <a href="docs/screenshots/pricing.png"><img src="docs/screenshots/pricing.png" width="31%" alt="价格管理"><br><sub>价格管理</sub></a>
  <a href="docs/screenshots/settings.png"><img src="docs/screenshots/settings.png" width="31%" alt="运行参数"><br><sub>系统设置 · 运行参数</sub></a>
  <a href="docs/screenshots/appearance.png"><img src="docs/screenshots/appearance.png" width="31%" alt="外观设置"><br><sub>系统设置 · 外观</sub></a>
</p>
<p align="center">
  <a href="docs/screenshots/audit.png"><img src="docs/screenshots/audit.png" width="31%" alt="审计日志"><br><sub>系统设置 · 审计日志</sub></a>
  <a href="docs/screenshots/update.png"><img src="docs/screenshots/update.png" width="31%" alt="更新检查"><br><sub>系统设置 · 更新检查</sub></a>
  <a href="docs/screenshots/dark-usage.png"><img src="docs/screenshots/dark-usage.png" width="31%" alt="深色主题"><br><sub>深色主题示例（海蓝）</sub></a>
</p>

<details>
<summary>查看移动端截图（10 张）</summary>
<br>
<p align="center">
  <a href="docs/screenshots/mobile-usage.png"><img src="docs/screenshots/mobile-usage.png" width="180" alt="移动端用量"><br><sub>用量与日志</sub></a>
  <a href="docs/screenshots/mobile-logs.png"><img src="docs/screenshots/mobile-logs.png" width="180" alt="移动端请求日志"><br><sub>请求日志</sub></a>
  <a href="docs/screenshots/mobile-models.png"><img src="docs/screenshots/mobile-models.png" width="180" alt="移动端上游供应商"><br><sub>上游供应商</sub></a>
</p>
<p align="center">
  <a href="docs/screenshots/mobile-routes.png"><img src="docs/screenshots/mobile-routes.png" width="180" alt="移动端模型路由"><br><sub>模型路由</sub></a>
  <a href="docs/screenshots/mobile-aliases.png"><img src="docs/screenshots/mobile-aliases.png" width="180" alt="移动端模型别名"><br><sub>模型别名</sub></a>
  <a href="docs/screenshots/mobile-pricing.png"><img src="docs/screenshots/mobile-pricing.png" width="180" alt="移动端价格管理"><br><sub>价格管理</sub></a>
</p>
<p align="center">
  <a href="docs/screenshots/mobile-keys.png"><img src="docs/screenshots/mobile-keys.png" width="180" alt="移动端密钥"><br><sub>密钥管理</sub></a>
  <a href="docs/screenshots/mobile-settings-home.png"><img src="docs/screenshots/mobile-settings-home.png" width="180" alt="移动端设置首页"><br><sub>设置首页</sub></a>
  <a href="docs/screenshots/mobile-appearance.png"><img src="docs/screenshots/mobile-appearance.png" width="180" alt="移动端外观设置"><br><sub>外观设置</sub></a>
</p>
<p align="center">
  <a href="docs/screenshots/mobile-settings-runtime.png"><img src="docs/screenshots/mobile-settings-runtime.png" width="180" alt="移动端运行参数"><br><sub>运行参数</sub></a>
</p>
</details>

## 功能

**协议与路由**
- **四协议互转**：OpenAI Chat Completions、OpenAI Responses、Anthropic Messages、Gemini 两两转换；上游原生支持入口协议时直接透传，只改模型名和鉴权头。
- **路由与容灾**：支持 `*` 通配模型名、同优先级加权随机、失败重试与切换上游；熔断默认关闭，可在设置里按全局或单渠道开启。
- **生图接口**：统一提供 `/v1/images/generations`，兼容 OpenAI、Gemini 以及 Dashscope 的同步/异步接口。

**上游与账单**
- **渠道接入**：内置 18 个供应商预设，含百炼、千帆、火山、智谱、Kimi、MiniMax（含 Token Plan）、OpenRouter 等；支持 Codex OAuth（粘贴 `~/.codex/auth.json`，过期自动刷新）；支持拉取上游模型列表自动生成路由。
- **上游余额查询**：只读查看 DeepSeek、Kimi、OpenRouter、Zenmux、智谱 GLM、MiniMax Token Plan、OpenAI billing 兼容接口，以及阿里云百炼（含 Token Plan）、百度千帆（云账户余额，Token Plan 个人版额度无公开 API）、腾讯云 TokenHub（含 Token Plan）、火山方舟的余额/套餐，也支持自定义 HTTP 端点，详见 [`docs/upstream-balance.md`](./docs/upstream-balance.md)。
- **日志与计价**：支持分时段、分上下文长度阶梯计价，CNY / USD 双币种（汇率可手动改或从 ECB / Frankfurter 拉取），价格表可导入导出 JSON / XML；日志按 30 天分区存 PostgreSQL，不自动删，空间不够时在后台手动删旧分区；日志「连续浏览」单次最多加载 500 条，更大范围请用 CSV 导出。

**管理后台**
- **外观设置**：支持浅色 / 深色 / 跟随系统，6 套主题色（品牌绿 / 海蓝 / 靛紫 / 琥珀 / 玫红 / 青碧）与 4 档显示大小（90% / 100% / 110% / 120%），另提供 3 档界面密度；偏好仅保存在当前浏览器，首屏防闪烁。
- **响应式界面**：桌面侧栏 / 平板窄栏 / 手机底部导航；用量趋势与日志、模型接入四页签（上游 / 路由 / 别名 / 价格）、密钥与分组设置页均适配手机操作，支持深色模式与 reduced-motion。

**安全与运维**
- **Key 与限流**：网关 Key 按 SHA-256 存库，可单独限制 RPM、TPM、Token 和金额上限（TPM 为 60 秒近似滑窗：按 `max_tokens` 预占、实际 usage 回填）；后台登录支持防爆破限速、HttpOnly Cookie 和 TOTP 二次验证。
- **可观测**：带管理员 JWT 鉴权的 Prometheus `/metrics`、审计日志、日志 CSV 导出、按 Key 临时开启的脱敏抓包调试。
- **请求体与传输安全**：网关请求体遵循 `gateway.max_body_mb`（默认 100 MiB），管理接口 `/api/*` 独立限制 8 MiB；Codex WebSocket 仅允许 `wss://` 且握手前校验出站目标，配置代理时自动回落 HTTP。

## 部署

### Docker Compose（推荐，支持 `x86_64` / `arm64`）

需要 Docker 20.10+ 和 Compose v2，会一起拉起 PostgreSQL 16：

```sh
cp config.example.yaml config.yaml

# 建议写进 .env 固定下来
# POSTGRES_PASSWORD 为数据库密码（必填）
# NEXTAPI_SECRET_KEY 用于加密库里的上游 Key，更换后旧凭证将无法解密
export POSTGRES_PASSWORD=$(openssl rand -hex 24)
export NEXTAPI_SECRET_KEY=$(openssl rand -base64 48)
export NEXTAPI_ADMIN_JWT_SECRET=$(openssl rand -base64 48)

docker compose up -d

# 查看随机生成的初始管理员密码（首次登录后文件会自动删除）
docker compose exec nextapi cat /data/initial-admin-password.txt
```

启动后访问 `http://<主机IP>:3220`，用 `admin` 登录。升级直接执行 `docker compose pull && docker compose up -d`，数据库迁移会自动完成。

<details>
<summary>使用 <code>docker run</code>（复用已有 PostgreSQL 15+）</summary>

```sh
docker run -d --name nextapi --restart unless-stopped \
  -p 3220:3220 -v nextapi-data:/data \
  -e DATABASE_URL=postgres://user:pass@host:5432/nextapi \
  -e NEXTAPI_SECRET_KEY=$(openssl rand -base64 48) \
  -e NEXTAPI_ADMIN_JWT_SECRET=$(openssl rand -base64 48) \
  ghcr.io/snnh/nextapi:latest
```

</details>

### 首次使用

1. 登录后先在「系统设置」里修改初始密码，也可在「系统设置 → 外观」调整主题色与显示大小。
2. 到「模型接入 → 上游供应商」添加供应商和 API Key（Codex 粘贴 `auth.json`）。
3. 到「模型接入 → 模型路由」核对对外暴露的模型名映射，需要时在「别名」与「价格管理」补充。
4. 到「密钥」页新建一个网关 Key，即可开始调用。

## 调用方式

默认监听 `3220` 端口，所有协议共用同一个网关 Key：

| 协议 / 接口 | 路径 | 鉴权头 |
| :--- | :--- | :--- |
| OpenAI Chat | `POST /v1/chat/completions` | `Authorization: Bearer sk-...` |
| OpenAI Responses | `POST /v1/responses` | `Authorization: Bearer sk-...` |
| Anthropic Messages | `POST /v1/messages` | `x-api-key: sk-...` |
| Gemini | `POST /v1beta/models/{model}:generateContent` | `x-goog-api-key: sk-...` |
| 模型列表 | `GET /v1/models` | 上述任一 |
| 图片生成 | `POST /v1/images/generations`、`GET /v1/images/tasks/{id}` | 上述任一 |
| 按 Key 名单直连上游 | `POST /v1/upstream/{name}` | 上述任一 |

`/v1/upstream/{name}` 需要先在「密钥 → 透传授权」打开开关并填入上游名；请求体协议按结构推断
（Chat / Responses / Anthropic / Gemini），`model` 原样发给上游，不查模型路由。Gemini 用
`?model=` 指定路径模型；其它协议 body 缺 model 时也会用该参数补入。body 结构有歧义时可用
`?protocol=anthropic` 等显式指定。codex / devin
渠道有专用 OAuth/Connect 形态，不走此入口。直连请求仍计入 Key 的模型白名单、RPM/TPM、配额、
日志与指标。

**OpenAI**

```bash
curl http://localhost:3220/v1/chat/completions \
  -H "Authorization: Bearer sk-your-key" \
  -H "Content-Type: application/json" \
  -d '{"model":"gpt-4o","messages":[{"role":"user","content":"你好"}]}'
```

**Anthropic**

```bash
curl http://localhost:3220/v1/messages \
  -H "x-api-key: sk-your-key" \
  -H "anthropic-version: 2023-06-01" \
  -H "Content-Type: application/json" \
  -d '{"model":"claude-3-5-sonnet","max_tokens":1024,"messages":[{"role":"user","content":"你好"}]}'
```

**Gemini**

```bash
curl http://localhost:3220/v1beta/models/gemini-1.5-pro:generateContent \
  -H "x-goog-api-key: sk-your-key" \
  -H "Content-Type: application/json" \
  -d '{"contents":[{"parts":[{"text":"你好"}]}]}'
```

## 配置说明

默认读取 `./config.yaml`（可通过 `NEXTAPI_CONFIG` 指定路径），完整字段见 [`config.example.yaml`](./config.example.yaml)。

### 生效规则

- **运行参数（`hot`）**：支持文件热重载；在后台 UI 里改过的项以后台为准，不会被文件覆盖。
- **启动参数（`server.*`、`database.url`）**：需重启生效，优先级 `环境变量 > UI > YAML`。
- **启动类运行参数（`gateway.max_body_mb`、`gateway.log_async`、`gateway.log_queue_capacity`、`gateway.log_wal_dir`、`gateway.log_wal_file_max_mb`、`gateway.log_partition_days`）**：虽位于 `hot` 配置，但只在进程启动阶段固化生效；后台会标注「需重启」，优先级 `UI > YAML`。
- **种子数据（`seed`）**：`admin` / `proxies` / `fx_rates` 只在空库首次启动时导入，之后全以后台为准；上游、路由与价格在后台维护。
- **`NEXTAPI_SECRET_KEY`**：只认环境变量。

### 常用环境变量

| 变量 | 说明 |
| :--- | :--- |
| `NEXTAPI_SECRET_KEY` | 加密上游 Key、OAuth Token、代理密码的密钥（AES-256-GCM），生产必填 |
| `NEXTAPI_ADMIN_JWT_SECRET` | 管理后台 JWT 签名密钥 |
| `NEXTAPI_LISTEN` / `DATABASE_URL` | 覆盖监听地址和数据库连接串 |
| `NEXTAPI_ADMIN_INITIAL_PASSWORD` | 指定初始管理员密码；不填则随机生成写入文件 |
| `NEXTAPI_INITIAL_PASSWORD_FILE` | 初始密码文件路径（Docker 默认 `/data/initial-admin-password.txt`） |
| `NEXTAPI_CORS_ORIGINS` | 跨域控制台来源（逗号分隔）；默认同源，跨域还需 `cookie_same_site: none` |
| `NEXTAPI_COOKIE_SAME_SITE` | 管理会话 Cookie 策略：`strict`（默认）/ `lax` / `none` |

## 运行说明

- **内存**：空载进程 RSS 在 20 MB 左右；跑久了或处理大请求体后 glibc 会缓存堆内存（v0.4.0 已加登录后和定时 `malloc_trim`），建议给容器留 **512 MiB**。
- **磁盘**：预留 500 MiB 以上，主要增长在 PostgreSQL 的请求日志；数据分别存在 `pgdata`（数据库）和 `nextapi-data`（WAL 与运行期文件）两个卷里。
- **异步记账**：日志和计价走旁路批量写库，队列满了会先写本地 WAL 文件再补发，不拖慢主请求。
- **浏览器**：后台支持 Chrome / Edge 111+、Firefox 113+，移动端可正常操作。

## 从源码构建

需要 Rust stable、Node.js ≥ 20（仅构建前端需要，运行期不依赖）和 PostgreSQL 15+：

```sh
cd web && npm install && npm run build
cargo build --release
cargo test
```

> `cargo build` 编译期会直接打包 `web/dist`，改过前端必须先执行 `npm run build`。

## 其他文档

| 文档 | 说明 |
| :--- | :--- |
| [`config.example.yaml`](./config.example.yaml) | 完整配置项与默认值 |
| [`docs/protocol-matrix.md`](./docs/protocol-matrix.md) | 四协议转换能力对照表 |
| [`docs/reverse-proxy.md`](./docs/reverse-proxy.md) | 反向代理与子路径部署 |
| [`docs/upstream-balance.md`](./docs/upstream-balance.md) | 上游余额监控配置 |
| [`CHANGELOG.md`](./CHANGELOG.md) | 更新日志 |
| [`AGENTS.md`](./AGENTS.md) | 开发约定 |

## 赞助

如果项目对你有帮助，欢迎赞赏支持：

<p>
  <img src="https://raw.githubusercontent.com/snnh/openwebcode/refs/heads/main/assets/donate-wechat.png" alt="微信赞赏码" width="220">
</p>

## License

[Apache-2.0](./LICENSE)

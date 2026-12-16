# 上游余额/额度监控

NextAPI 支持查询上游供应商的账户余额或套餐额度，并在管理后台展示最近一次快照。该功能是**只读监控**：不引入用户余额、充值、扣费、账单或套餐售卖语义。

## 支持范围

| 适配器 | 取数接口 | 凭证 | 说明 |
|---|---|---|---|
| `deepseek` | `/user/balance` | 推理 Key 或独立 Key | 支持多币种余额、赠送/充值明细 |
| `kimi` | `/v1/users/me/balance` | 推理 Key 或独立 Key | CNY 可用、代金券、现金余额 |
| `openrouter` | `/api/v1/credits` | Management Key | 普通推理 Key 会 403 |
| `zenmux` | `/api/v1/management/payg/balance` | Management Key | 普通推理 Key 会 403 |
| `openai_billing` | `/dashboard/billing/subscription` + `/usage` | 推理 Key 或独立 Key | 面向 OneAPI/NewAPI 等兼容中转站；官方 OpenAI billing 已废弃 |
| `zhipu` | `/api/monitor/usage/quota/limit` | 推理 Key（裸 `Authorization`） | 实验性契约，面向 GLM Coding Plan；失败只提示，不影响渠道 |
| `minimax` | `/v1/token_plan/remains` | Token Plan 订阅 Key（`sk-cp-`） | 5 小时 / 周窗口；按量计费 API Key 不支持 |
| `aliyun` | BSS `QueryAccountBalance` | AccessKey ID + Secret | 阿里云账户余额；现金/信控/限额明细 |
| `aliyun_tokenplan` | ModelStudio `/tokenplan/subscription/stats` | AccessKey ID + Secret | 阿里云 Token Plan 席位与 Credits |
| `baidu` | `billing.baidubce.com/v1/finance/cash/balance` | AccessKey ID + SecretAccessKey | 百度智能云账户现金余额；Token Plan 个人版套餐额度无公开 API |
| `tencent` | `DescribeAccountBalance`（billing） | SecretId + SecretKey | 腾讯云账户余额（分转元）及账户明细 |
| `tencent_tokenplan` | `DescribeTokenPlanPersonalPackage`（tokenhub） | SecretId + SecretKey + Region | 腾讯云个人版 Token Plan Credits 与周期；默认 `ap-guangzhou` |
| `volcengine` | `QueryBalanceAcct`（billing） | Access Key ID + Secret Access Key | 火山引擎云账户可用余额；需 `billing:QueryBalanceAcct` |
| `custom` | 自定义 GET URL | 独立 Key / 推理 Key / 匿名 | 金额 + 币种必填，可选总额/已用/重置 |

`auto`（默认）识别 `kind` 为 `deepseek` / `kimi` / `moonshot` / `openrouter` / `zenmux` / `zhipu` 的渠道，以及内置预设的云厂商渠道：`aliyun`、`baidu`、`tencent`、`volcano`。其中 `aliyun` / `tencent` 会按 `base_url` 是否含 `token-plan` / `tokenplan` / `/plan/` 区分普通账户余额与 Token Plan 适配器。MiniMax 按 Key 类型区分，不走 auto 猜测：Token Plan 预设显式写入 `adapter: "minimax"`，按量计费预设显式写入 `adapter: "off"`，避免用普通 API Key 误探测。OpenAI billing 与自定义端点需要在渠道表单中显式选择。

MiniMax Token Plan 返回 `model_remains[]`，网关按模型生成 5 小时 / 周窗口。
`current_interval_usage_count` / `current_weekly_usage_count` 虽然名为 usage，实际表示
**剩余量**；网关优先使用 `*_remaining_percent`，缺失时按 `(total - remaining) / total`
计算已用比例。按量计费 Key 调用该接口会返回业务错误。

### 百度千帆 Token Plan 额度说明

- **个人版**：官方未提供 API Key / AK-SK 可调的额度查询接口，套餐剩余额度只在控制台
  「我的订阅」展示。控制台内部只读接口
  `GET https://console.bce.baidu.com/api/qianfan/charge/tokenPlanPersonal/resource`
  需要登录态 `Cookie` 与 `X-Requested-With: XMLHttpRequest`，使用 Token Plan API Key
  访问会 302 跳转登录页；返回按 `billingMode`（`credit` / `token`）提供
  `usedCredits` / `totalCredits` 或 `usedTokens` / `totalTokens`。为保持现有云凭证
  模型与接口稳定性，本功能不内置 Cookie 抓取，`qianfan` / `qianfan_tokenplan` 预设
  当前仅支持 `baidu` 云账户现金余额查询。
- **企业版**：官方文档提供基于团队管理员 API Key 的席位接口
  `POST https://api.baiduqianfan.ai/v2/overseas/team/tokenplan?Action=DescribeSeats`
  与 `Action=DescribeTeamSeatUsageDetail`；席位列表返回 `seatCreditsTotal` /
  `seatCreditsUsed`，但属于团队/席位管理接口（文档为海外域名，国内站对应接口未确认），
  当前未接入。

## 配置

非敏感配置保存在 `upstreams.extra.balance`。独立查询凭证保存在加密列 `upstreams.balance_key_enc`，留空时回退渠道推理 Key。

```json
{
  "adapter": "custom",
  "url": "/api/user/self",
  "header": "Authorization",
  "prefix": "Bearer ",
  "amount_path": "data.balance",
  "currency": "CNY",
  "currency_path": "data.currency",
  "total_path": "data.total",
  "used_path": "data.used",
  "reset_at_path": "data.reset_at"
}
```

自定义端点字段：

| 字段 | 必填 | 说明 |
|---|---|---|
| `adapter` | 是 | `auto` / `off` / 具体适配器（含云厂商适配器）/ `openai_billing` / `custom` |
| `access_key_id` | 云厂商必填 | 阿里云 AccessKey ID / 腾讯云 SecretId / 百度 AccessKey ID / 火山引擎 Access Key ID（非敏感） |
| `region` | 否 | 腾讯云 Token Plan 地域：`ap-guangzhou`（默认）或 `ap-singapore` |
| `url` | custom 必填 | 以 `/` 开头拼到渠道 origin；否则拼到 `base_url`；绝对地址仅允许公网 HTTPS |
| `header` | 否 | 鉴权 Header 名；留空表示匿名请求 |
| `prefix` | 否 | Header 值前缀，默认 `Bearer `；留空表示直接使用凭证 |
| `amount_path` | custom 必填 | 余额字段点路径，如 `data.balance`、`data.items.0.balance` |
| `currency` | 二选一 | 固定币种，如 `CNY` |
| `currency_path` | 二选一 | 币种字段点路径 |
| `total_path` / `used_path` | 否 | 总额/已用字段路径 |
| `reset_at_path` | 否 | 重置时间路径，支持 epoch 秒/毫秒或 RFC 3339 字符串 |

配置在创建/更新渠道时校验；非法配置返回 400。`adapter: "off"` 可显式关闭某个渠道的余额查询。

### 凭证

- 独立凭证通过渠道表单的「查询凭证 / AccessKey Secret / SecretKey」填写，AES-256-GCM 加密后落库，接口只返回 `has_balance_key`，不回传明文或密文。
- 留空时回退推理 Key；OpenRouter / Zenmux 必须单独填写 Management Key。
- **云厂商适配器不回退推理 API Key**：`balance_key_enc` 存 AccessKey Secret / SecretAccessKey / SecretKey，`extra.balance.access_key_id` 存 AccessKey ID / SecretId；两者任一缺失都会探测失败并提示。
- 云厂商建议使用只读权限子账号：阿里云 RAM 账单只读、百度财务只读、腾讯云 CAM 财务只读、火山引擎 IAM 仅授予 `billing:QueryBalanceAcct`。云厂商 API 调用固定走官方接口地址，仍遵守渠道代理与 netguard 校验。
- 编辑时留空保持原值，显式「清除凭证」才会删除。
- 余额查询鉴权失败只返回错误，不写 `auth_state`、不触发熔断、不影响推理流量。

## API

```http
GET  /api/upstreams/{id}/quota
POST /api/upstreams/{id}/quota
POST /api/upstreams/{id}/quota?force=true
```

- `GET`：读取最近一次快照。
- `POST`：默认在 5 分钟缓存内复用；`force=true` 跳过缓存实时查询（管理后台「立即探测」使用该模式）。
- 失败统一返回 HTTP 200 + `ok:false` + `error`，与现有连通性测试风格一致。
- `supported` / `adapter` / `reason` 用于前端入口与诊断。

```json
{
  "ok": true,
  "probed": true,
  "cached": false,
  "status": 200,
  "latency_ms": 120,
  "adapter": "deepseek",
  "quota": {
    "kind": "balance",
    "adapter": "deepseek",
    "source": "probe",
    "captured_at": 1760000000,
    "balances": [
      {
        "currency": "CNY",
        "available": "110.00",
        "total": "110.00",
        "used": "0.00"
      }
    ],
    "details": [
      { "label": "赠送余额", "value": "10.00", "currency": "CNY" }
    ]
  }
}
```

`kind:"balance"` 是通用适配器快照结构：

- `balances[]`：币种、可用/总额/已用（十进制字符串）
- `windows[]`：窗口名称、已用/剩余百分比、重置时间（智谱、MiniMax Token Plan 等套餐额度）
- `details[]`：赠送、充值、软限额等补充明细
- `plan`：套餐等级（如智谱返回）

codex / devin 的旧快照结构保持不变；渠道列表与弹窗按 `kind` 分支渲染。

## 前端

- 渠道表单新增「余额/额度」分组：适配器、自定义端点、字段映射、查询凭证；云厂商适配器显示 AccessKey ID / SecretId、Secret 与腾讯云地域。
- 「额度」弹窗扩展为「余额/额度」，展示金额卡片、进度窗口、明细与快照时间；MiniMax Token Plan 展示 5 小时与周窗口；腾讯云 Token Plan 显示 Credits 与周期/到期信息，阿里云 Token Plan 显示席位与 Credits。
- 渠道列表显示最近快照摘要：金额优先、多币种并列；无金额时显示窗口百分比；超过 24 小时灰显。

## 安全与限制

- 自定义绝对 URL 仅允许 HTTPS，探测时经 netguard 做内网/元数据拦截与 DNS 钉住；禁止重定向。
- 响应体限制 256 KB，请求超时 10 秒；凭证不进入日志或 API 响应。
- 自定义端点只支持 GET，不支持任意 Header 或请求体；复杂场景请使用兼容的查询网关。
- 智谱接口为实验性契约，可能随上游变更失效。
- 云厂商适配器只查询官方云账户/Token Plan 接口，接口变更或权限不足时只返回错误提示；云凭证不会被发送给上游推理地址。
- 本功能仍不包含 Anthropic / Google Gemini 的订阅额度（需要 OAuth 或云计费凭证）、智谱钱包余额（非公开契约）、百度千帆 Token Plan 个人版套餐额度（仅控制台登录态可查，无公开 API）与 Token Plan 企业版席位接口（团队管理 API，未确认国内站入口），以及 OpenAI 官方余额（billing 已废弃，保留 `openai_billing` 兼容适配器）。

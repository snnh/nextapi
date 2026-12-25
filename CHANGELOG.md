# Changelog

## [0.6.7] - 2026-12-26

### Fixed
- **用量页移动端**：筛选条改为显式网格布局，重置 / 收起按钮回到首行并消除横向溢出；
  趋势图移动端图例截断、图例与纵轴名称冲突、tooltip 左侧裁切与说明文字换行修复；
  日志筛选计数在手机端补回，吸顶工具条两侧不再露出内容缝隙；日志与维度明细表在
  320px 下不再内部横向滚动，统计粒度与更新时间在手机端恢复可见。
- **价格管理**：修复卡片头部模型名与上游名错位、长模型名换行与长上游名省略；折叠规则
  区改为透明背景，与浅底卡片融合；未定价刷新按钮补 aria-label / title 与图标宽度；
  价格规则桌面空态补「按模型定价 / 高级规则」入口；移动端工具栏对齐与刷新按钮居中。
- **密钥与表单**：Keys 勾选列样式移入 scoped 并修正作用域，窄屏操作列改为图标按钮，
  320px 列表表格不再溢出；分页与空态间距统一；手机卡片指标允许换行展示完整值；
  手机长表单弹窗高度上限、全屏抽屉圆角、下拉菜单 40px 触控高度修复。
- **登录与设置**：登录页主题按钮不再遮挡卡片；设置首页窄屏补分组标题、neutral 状态
  去掉误用的浅绿胶囊底、箭头对比度提升；运行参数保存条适配左右安全区与换行高度；
  导入报告统计条改网格、系统信息最近错误改为手机卡片。
- **通用组件与主题**：日志卡片去除嵌套按钮语义；空态隐藏分页器；HelpTip 带标签形态
  补 40px 触控区；分页总数增加千分位；深色主题提高 surface/subtle 层级并补表头分隔线。

### Changed
- **视觉一致性**：移动端日志、价格、路由、别名、上游卡片统一为浅底无阴影配方与
  统一间距；卡片头内边距统一；底部导航改为按菜单数量动态分列，激活态不再因字重
  变化导致标签抖动；移动端趋势图图例缩小字号并强化翻页指示。
- **文档**：更新 README 截图与界面预览，修复三列截图网格排版错位。

## [0.6.6] - 2026-12-17

### Added
- **外观设置**：系统设置新增「外观」分类（`/settings?tab=appearance`），顶栏主题菜单也提供
  快捷入口；支持主题模式、主题色（品牌绿 / 海蓝 / 靛紫 / 琥珀 / 玫红 / 青碧 6 套预设）、
  显示大小（小 90% / 标准 100% / 大 110% / 特大 120%）、界面密度、实时效果预览与恢复默认。
  主题色成对覆盖浅 / 深色 token 并同步 Element Plus 主色与图表主色；显示大小只缩放字号，
  与界面密度正交；所有外观偏好仅存本机 `localStorage`，首屏内联脚本防闪烁。
- **模型接入交互**：顶部四页签（全宽分段导航、吸顶、手机短标签）；上游编辑支持查看 / 移除
  已配置模型、排除与恢复自动同步模型；路由表单支持通配原样转发与可选的「对外模型名 →
  上游模型」改写；别名表单支持直接选择或输入实际模型。

### Changed
- **模型路由表单**：默认原样转发（上游模型可留空，仅在填写且与对外模型名不同时写入
  `override_model`）；「刷新模型列表」仅在用户点击时实时拉取，不再在打开弹窗或切换上游时
  自动请求供应商；切换上游会清理在新上游不存在的旧模型名；对外模型名恢复 `*` 通配说明。
- **上游模型操作**：移除 / 恢复模型只更新排除名单，不再顺带保存名称 / Base URL / 同步策略
  等未保存字段；有未保存修改时明确提示；模型路由页存在未保存草稿时阻止外部改动线上路由，
  操作成功后面板自动刷新。
- **全站视觉与移动端**：统一圆角、控件高度、页边距、卡片、表单与页签规范；补全
  `viewport-fit=cover` 安全区（顶栏 / 页面左右 / 底部导航）；移动端触控目标统一 40px；
  收紧模型页与用量筛选区顶部密度；修正手机卡片内边距为 16px；深色/浅色及密度默认值口径统一。
- **对比度与可访问性**：加深交互控件边界 `--nx-border-control`；图标字号设置下限避免
  紧凑 + 小字号时过小；读屏播报主题色 / 显示大小切换结果；运行参数保存栏 live region
  不再包裹按钮。

### Fixed
- **模型列表状态标注**：与真实路由语义对齐——只统计启用路由、透传路由按 `pattern_matches`
  匹配通配、同上游同时存在手动 / 自动路由时优先手动，修复改名 / 通配 / 禁用路由误标。
- **模型列表与别名**：兼容历史对象形态 `models_cache`（`[{name}]` / `[{id}]`）并在 API 层
  归一化；别名弹窗模型列表加载失败时显示错误与重试，不再误报「暂无可用模型」。
- **设置页与导航**：同路由仅 query 变化（浏览器前进后退、顶栏「外观设置」）也触发运行参数
  未保存确认；窄屏设置首页切到详情不再空白；登录页隐藏外观入口，跨页跳转不再携带来源页
  查询参数。
- **其他交互修复**：模型接入页签未挂载面板不再输出悬空 `aria-controls`、重复点击当前页签
  可清联动上下文；手机筛选默认收起时不再渲染隐藏面板 DOM；价格试算预览卡吸顶避让模型页签；
  手机分页每页条数触控高度补齐；模型调用示例对模型名做 JSON + shell 单引号转义；规则表单
  分区导航底部间距恢复。

## [0.6.5] - 2026-12-16

### Added
- **预设渠道余额/额度查询扩展**：为已有内置预设补充云厂商余额/额度只读监控。
  阿里云百炼（BSS 账户余额）、阿里云 Token Plan（席位与 Credits）、百度千帆（财务中心
  现金余额）、腾讯云 TokenHub（费用中心账户余额）、腾讯云 Token Plan（个人版 Credits）
  与火山方舟（费用中心可用余额）。云厂商使用 AK/SK 或 SecretId/SecretKey 签名，独立
  Secret 仍存 `balance_key_enc`，AccessKey ID / SecretId 与腾讯云地域存
  `extra.balance`；不回退推理 API Key，失败仍只提示、不熔断。
- **上游余额查询表单提示**：渠道表单按云厂商显示 AK/SK 字段与最小权限提示，额度弹窗补充
  各云厂商探测说明。
- **文档补充**：说明百度千帆 Token Plan 个人版额度无公开 API（仅控制台登录态可查），
  企业版席位接口为团队管理 API 且当前未接入；百度预设仅查询云账户现金余额。
- **模型接入跨子页联动**：模型接入改为顶部页签直达上游 / 路由 / 别名 / 价格管理；
  上游标签、价格标签、别名数量与详情抽屉操作可带着当前模型或上游上下文跳转，路由新增
  自动预填当前模型与上游，价格规则支持一键打开按模型定价并预填参数；支持
  `model` / `upstream` / `mode` / `sub` / `edit` / `new` 查询参数深链与上下文清除。

### Changed
- **Codex WebSocket 出站安全**：WS 传输仅允许 `wss://`，握手前经出站校验（禁内网/保留
  地址、DNS 解析复核并钉住解析结果）后再建连；上游配置代理时该渠道回落 HTTP，显式
  `ws` 传输时记录告警。HTTP 传输仍受原有出站策略约束。
- **设置页重启标识补全**：`gateway.max_body_mb`、`gateway.log_async`、
  `gateway.log_queue_capacity`、`gateway.log_wal_dir`、`gateway.log_wal_file_max_mb`、
  `gateway.log_partition_days` 在设置接口统一标记 `restart_required=true`，与后台
  「需重启」提示一致。
- **请求体上限分层**：管理接口 `/api/*` 独立限制 8 MiB（价格表导入同上限），不再继承
  网关 `gateway.max_body_mb` 的 100 MiB 大请求体上限；网关请求上限不变。
- **日志连续浏览上限**：请求日志「连续浏览」单次最多加载 500 条，达到上限后提示缩小
  筛选范围或使用 CSV 导出，避免长列表持续追加造成 DOM/内存膨胀。
- **管理会话校验缓存**：`session_version` 增加 5 秒进程内缓存；本地登出、改密、TOTP
  启用/禁用立即失效，外部实例变更最长 5 秒生效。
- **模型接入编辑体验**：路由新建 / 编辑改为右侧分区抽屉（带锚点导航与脏表单守卫）；
  未保存改动独立为提示条；价格规则重复主按钮降级为文字操作；上游桌面宽度恢复凭证 /
  代理列；模型接入移除左侧二级导航卡片。
- **全站视觉细节**：页面说明文字对比度与行高提升、表格行内链接按钮单行省略、空态标题
  与密钥分组标题字重 / 字号统一。

### Performance
- **网关请求热路径**：快照实体与集合 Arc 化、上游协议/覆盖/参数派生数据在加载期预解析、
  路由精确 pattern 哈希索引（仅通配路由扫描）、纯透传复用原始请求字节（免 Value 克隆与
  二次序列化）、代理 URL 摘要预计算与连接池命中免构造 Proxy、直连客户端无锁复用。
- **流式与日志**：SSE usage 改为增量累计，不再保留整段响应文本再回扫；流式模型名改写
  未变化时免重新序列化；WAL 重放逐行流式分批入库、坏行流式转存；CSV 导出改为有界
  channel 分块响应；日志 writer 批量刷新不再克隆整份热配置；幂等指纹流式哈希。
- **并发与数据库**：用量上限缓存增加按 Key single-flight；成本配额缺失核查与
  `quota_usage` 查询合并为单次往返；媒体任务轮询改为 keyset 分批（每轮最多 5 批）；
  模型同步托管路由删除/新增改为批量 `ANY`/`UNNEST` SQL；快照加载瞬时失败自动重试。
- **前端**：Element Plus 改为按组件 JS 注册 + 按需样式（入口 JS 约 1.15 MB → 788 KB，
  CSS 约 390 KB → 303 KB）；用量趋势图进入视口附近后才加载 ECharts chunk；列显隐偏好
  抽取公共 `usePersistedColumns`，去掉字符串数组上的不必要深度监听。

### Fixed
- **登录 CPU/内存 DoS**：username 失败桶预检提前到 Argon2 校验之前，超限请求不再执行
  高成本密码哈希；IP 桶仍在密码校验前执行。
- **SSE 内存上限**：单行缓冲（1 MiB）与单事件 data 总字节（8 MiB）均有上限，超限事件
  丢弃并跳过到事件结束，避免无空行长流导致内存无限增长。
- **跨协议工具链**：Gemini `functionCall` 合成 id 按请求级登记表与 `functionResponse`
  配对，修复跨 content 工具调用链断裂。
- **上游响应体上限**：Devin/余额等非流式读取统一走带字节上限的读取函数。
- **成本配额一致性**：成本缺失 fail-closed 核查与用量查询合并为单次查询，避免两个快照
  间的竞态与额外 DB 往返。
- 修复请求日志快捷筛选、路由列表加载异常时 loading 状态无法结束的问题。
- 修复模型接入联动上下文在手动切换页签 / 筛选后残留、上游状态筛选被列表刷新重置、
  上游列表缓存过期时按模型定价弹窗不打开，以及 override 实际模型名筛不出模型总览的问题。

## [0.6.4] - 2026-12-08

### Added
- **按 Key 名单直连上游**：新增 `POST /v1/upstream/{name}`，支持标准 JSON 上游的
  Chat / Responses / Anthropic / Gemini 协议推断与 `?protocol=` 显式指定；Gemini 可用
  `?model=` 指定路径模型。仍执行 Key 模型白名单、RPM/TPM、配额、熔断与凭证失效隔离。
- **全部时间与近一年**：用量统计/日志新增「全部时间」「近一年」预设；全部时间使用
  `all=1` 显式全量查询，不再退化为当天。
- **跨域部署配置**：新增 `server.cors_origins`、`server.cookie_same_site` 及对应环境变量，
  支持控制台与 API 分离部署。
- **Key 限流清空**：RPM/TPM 等可空字段支持显式清空，编辑时清空输入即可移除限制。

### Changed
- **TPM 改为 60 秒滑动窗口**：请求前按 `max_tokens` 预占，完成后按实际 usage 结算；
  未传 `max_tokens` 时按窗口已完成用量拦截，并在界面与文档中明确为近似限额。
- **FX / 媒体轮询热配置**：常驻监督循环每轮重读配置，关闭后可重新开启，无需重启。
- **日志筛选收敛**：时间、模型、Key、上游、结果、流式、降级统一在页面顶部筛选条设置，
  日志段只保留精确状态码 / request_id 等专属条件。
- **清理死配置**：移除未使用的 `fx_auto_fetch.cache_ttl_minutes` 与未实现的 YAML 种子字段。

### Fixed
- 修复今日范围结束时间冻结、分享链接刷新后变成自定义区间的问题。
- 修复上游非流式响应体无上限、错误响应体可能被完整读入内存的问题（成功体 64 MiB，
  错误体 2 KiB 前缀）。
- 修复重启后 `upstreams.extra.auth_state` 残留导致后台误报凭证失效。
- 修复 Key/上游变更后用量筛选下拉不刷新、用量页防抖定时器卸载未清理。
- 修复 `X-Forwarded-Proto` 在非可信对端下被采信的问题；仅可信代理对端参与 Cookie
  `Secure` 判定。
- 修复用量页日志快捷筛选与顶部筛选重复、筛选条件单例状态易误解的问题。

## [0.6.3] - 2026-12-05

### Added
- **MiniMax / MiniMax Token Plan 预设**：新增两个内置上游预设，均支持 OpenAI Chat、
  OpenAI Responses 与 Anthropic 三种协议。Chat 端点自动把已弃用的 `max_tokens`
  改投 `max_completion_tokens`；M4/M3.1 的思考块统一归一为 `adaptive`（Anthropic 的
  `enabled` 形状不兼容），M3 保留 `disabled` 以支持关闭思考，`effort=none` 自动删除。
  Token Plan 预设使用订阅 Key（`sk-cp-` 开头），与按量计费 Key 不通用。
- **MiniMax Token Plan 额度探测**：新增 `minimax` 余额适配器，读取
  `/v1/token_plan/remains` 的 5 小时 / 周窗口；Token Plan 预设自动启用，按量计费
  预设显式关闭，避免普通 API Key 误探测。
- **上游类型选项补全**：编辑界面的「类型」下拉加入 `minimax` 与 `google`，
  与内置预设的 `kind` 对齐。

## [0.6.2] - 2026-12-02

### Added
- **上游参数 `mid_conversation_system`**：Anthropic 目标渠道可声明是否支持
  `messages[role=system]`。默认/`true` 保留消息级 system；`false` 时网关在透传与
  协议转换两条路径都把消息级 system 折叠到顶层 `system` 并记录降级，兼容只接受
  user/assistant 的 Anthropic 兼容渠道；支持 `by_model` 按模型覆盖。

### Changed
- **模型接入界面文案统一**：路由、上游、别名与价格页的空态、提示和表单文案统一术语，
  减少实现细节；供应商预设描述同步精简。

### Fixed
- **instructions-only 转换与空白处理**：仅 Chat/Responses 目标允许只带 `instructions`
  的请求；Anthropic/Gemini 目标在网关侧直接返回 400，避免生成空 `messages` /
  `contents` 后由上游兜底报错。空白 `instructions` 按无内容处理。
- **DeepSeek 延迟加载 / 工具追加透传**：Anthropic `defer_loading`、消息级
  `tool_addition` / `tool_removal`、`tool_result.content` 内的 `tool_reference`，以及
  Responses `tool_search_output` 均按协议私有工具扩展识别；命中时只选择支持入口协议
  的上游并原样透传，不再被跨协议转换丢弃。`mid_conversation_system=false` 的兼容
  折叠会显式记录 `mid_conversation_tool_changes` 降级，提示工具追加块无法折叠。
- **协议转换保留消息级 system / developer 位置**：Anthropic `messages[role=system]`
  不再被当作未知角色降级为 user，也不再被合并进顶层 `system`；合法的
  mid-conversation system 原位输出，位置不满足 Anthropic 规则时回退到顶层并记降级。
  Responses `input[role=developer/system]` 转 Anthropic 时同样保留位置。
- **OpenAI Responses 顶层 `instructions` 单独保存**：不再与 input 里的
  developer/system 消息合并到最前。转 Anthropic 时在位置允许的情况下追加为
  末尾 `role:system`，转 Chat 时追加为末尾 system；Gemini 或末尾为 assistant
  时合并到顶层并记降级。修复 GPT-6.2+ 的 instructions 追加语义在协议转换中丢失。

## [0.6.1] - 2026-12-01

### Changed
- **管理后台列表支持卡片 / 列表切换**：密钥、上游、模型路由（模型/路由视图）、模型别名、
  价格规则、请求日志、代理、审计日志与汇率列表均可切换；每个列表独立记住选择。
  手机默认卡片、宽屏默认列表，手动选择优先于断点；桌面卡片模式使用两列网格。
- **移动端列表可读性**：列表视图按屏幕收列，日志把时间/上游/成本折入模型列，密钥/路由/
  别名/代理/审计/汇率在 320px 下无横向滚动。
- **顶栏与设置页**：窄屏子页统一由顶栏显示页名、返回与说明；设置详情移除重复的全局刷新条，
  页级刷新改名为「刷新设置」，与面板内刷新区分作用域。
- **密钥页重构**：概览筛选、卡片列表、列表视图与创建/编辑弹窗统一圆角卡片与信息层级。
- **上游表单**：协议选择前移到基础区，分协议地址按已选协议展示；新建时模型/路由提示并入
  基础区；点击「余额/额度」「高级」锚点会自动展开对应折叠区。
- **登录页与表单弹窗**：登录页响应式留白与卡片层级调整；价格、规则、上游弹窗统一顶部标签、
  分区导航与移动端布局。
- **移动端底部导航**：改为不透明背景，长列表滚动时不再透出下层内容。
- **用量页**：筛选条在手机端收起为预设 + 条件数，指标卡在 320px 下保持完整数值；
  日志列选择器与卡片/列表切换共用表格头部。

### Docs
- 隐私检查后，将反向代理文档示例中的具体私网段替换为通用私有网段。

## [0.6.0] - 2026-12-01

### Upgrade Notes
- 生产环境 `server.admin_jwt_secret` / `NEXTAPI_ADMIN_JWT_SECRET` 必须至少 32 字节，
  否则启动失败；旧的短密钥请用 `openssl rand -base64 48` 重新生成。
- HTTPS 反向代理必须传递 `X-Forwarded-Proto: https`，否则会话 Cookie 不会带 `Secure`；
  建议同时配置 `server.trusted_proxies`，让登录限速与审计使用真实客户端 IP。
- `media_download.enabled` 现在同时控制请求侧 URL→Gemini inlineData；仍默认关闭，
  未开启时跨协议转 Gemini 会降级丢弃 URL 图片（日志 `degraded` 可见）。
- 浏览器会话改为 HttpOnly Cookie；脚本/CLI 仍可继续使用登录响应中的 Bearer token。

### Security
- **统一安全响应头**：所有响应补 `X-Content-Type-Options: nosniff`、`X-Frame-Options: DENY`、
  `Referrer-Policy: strict-origin-when-cross-origin`、CSP（禁止 iframe/object/form 外跳，
  `script-src` 仅同源 bundle + 首屏主题脚本哈希）与 `Permissions-Policy`；反向代理传
  `X-Forwarded-Proto: https` 时补 HSTS（一年，不含子域）。
- **未认证 body 预检**：网关入口先校验 Key 再读取请求体，登录/改密路由限制 64KiB，
  避免未认证请求用大 body 消耗内存。
- **登录防爆破**：在能区分来源时按 IP 在密码校验前限速（公网直连或已配置可信代理；
  本机/内网共享反向代理未配置 `trusted_proxies` 时跳过，避免全站共用一个 IP 桶），
  用户名桶只在失败后计数，正确密码始终有机会通过。
- **SSRF 加固**：补齐 0/8、benchmark、TEST-NET、组播/保留段、IPv4-compatible/6to4/
  NAT64/Teredo 等地址；出站 client 构建失败不再降级为未钉住 DNS 的直连；汇率拉取
  （手动/定时）与代理探测地址也走 netguard：仅 https、DNS 钉住、禁重定向，拒绝内网/回环。
- **管理敏感字段**：配置导出掩码 `database.url`，回传 `***` 时保持原值；发布页
  `html_url` 仅接受 `https://`。
- **管理端会话 Cookie**：登录 JWT 改为写入 `HttpOnly; SameSite=Strict` Cookie，前端不再把
  token 存 localStorage；脚本/CLI 仍兼容 Bearer。Cookie 认证的写请求要求
  `X-Requested-With: XMLHttpRequest`，登出/改密/TOTP 变更同时清除 Cookie。
- **初始密码不再入日志**：未配置初始密码时随机密码写入 `0600` 文件（默认
  `/data/initial-admin-password.txt`，可用 `NEXTAPI_INITIAL_PASSWORD_FILE` 覆盖），
  首次成功登录后自动删除（默认路径；自定义路径需手动清理）；无法落盘时启动失败并提示显式配置密码。
- **日志与前端**：流式响应中途断流记 502/error，并计入熔断与错误指标；使用量 tooltip 对模型名与
  数值做 HTML 转义；改密后强制退出；登出清理本地凭据并调用服务端 logout 递增
  `session_version`（旧 token 立即失效）；OAuth 新窗口加 `noopener,noreferrer`；
  登录 redirect 拒绝协议相对/反斜杠/编码点段；`X-Forwarded-Prefix` 拒绝协议相对/点段/百分号编码前缀。
- **依赖审计**：`curve25519-dalek` 升级到 5.1.0，修复 AVX-512 标量乘法缺陷
  （RUSTSEC-2026-0620）；传递依赖 `sha2` 0.11.2 → 0.11.3（修复 yanked 版本；显式依赖仍为 0.10）；
  `cargo audit` 当前 0 漏洞，3 条无修复版本的 unmaintained 公告已显式接受
  （chrono / chrono-tz / unsafe-libyaml）。
- **前端依赖审计**：`echarts` 升级到 6.1.0（修复 tooltip XSS）；Vite 5 → 7.3.8、
  `@vitejs/plugin-vue` 6、Vue 3.5.46、TypeScript 5.9.3、axios 1.21.1、Element Plus
  2.14.9；`follow-redirects` 1.16.3、`source-map-js` 1.3.0 收紧；`vue-tsc` 3.3.13
  精确锁定（3.3.14 对静态组件属性中含 `//` 的模板存在 `.value` 误报回归）。
  `npm audit` 完整审计当前 0 漏洞。
- **管理 API 禁止缓存**：`/api/*` 与 `/healthz`、`/readyz` 返回 `Cache-Control: no-store`，
  避免登录 token、上游配置和探针结果被浏览器或中间缓存保存。

### Added
- **渠道专属能力映射（现有渠道，不含 Devin）**：
  - 阿里云百炼 / 百炼 Token Plan 只对 `qwen*` / `qwq*` / `qvq*` 写 `enable_thinking`；
    未表达思考意图时不再凭空补 `true`，避免非 Qwen 模型拒绝私有字段。
  - Kimi `kimi-k3*` 自动收敛到顶层 `reasoning_effort`，K2.x 保留 `thinking{type}`。
  - 智谱 `glm-5.3*` 固定开启思考。
  - OpenRouter Chat 把 `reasoning_effort` 收敛为 `reasoning: {effort}`，并兼容
    `reasoning` / `reasoning_details` 响应字段。
  - OpenAI `o1*` / `o3*` / `o4*` / `gpt-5*` 的 Chat 请求把 `max_tokens` 字段名改为
    `max_completion_tokens`（只改名，不注入默认上限）。
  - OpenAI 预设新增 `images_openai`，Google Gemini 预设新增 `images_gemini`，
    可直接走 `/v1/images/generations`。
- **Anthropic 兼容渠道**：默认透传客户端 `anthropic-beta`（prompt caching、context
  editing 等），渠道可用 `extra.forward_anthropic_beta=false` 关闭。
- **各渠道官方工具透传**：识别 OpenAI Chat/Responses、Anthropic、Gemini 的原生工具
  （web search、code execution、computer use 等），以及 DeepSeek 的 `deepseek_web_search` /
  `deepseek_read_url`；带官方工具的请求只路由到支持入口协议的上游，同协议原样透传
  `tools` / `tool_choice` / `toolConfig` 与工具响应事件，不再静默丢弃后走转换。多轮请求
  只带 `server_tool_use` / `web_search_call` / Chat `server_tool_calls` /
  `codeExecutionResult` 等官方工具产物时同样识别。无同协议上游时返回 503 并说明原因。

### Performance
- **管理后台首屏减重**：ECharts 改为按需模块（折线/柱状、Grid、Tooltip、Legend、Canvas），
  并延迟到图表首次渲染时再加载；Element Plus 图标由全量 293 个改为按模板实际引用注册。
  `/usage` 首屏 JS 由约 2.47MB（1.20MB UsageView + 1.27MB 入口）降到约 1.21MB，
  其中图表独立 chunk 约 539KB 异步加载；入口 chunk 由 1.27MB 降到 1.15MB。
- **日志列表/导出瘦身**：`/api/logs` 与 CSV 导出不再读取 `price_used`、`fx_snapshot`、
  `usage_raw`、`debug_payload`、`request_headers` 等大 JSON 列，详情接口仍返回全字段，
  降低 SQL 结果集、内存拷贝与网络响应。
- **日志批量落库减少往返**：`usage_hourly` 与 `quota_usage` 的增量改为单条 `UNNEST`
  批量 upsert，批次内不再按桶/Key 逐条执行 SQL。
- **内嵌静态资源零拷贝**：`assets/` 命中 rust-embed 的 `Cow::Borrowed` 时直接交给响应体，
  避免每次请求复制整块 JS/CSS。

### Changed
- **空态统一**：管理后台剩余的 `el-empty` 全部收敛到 `EmptyState`，统一图标、标题与间距。
- **依赖审计口径**：新增 `.cargo/audit.toml` 与 `docs/dependency-risk.md`，对三条无修复版本的
  unmaintained 公告显式接受并记录迁移方向；漏洞类公告仍使审计失败。
- **候选去重**：同一上游有多条路由同时命中所请求模型时，只保留排序最靠前的一条，
  避免重复尝试同一上游（可能重复计费）并重复消耗熔断计数。
- **媒体下载默认关闭请求侧**：`media_download.enabled` 现在同时控制响应侧 URL→b64 与
  请求侧 URL→Gemini inlineData；默认关闭时不再发起外连，URL 图片按降级丢弃。
- **官方工具透传**：Devin 渠道虽声明 Responses，但实际走 Connect 私有协议，带官方工具
  时不再作为候选（返回 503 并说明原因），避免工具被静默丢弃。
- **透传链路补强**：
  - 请求侧固定发送匹配流式/非流式的 `Accept`；`openai-beta` 与 `anthropic-beta` 一样默认
    透传，渠道可分别关闭。
  - 成功响应透传上游安全头：`Retry-After`、`x-ratelimit-*`、`anthropic-ratelimit-*`；
    上游 request-id 以 `x-upstream-request-id` 暴露，不覆盖网关 `x-request-id`。
  - 不复制 `set-cookie`、`content-length`、`transfer-encoding` 等敏感/语义头。
- **参数整形支持模型级 `by_model`**：同一渠道混用多代模型时按最长通配匹配覆盖，
  未命中的模型继续使用渠道级声明。
- **不主动添加默认上限**：仅保留 Anthropic `max_tokens` 协议必填的既有 65536 兜底；
  其余协议与透传路径不注入任何默认 max token 值。

### Fixed
- **官方工具误判**：`web_search_options: null`、缺 `type` 但带 `function` 的普通工具、
  Anthropic 无 `input_schema` 的无参工具、Responses `custom` 工具不再被误判为服务端
  工具，避免本可转换的请求被错误拒绝为 503。
- **代理后登录锁死**：登录前的 IP 限速只在公网直连或可信代理命中时启用；本机/内网
  反向代理未配置 `trusted_proxies` 时不再共享 IP 桶，避免匿名请求打满桶把管理员锁在
  429 之外。username 失败桶与正确密码放行逻辑保持不变。

### Docs
- 反向代理指南补充安全响应头表、HSTS 前提与代理缓存注意事项。
- 协议矩阵补充渠道专属模型规则、Anthropic beta 与图片能力说明。

## [0.5.1] - 2026-11-26

### Changed
- **日志与统计共用一套筛选条件并联动**（页面不变，仍是 /usage 的上下两段）：
  - 两段共享时间区间、模型、密钥、上游、结果、流式、降级七项条件，改任一处另一段同步刷新；
    输入类条件 400ms 防抖，点「查询」立即生效且不会重复请求。
  - 统计段补齐模型/结果/流式/降级筛选（原先只有时间/密钥/上游）；筛选区统一为三行：
    时间 / 模型·密钥·上游 / 结果·流式·降级 + 段专属条件，移动端主行单列、补充行两列。
  - 日志段原「高级筛选」折叠区取消，精确状态码与 request_id 与其它条件同排；
    统计段的分组维度、展示币种仍为本段专属。
  - 「全部时间」用 `all=1` 显式标记，刷新/分享后可还原。

### Added
- **`/api/stats/summary|series|model-rank` 支持 `status_group` / `stream` / `degraded`**：
  状态分组白名单与语义对齐 `/api/logs`（success/4xx/5xx/429/degraded）；带这三个条件时
  强制走明细源（`usage_hourly` 无对应维度）。
- **模型排行可选显示列**：卡片头部新增列选择器，请求数/错误/总 Token/输入/输出/缓存读/缓存写/
  命中率/平均延迟/成本共 10 列可选（模型列固定）；选择存 localStorage，未自定义时随断点自适应，
  支持一键恢复默认。

### Fixed
- **排行钻取无效**：点击模型名原跳转的 `logs` 路由已随页面合并删除，现改为写入共享筛选条件
  并直接滚动到日志段。
- **筛选条件在 URL 中互相覆盖**：两段原先各自 replace 整个 query，分享链接必然丢失一半条件；
  改为合并写入（只覆盖自己的键）。
- **模型排行模型名被硬切**：`show-overflow-tooltip` 在 `el-link` 内不生效，改为省略号 + 悬停全名；
  未计价条数由长文案改为成本后的轻量角标。

## [0.5.0] - 2026-11-26

### Added
- **供应商预设按官方文档逐个校准（16 个）**：
  - 新增协议支持：Kimi 补 OpenAI Responses 与 Anthropic（`/anthropic` 独立根）、百度千帆补 Anthropic
    （`/anthropic` 独立根，供 Claude Code 直连）、火山方舟补 OpenAI Responses（250615 及之后模型默认支持）、
    OpenRouter 补 Anthropic（同根 `/api/v1/messages`）、腾讯云 Token Plan 补 OpenAI Responses。
  - Anthropic 版本头改为可配置：新增 `gateway.anthropic_version`（系统设置可改，热生效）与渠道级
    `extra.anthropic_version`，兜底值 `2023-06-01`；官方按日期发版时无需升级即可切换。
  - 预设描述同步官方现役信息（Gemini 4 系 neon/hydrogen/carbon/argon 四档思考、Claude 5 系 adaptive 思考、
    DeepSeek V4、Kimi K3 等）。

### Fixed
- **预设接入地址修正**（新建渠道时生效）：
  - Zenmux：域名由 `api.zenmux.ai/v1` 更正为 `zenmux.ai/api/v1`，并按官方文档为 Anthropic
    （`/api/anthropic/v1`）与 Gemini（Vertex 形状 `/api/vertex-ai/v1/publishers/google`）配置独立根，
    此前这两个协议会打到不存在的路径。
  - 腾讯云 Token Plan：域名由 `api.lkeap.cloud.tencent.com` 更正为 `tokenhub.tencentmaas.com`
    （OpenAI `/plan/v3`、Anthropic `/plan/anthropic/v1`）。

### Changed
- **协议矩阵文档**：补充 Gemini 4 系的模型级规则说明（思考档位不做换算、原样透传；采样参数被忽略并剔除；
  `frequency_penalty`/`presence_penalty`/`candidate_count` 一律 400 故不下发）。

## [0.4.1] - 2026-11-10

### Changed
- **管理后台 UI/UX 优化（仅前端，不改变 API 与业务行为）**：
  - 新增 `<N>` 品牌标识：小型几何 N、API 尖括号与浅色线路底纹；默认浅色主题使用深灰 + 品牌绿，深色及单色资源以不同灰度区分层级；同步登录页、侧栏、favicon 与 README。
  - 配色切换为绿色体系（品牌绿 `#46B96E`、功能绿 `#24834A`），同步成功/错误状态、侧栏、图表与深色主题；关键文字与按钮对比度满足 AA。
  - 侧栏保留分组折叠，默认展开当前页面所在分组；页面标题层级提升；品牌标识统一。
  - 仪表盘收敛为请求数/成功率/总 Token/成本四张核心指标卡，缓存与延迟进入二级信息条；完整系统状态由顶栏承载，仪表盘仅在异常时显示待处理事项。
  - 上游编辑器与高级价格规则改为右侧宽抽屉，表单体滚动、底部操作固定；API 密钥的透传授权与调试记录默认收起。
  - 模型路由显示新增/修改/删除差异摘要；模型别名支持可搜索的模型建议，同时保留手动输入。
  - 请求日志整行可进入详情、直接显示错误摘要、高级筛选显示条件数；分区清理与游标浏览收进“更多”菜单。
  - 系统设置改为桌面左侧分类导航、移动端分类下拉，保留 `?tab=` 深链与未保存切换确认；价格试算改为宽屏左右布局，媒体参数默认收起。

## [0.4.0] - 2026-11-07

### Added
- **上游供应商余额/额度只读监控**（不涉及用户余额/充值/扣费）：
  - 复用 `GET/POST /api/upstreams/{id}/quota`；GET 读缓存，POST `?force=true` 强制实时刷新。
  - 内置 DeepSeek、Kimi、OpenRouter、Zenmux、OpenAI billing 兼容、智谱 GLM（实验性）适配器；
    自定义端点支持同源相对路径或公网 HTTPS、单 Header + 前缀、金额/币种/可选总额/已用/重置映射。
  - 新增 `upstreams.balance_key_enc` 加密列；独立余额凭证留空时回退推理 Key，响应只返回
    `has_balance_key`，不暴露密文或明文。
  - 统一 `kind:"balance"` 快照（`balances[]`/`windows[]`/`details[]`）；codex/devin 旧快照不变。
  - 上游列表新增余额摘要（金额优先、窗口兜底，超过 24h 灰显）；额度弹窗扩展为「余额/额度」。
  - 余额查询失败不写 `auth_state`、不触发熔断或自动禁用。

### Changed
- **管理后台 UI/UX 2.0**：统一 Element Plus CSS 变量与设计 token，补齐浅色/深色/跟随系统三态与首屏防闪烁；侧栏、页头、表格、弹窗、空态/错误态收敛为统一组件；上游、密钥、日志、统计、设置等页面完成断点收敛与窄屏操作收纳。
- **系统设置与上游表单**：设置页覆盖全部运行参数，增加搜索、来源/生效方式提示、逐字段校验、未保存离开保护和吸底保存；上游表单补充余额/额度配置、模型同步策略、快捷键与保存并测试流程。
- **依赖与运行时**：升级 sqlx 0.9、reqwest 0.13、quick-xml 0.42 等依赖，适配 SQLx 动态 SQL `AssertSqlSafe` 与 rustls CryptoProvider 显式初始化；新增 glibc `malloc_trim` 周期回收与登录后回收，并在请求体读完后提前释放，降低长期运行的内存驻留。

## [0.3.13] - 2026-11-03

### Changed
- **管理后台 UI 统一（仅样式层，继续使用 Element Plus）**：
  - 主题改用 Element Plus CSS 变量：统一主色、状态色、文本、边框、圆角与字号；辅助文字对比度提升到 AA。
  - 页面头部统一为「顶栏标题 + 内容区说明」，移除上游/模型页重复的 H2。
  - 统计/日志筛选改为响应式网格，修复 360px 窄屏日期选择器与指标切换的横向溢出；移动端默认控件高度提升到 40px。
  - 表格统一为无外边框、无斑马纹样式（路由编辑表保留边框）；状态色不再回流到旧版 Element Plus 色板。
  - 侧栏收起改用可聚焦按钮并持久化偏好；复制按钮、启用开关补充可访问名称；登录表单增加可见标签。
  - 协议、模型白名单、设置来源等内联元信息由 tag 改为文本 + `·` 分隔；补充 `prefers-reduced-motion` 降级。

## [0.3.12] - 2026-09-28

### Added
- **渠道自动禁用可整体关闭**（熔断开关，全局 + 渠道两级）：
  - **全局**：新增热配置 `gateway.auto_disable_upstreams`，**默认 `false`（不自动禁用任何渠道）**，
    需在系统设置「路由策略」分组里手动打开才生效；改完即时生效。关闭状态下失败照常记日志
    并走重试/故障转移；关闭总开关时**立即解除**全部历史自动禁用状态
    （`disabled_by='auto'` → NULL，清冷却与连续失败计数，渠道随即回到候选池）。
  - **渠道级**：上游 `extra.auto_disable=false`（渠道表单「运行」区新增「自动禁用」开关，
    关闭后列表标「不自动禁用」），只对该渠道生效；关闭时同时解除该渠道已有的自动禁用状态。
    两级都允许才会自动禁用（全局默认关闭，因此默认对所有渠道都不生效）。
  - **关闭后的语义 = 完全不熔断**：不计连续失败、不冷却、不半开探活、不写
    `disabled_by='auto'`/`cooldown_until`；候选链不再因熔断跳过该渠道。**手动禁用仍优先级最高**
    （关掉自动禁用不等于解除手动禁用），凭证失效隔离（token 失效 5 分钟跳过）也不受影响。
- **内存相关参数改为用户可配置**（默认值全部保持不变，行为与此前一致）：
  - `gateway.max_body_mb`（默认 100 MiB，系统设置「请求处理」组）：单请求体上限。
    ⚠️ 仅启动时生效；调低可压低大 body（多图 base64）请求的内存峰值，代价是超大请求 413。
  - `gateway.argon2_memory_kib`（默认 19456 KiB = 19 MiB，系统设置「流量控制」组）：
    管理员密码 argon2 内存成本，即时生效但**只作用于新生成的哈希**——调低后需改一次密码
    才见效（登录校验按库中哈希自带参数分配）。范围 8192–1048576。
  - `database.max_connections`（默认 16，系统设置「日志与审计」组）：PostgreSQL 连接池上限。
    启动类键（保存后下次启动生效），优先级 env `NEXTAPI_DB_MAX_CONNECTIONS` > UI > YAML；
    设置引擎尚未建立时需要连接池，故该键在启动早期用一次性连接直读 `system_settings`。
    启动类键现在也接受数字（此前只收字符串），数值键做整数与范围校验，落库仍存字符串。

### Fixed
- **413 文案写死 100 MiB**：请求体超限的错误消息此前固定为「请求体超过大小限制 100MiB」，
  与本机实际生效的 `gateway.max_body_mb` 不符；现按生效值输出（如「…16 MiB」）。
- README「性能与资源占用」按新版本复测数据更新，并补上默认配置与调优配置的对照表。

## [0.3.11] - 2026-09-28

### ⚠️ Breaking
- **统计报表 Token 口径改为「含缓存全量」**：`/api/stats/summary`、`/api/stats/series`、
  `/api/stats/model-rank` 的 `total_tokens`（及前端「总 Token 数」）语义变更为
  输入（未缓存）+ 输出 + **缓存命中（读）** + **缓存写入**，与 `quota_usage` 的 tokens
  配额口径统一。此前统计只加 `prompt + completion`，缓存 token 完全不进报表——
  高缓存命中场景（Claude Code / Codex 类长上下文）实际用量被严重低估。
  **直接消费这些字段的下游（看板/脚本）数值会变大**，历史数据同样按新口径重算
  （明细列一直在写，无需回填明细；汇总表的回填见下）。
  - 各协议上游返回口径不同（OpenAI Chat / Responses、Gemini 的输入 token **含**缓存命中，
    Anthropic 的 `input_tokens` **不含**），但入站已在协议适配层统一归一
    （`prompt_tokens` 恒为「未缓存输入」，缓存 token 落独立列），故统计层为纯加法，
    **不存在重复计数**；透传路径同样在 `upstream/usage.rs` 归一。
  - 计价与配额规则不受影响（本就按未缓存输入 + 独立缓存项计价；计价规则的
    `context_basis='total_tokens'` 仍是 prompt+completion 的上下文长度口径，未改动）。
- **Prometheus `nextapi_gateway_tokens` 同步为全量口径**（含缓存读/写）。
  此前该计数器只累加 prompt+completion，与新报表口径背离；升级后计数值会跳变，
  **基于该指标做环比/告警阈值的看板需要重新校准**。新增公共函数
  `upstream::usage::total_tokens()`，网关三处打点（流式 / 非流式 / Responses）统一复用。

### Added
- **缓存命中指标**：`/api/stats/summary` 新增 `cache_read_tokens` / `cache_write_tokens` /
  `cache_hit_rate`；`/api/stats/series` 每个点新增 `cache_read_tokens` / `cache_write_tokens`。
  命中率采用**输入侧口径** = `cache_read ÷ (prompt + cache_read + cache_write)`
  （Anthropic 官方后台同口径），分母为 0 时返回 `null`（前端显示 `-`，不误报 0%）；
  分量钳 0，脏数据下比率恒在 0–100%。
- **模型排行（高级统计）**：新增 `GET /api/stats/model-rank`
  （`order_by=total_tokens|requests|cost|cache_read|errors`，白名单校验、非法值 400；
  `limit` clamp 1..=100），返回区间内按模型聚合的请求数/错误/四类 token/总 token/
  命中率/平均延迟/成本。统计页新增「模型排行 · Top N」卡片（排序字段与 Top 10/20/50/100
  可切、独立 CSV 导出、**独立加载态**——排行慢或超时不再遮住已返回的汇总与趋势），
  点击模型名**钻取**到日志页并带上当前区间与 Key/上游筛选。
- 统计页展示面全面补齐缓存口径：汇总卡（总 Tokens 含缓存 + 缓存命中 Tokens + 缓存命中率，
  总 Token 卡附输入/输出/缓存构成）、趋势图指标切换（请求数 / Token 数 / 缓存命中 /
  命中率 / 成本，命中率为单轴百分比）、维度明细表（Token 含缓存 / 缓存命中 / 命中率列）、
  CSV 导出（追加 `cache_read_tokens` / `cache_write_tokens` / `total_tokens` / `cache_hit_rate`）。
- 迁移 `0017_usage_hourly_cache`：`usage_hourly` 汇总表补 `cache_read_tokens` /
  `cache_write_tokens` 列（此前缺失 → 长区间 >7 天与日粒度查询走汇总源时缓存恒 0），
  并**回填历史**（按 hour+model 聚合 `usage_logs` 明细）。回填的小时截断显式走 UTC，
  与写入侧 `hour_bucket()` 严格一致（裸 `date_trunc('hour', ts)` 会按 DB 会话时区截断，
  在 +05:30 一类半小时时区下会与 `usage_hourly.hour` 对不上而**静默回填 0 行**）；
  带守卫条件可重复执行，只覆盖现存分区与「缓存列全 0」的桶。写路径 upsert 同步累加两列。

### Fixed
- **汇总源与明细源的分桶时区不一致**：`series` 走 `usage_hourly`（长区间 / 日粒度）时
  用裸 `date_trunc(g, hour)`（DB 会话时区），走 `usage_logs` 时用 `billing_timezone`，
  同一条请求在两种源里会落到不同的「天」——区间跨过 7 天阈值触发换源时图表分桶跳变。
  现汇总源同样按 `billing_timezone` 截断，两源完全一致。
- **展示精度舍入在 `/api/stats/series` 与 `/model-rank` 上落空**：`round_cost_value`
  的对象分支只看本层 `cost_*` 三个键、不递归其它值，而这两个端点的成本字段嵌在
  `points[]` / `rows[]` 里，导致 `display_precision` 从未生效（透出 DB 原样 10 位小数）。
  现改为对非成本键继续下钻。
- 仪表盘 Top5 模型/上游表的 token 合计只加 prompt+completion，与同页「总 Token 数」卡片
  口径不一致 → 已同步为全量口径。

## [0.3.10] - 2026-09-24

### Added
- **上游凭证失效（token 失效）四层处理**：识别 → 隔离 → 可见 → 恢复，全渠道通用，
  Devin（session token 过期）/ Codex（OAuth 失效）/ 普通 Key 渠道同样受益：
  - **识别**：新增 `UpstreamError::AuthFailed` 变体；devin 的两种失效形态都覆盖
    （流式 **HTTP 200 + end 帧** `{"error":{"code":"unauthenticated"}}`、unary **HTTP 401**），
    其它渠道 401/403 或错误体含 `invalid_api_key`/`token expired` 等同样判定；
    模型门控（`failed_precondition`/`permission_denied`）不误判。对外统一回
    **502 + `upstream_auth_failed`**（不再原样透出上游 401）。
  - **隔离**：新增 `upstream::cred::AuthGuard` 内存守卫，命中后冷却 300s 内把该上游摘出候选
    （模型路由/Responses/图片三条候选链都生效），跳过原因写进「无可用上游」错误信息；
    任一请求成功或凭证更新即自动解除；与熔断器语义分离（不写 `disabled_by='auto'`，
    避免需要人工恢复）。
  - **可见**：失效详情落库 `upstreams.extra.auth_state`（`{at,status,code,message}`，
    JSONB 原子合并，同一次失效期内不重复写库）；`/api/upstreams` 新增 `auth_state` /
    `auth_blocked` 字段；后台列表显示「凭证失效 · 已跳过」标签 + 悬停详情；连通测试与额度
    探测命中失效时同样标记，成功即清除。
  - **恢复**：新增 `POST /api/upstreams/{id}/devin/reauth`（Devin 一键重新授权：PKCE 授权码
    换新 session token 直接写回 + 探测验证 + 解除隔离 + 清熔断）；编辑上游更换/清除凭证也会
    立即解除隔离；WebUI 上游行新增「重新授权」按钮与专用弹窗（含授权链接、授权码输入、
    成功后展示账号/套餐）。
- **Devin 渠道「CLI 环境模拟」**（上游级 `extra.cli_emulation`，**默认开启**，可在渠道表单关闭）：
  - f2 改用官方 CLI 头提示词（实测渲染版 17682B，随仓库 `src/upstream/devin/cli_prompt.txt`），
    末行 "You are powered by <模型展示名>" 按实际模型重渲染（`swe-1-6-slow` → `SWE-1.6 Slow`）；
    调用方 `instructions` 追加在其后（关闭模拟时仍用极简身份提示词）。
  - 出站头补 `sentry-trace: <32hex>-<16hex>-1`（逐请求生成），保持与官方一致不发 User-Agent。
  - 会话首条以 source=1 注入 `<system_info>` 环境块：模板可由 `extra.system_info` 自定义
    （缺省=官方形态；空串/false=不注入），支持变量 `{cwd} {platform} {os_version} {date}
    {weekday} {datetime} {hostname} {arch} {model} {model_display} {gateway_version}`，
    未识别占位符原样保留；调用方可用请求头 `X-System-Info-<变量名>` 或请求体 `metadata`
    覆盖同名变量（请求头优先，值去控制字符并截断 500 字符）。
  - WebUI：上游表单 devin 渠道新增「CLI 环境模拟」开关 + system_info 开关与模板文本框（含变量提示）。

## [0.3.9] - 2026-09-24

### Fixed
- **Devin 渠道思维链与回答串流（严重）**：响应侧字段语义此前判反——真实 CLI 会话抓帧
  证明 `f9` 是**思维链（CoT）**、`f3`（伴 `f4` 分段标记）才是**回答正文**（与官方 CLI
  打印/落库的 assistant content 逐字一致）。此前把 CoT 当正文转发、真正的回答被丢弃，
  表现为「思考过程和回答混在一起、甚至只有思考过程」。现 `f9` → Responses
  `reasoning` item + `response.reasoning_summary_text.delta`，`f3` → message /
  `response.output_text.delta`，output_index 按 reasoning → message → function_call
  顺序分配；非流式聚合与终止事件同序。
  请求侧同槽位一并纠正：assistant 正文写 `f3`、思维链写 `f11`（CLI 的 preserved_thinking），
  此前正文误写 `f11` 会被上游当思维链、正文槽位为空；客户端回传的 `reasoning` item
  （summary/content 文本）现回填到紧随其后的 assistant 消息。协议表见
  `.owc/devin-ref/RESEARCH.md` §6/§7.1。

## [0.3.8] - 2026-09-24

### Fixed
- **安全/健壮性（代码评审修复）**：DevIn Connect 帧解析对恶意 `len` 头做溢出与上限防护
  （此前 `i + ln` 可回绕绕过守卫并 panic，且巨大 len 会撑爆缓冲）；单帧/缓冲双上限（16MB）。
- **额度采集覆盖限流场景**：codex 429/5xx 响应此前因「先判状态码再取头」而被丢弃，
  现改为响应头回调在状态校验前触发（`execute_stream_capture`），限流时也能拿到额度。
- Devin 流式：`created` 与 `completed` 的 `response.id` 此前可能不同（首帧无 id 时各生成一次），
  现首次生成即回写；EOF 无结束帧不再当成功（流式补 `response.failed`，非流式报错），
  避免把截断的半个响应记账为 200；非 JSON 错误体不再丢成 `": "`。
- Devin 探测/缓存：`GetUserStatus` 未返回额度块时不再落库（避免空快照覆盖上次有效额度）；
  探测结果 5 分钟内复用（省额度）；`compact` 候选排除 devin（Connect 协议无 `/responses/compact`）。
- 上游删除时清理额度节流表与 codex 刷新锁表条目（此前只增不减）。
- 预设接入的连通性探测 `latency_ms` 此前在请求前取值（恒 ~0），改为请求后取值。

### Changed
- **性能/占用优化（评审）**：`debug_payload` 改为惰性求值（debug 关闭时不再序列化整个响应体）；
  `LogSink.pending` 回收已完成句柄（此前长时间运行会无界增长）；SSE 解析改游标推进
  （原逐行 drain 在大 chunk 下退化 O(n²)）；流式记账收集文本改 `mem::take`（省一次 ≤256KB 拷贝）；
  已知事件类型时不再二次解析 JSON 取 `type`；日志列表/CSV 导出的 Key 名查找改一次建索引
  （原 O(行数 × Key 数)）；`ProxyRow` 不再持有密码密文（只用明文，减少密文常驻）。

### Removed
- **代码清理（评审）**：移除 `protocol` 模块级 `#![allow(dead_code)]/#![allow(unused_imports)]`
  全局抑制（M2 遗留）；删除无引用的 `codex::AUTHORIZE_URL`、`StreamState::stop_seen`（只写不读）、
  `ProxyRow.password_enc`、前端 `fmtDate`/`WEEKDAY_LABEL`；`ir::ToolCallAggregator` 降级为
  `#[cfg(test)]`（仅单测聚合校验用）。重复实现合一：新增 `text.rs`（4 份截断实现归一）、
  `upstream::probe_ok_json/probe_err_json`（4 处探测返回体）、`error::error_body`（错误体手工拼装）、
  `limit::window_allow`（auth 内另一份滑窗）、`execute_stream_capture`（codex 抓头与普通路径共用）。
  文档纠正：`docs/protocol-matrix.md` 去掉并不存在的 `passthrough_fallback`（转换失败不回退透传）、
  `logging` 的 `convert_mode` 注释与实际取值对齐、`AGENTS.md` 目录树补全（text.rs / auth/totp.rs /
  logging/headers.rs / media/{resolve,download}.rs）并标注 tests/ 目录当前不存在。

### Added
- **Devin OAuth 渠道（kind='devin'）**：以 devin CLI 形式接入上游 Devin Connect 协议
  （`GetChatMessage`，protobuf over HTTP + 5 字节信封帧），对外转发为标准接口
  （OpenAI Responses 优先；其余三协议经 IR 互通）。协议字段号全部一手逆向 + 真实流量实证
  （含官方 CLI exec 工具循环双向捕获），端到端实测：流式/非流式/工具调用/工具循环多轮/
  Chat 入口转换均通过。
  - 凭证为 devin CLI 的 session token（`devin-session-token$…`，存 api_key 加密 + 掩码）；
    管理后台内置 **CLI PKCE 无头授权**（`POST /api/upstreams/devin/pkce/start` → 浏览器授权 →
    `…/pkce/exchange` 兑换 token 自动填表）。token 过期本期不自动刷新（过期报错 + 提示）。
  - 转换：Responses `instructions/input/tools` → CLI 形态请求（Metadata 指纹 / 头提示词 /
    消息三形态：user·assistant(f6 工具调用+f11 文本)·tool 结果(f3+f7) / 采样配置 / 工具定义 /
    轨迹与会话代号）；响应帧 → 标准 Responses SSE 事件或非流式 JSON。
  - usage 口径实测映射：Devin 未缓存输入/缓存命中/输出 → 标准 `input_tokens(含缓存)/
    cached_tokens/output_tokens`（计价/计量口径兼容既有 P0 归一）。
  - `POST /api/upstreams/{id}/test`：GetUserStatus 真实探测（账号/邮箱/套餐/可用模型数）；
    模型同步走模型目录并按**计划门控**过滤（Free 计划仅个别模型可用，锁定模型调用返回
    `failed_precondition/permission_denied` 并附套餐提示）。
- **上游额度探测（Codex / Devin）**：管理端新增 `GET/POST /api/upstreams/{id}/quota` +
  上游列表「额度」弹窗，展示各渠道额度窗口与重置时间。
  - **Codex**：ChatGPT 订阅额度（官方 CLI `/status` 同源）——读取响应头
    `x-codex-plan-type` / `x-codex-active-limit` / `x-codex-{primary,secondary}-used-percent` /
    `-window-minutes` / `-reset-at` / `-reset-after-seconds` / `-primary-over-secondary-limit-percent` /
    `x-codex-credits-{has-credits,balance,unlimited}`。**真实流量旁路自动抓头**
    （每次请求后台落库，内容未变且 60s 内不重复写），也可点「立即探测」发一次极小请求即时取
    （5 分钟内已有快照则直接复用，不消耗额度）；429 等错误响应的额度头同样被采集。
  - **Devin**：`GetUserStatus` plan 块的额度字段（实测）：日额度 `f9` / 周额度 `f8` /
    百分数对 `f14`-`f15` / 每日重置 `f17` / 每周重置 `f18`（08:00 UTC ≈ 太平洋日历日零点），
    附账号、套餐与可用模型数；探测不消耗额度。
  - 快照存 `upstreams.extra.quota`（含 `source=live|probe` 与采集时间），前端按渠道渲染窗口、
    百分比、重置时间与积分状态。
- **Devin 预设一键接入**：供应商预设新增 `devin`（第 13 个，`auth_kind='oauth'`）——
  免 API Key 接入 Devin CLI OAuth 渠道：基础地址/协议（Responses 优先）预填，
  `POST /api/presets/{name}/provision` 对该预设允许空凭证（先建渠道、凭证由授权流程后置写入，
  存储 NULL），连通性探测复用 GetUserStatus（未授权返回「尚未完成 Devin 授权」提示而非报错）。
  接入向导识别 OAuth 预设：以「Devin 授权」（PKCE 开始授权 → 粘贴授权码 → 兑换凭证）替代 API Key
  输入框；未授权的渠道跳过模型发现并提示先授权。
- **管理端登录有效期可配置**：新增热参数 `gateway.admin_login_expire_minutes`
  （分钟，1–43200，默认 1440 = 24 小时，原固定 1 小时），WebUI「设置 → 运行参数 →
  登录有效期」可改、即时生效（仅对新签发 token 生效）；登录响应新增 `expires_in`（秒）。
  启用 TOTP 时无需频繁重新验证。

## [0.3.7] - 2026-09-21

### Added
- **阿里云百炼接入域名适配（共享域名 → 统一域名 / 业务空间专属域名）**：百炼共享域名
  （`dashscope.aliyuncs.com`）自 2026-09-30 起不再迭代新特性。
  - 预设 `dashscope` 新增两个接入域名选项：**千问AI平台统一域名**
    `https://maas.qianwenaiapi.com/compatible-mode/v1`（推荐，无需 Workspace ID，百炼 API Key
    通用，Anthropic 根 `/apps/anthropic/v1`、图像原生根同域名）与**业务空间专属域名**
    `{WorkspaceId}.{region}.maas.aliyuncs.com`（6 个地域：北京/新加坡/中国香港/东京/法兰克福/
    弗吉尼亚；媒体地址与 Anthropic 根按模板派生）。
  - `POST /api/presets/{name}/provision` 新增 `domain` 参数（`shared` 缺省 / `unified` /
    `workspace`）+ `workspace_id` / `region`：后端按预设声明的域名选项生成 base_url /
    媒体地址 / 分协议地址并校验（Workspace ID 仅字母数字连字符、首尾非连字符；region 必须
    在预设支持列表内；选项不匹配 → 400）。接入向导新增「接入域名」选择与实时 URL 预览。
  - 上游编辑对话框新增「百炼域名」迁移助手：对仍在使用共享域名的阿里云百炼上游，可一键
    改用统一域名，或填入 Workspace ID + 地域生成专属域名（含 Base URL / 媒体地址 /
    Anthropic 分协议地址；提交前仍可手动调整）。
  - `dashscope` 预设补充 `openai_responses` 与 `anthropic` 协议：文本三协议（Chat/Responses
    同根 + Anthropic 独立根 `https://dashscope.aliyuncs.com/apps/anthropic/v1`）。
- `/api/presets` 输出 `workspace_domain` 与 `unified_domain`（模板 / 地域 / 提示），供前端渲染
  域名选择与 URL 预览。

### 迁移指引（存量上游）
1. 上游列表 → 编辑阿里云百炼上游；
2. 「百炼域名」处二选一：
   - **改用统一域名**：一键把 Base URL / 媒体地址 / Anthropic 分协议地址切到
     `maas.qianwenaiapi.com`（无需 Workspace ID）；
   - **业务空间专属域名**：填入 Workspace ID（控制台「业务空间详情」或 API Key 弹窗的
     API Host，形如 `llm-xxxxxx`）与地域后点「填入专属域名」；
3. 如需 Anthropic 协议调用，在「协议」中勾选 `anthropic`；
4. 保存后确认连通性（专属域名仅接受同业务空间所属 API Key；统一域名按平台要求使用对应 Key）。

> 说明：API Key 与地域、业务空间绑定；统一域名（maas.qianwenaiapi.com）与共享域名同一套百炼
> API Key，专属域名仅接受同业务空间所属 API Key。两种域名均不改变调用方式；`dashscope_tokenplan`
> （Token Plan）与其它预设地址不受本次公告影响。

## [0.3.6] - 2026-09-17

### Fixed
- **移动端列表页固定操作列挤掉内容列**：上游列表等页面把操作列设为 `fixed="right"` 且宽度
  较大（上游 330px / Key 260px / 代理 200px），手机上固定列独占视口，把名称列压成 0 宽
  （表现为「接入商名称被截断/看不到」）。现统一按 `≤768px` 窄屏断点处理：隐藏次要列
  （类型/Base URL/协议/凭证/代理/请求头/时间等）、把状态等关键信息折到主行下方、
  操作列取消固定并收成「操作 ▾」下拉菜单，桌面端布局不变。覆盖上游、Key、模型路由、
  计价、模型别名、代理设置与日志页（日志页额外收起 request_id 列）。

## [0.3.5] - 2026-09-14

### Added
- **Codex 渠道 WebSocket 传输（预设 auto：WS 优先，失败回落 HTTP）**：对齐官方 CLI 的
  Responses-over-WebSocket 链路——`{ws|wss}://…/responses` 握手（`openai-beta:
  responses_websockets=2026-02-06` 类 beta 头 + 鉴权 + 指纹头）、单帧
  `{"type":"response.create", …}`；服务端事件帧重编码为 SSE 复用既有透传/转换/打点链路，
  非流式入口读尽事件取 `response.completed`；握手/首个事件前失败计入可重试/故障转移，
  auto 模式回落 HTTP。上游 `extra.codex_transport` = `auto`（默认）/`ws`/`http`；
  代理下的上游自动只用 HTTP（v1 限制）。
- **Codex 官方客户端指纹模拟（预设开启）**：出站请求补齐官方 codex-tui 形态的请求头
  （`User-Agent`/`originator`/`session-id`/`thread-id`/`x-client-request-id`/
  `x-codex-window-id`/`x-codex-turn-metadata`）与请求体 Codex 专属字段
  （`client_metadata`/`include`/`prompt_cache_key`/`reasoning`/`parallel_tool_calls`/
  `tool_choice`）；入站真实 Codex CLI 的既有值、用户 overrides 一律优先（不覆盖）。
  会话/安装标识优先复用入站 `client_metadata`，否则按 (Key, 入口模型) 确定性派生
  （UUIDv7 形态，保证粘性路由与提示缓存亲和）。上游 `extra.codex_fingerprint` 可传
  `false` 关闭或对象覆盖 `user_agent`/`originator`/`installation_id`/`simulate_body`。
- 上游表单（codex 渠道）新增「传输方式」与「指纹模拟 / User-Agent」配置项。
- **Responses 服务端 compact 直接转发**：新增 `POST /v1/responses/compact`（兼收单数
  拼写 `/v1/response/compact`）——Codex CLI 的服务端上下文压缩端点。不进 IR 转换层，
  body 原样转发（仅 override_model 模型名改写 + 用户 overrides）；候选限 codex 渠道或
  声明支持 openai_responses 的上游；codex 渠道仅 HTTP 传输（compact 无 WS 形态），
  指纹头照旧注入、body 只补缺失的 client_metadata（不强制 stream/store）；SSE/JSON
  按客户端 stream 标志透传并照常 usage 记账/计价；上游 404（端点不支持）故障转移到
  下一候选，其余 4xx 原样回错由客户端自行回落本地压缩。日志 `protocol_in` 独立记为
  `openai_responses_compact`。

## [0.3.4] - 2026-09-13

### Changed
- **XML 价格表导出改为人类易读格式**：此前全部内容挤在单行，人工查看/比对困难；现按
  两空格缩进逐元素换行（`<tag>文本</tag>` 叶子节点保持单行），导入解析忽略元素间空白，
  导出文件可原样回传（既有导出→导入往返测试覆盖）。

### Fixed
- **价格导入「本地文件导入」误报「参数错误: 请输入 url」**：axios 实例全局设了
  `Content-Type: application/json`，axios v1 见到该头会把 FormData 请求体交给
  `formDataToJSON` 序列化，本地文件因此被发成 JSON `{"file":{}}`（File 序列化为 `{}`），
  后端按 JSON 分支解析后报「缺少 url」。现移除全局 Content-Type（对象请求体由 axios
  自动带 application/json），并在文件导入请求上显式置空 Content-Type，让浏览器补
  `multipart/form-data` + boundary；后端该错误文案同步回显 Content-Type 便于定位。

## [0.3.3] - 2026-09-12

### Fixed
- **override_model 改写的模型未计价（计价跟随上游实际模型名）**：路由配置 `override_model`
  后（如入口名 `glm-5.3-qf` → 上游名 `glm-5.3` 走千帆套餐），计价仍按**入口名**查价格，
  而价格为「供应商 + 上游模型 ID」绑定，导致一律未定价（cost 恒 NULL）；同时「未定价模型」
  列表按改写后名字判断，与计价口径不一致，问题长期不可见。现计价统一按上游实际模型名
  （`usage_logs.upstream_model`，迁移 0016 新增，NULL=与入口同名；异步媒体任务
  `media_tasks.upstream_model` 同步修正），日志列表/详情/CSV 增加「入口名 → 上游名」展示。
  历史数据不回填。

## [0.3.2] - 2026-09-11

### Added
- **百度千帆 Token Plan 预设**：新增 `qianfan_tokenplan` 一键接入预设——OpenAI 兼容
  Chat/Responses（`https://qianfan.baidubce.com/v2/tokenplan/personal`）与 Anthropic 兼容
  （`https://qianfan.baidubce.com/anthropic/tokenplan/personal/v1`）三协议；模型列表在
  `/v1/models`（该服务不提供 `/models`）。上游新增 `extra.models_path` 通用覆盖（默认
  `/models`），连通性测试与模型拉取随之按覆盖路径请求。
- **腾讯云 / 阿里云 Token Plan 预设**：新增 `tencent_tokenplan`（腾讯云 Token Plan 个人版，
  OpenAI 兼容 `/plan/v3` + Anthropic 兼容 `/plan/anthropic`）与 `dashscope_tokenplan`
  （阿里云百炼 Token Plan，OpenAI 兼容 `/compatible-mode/v1` + Anthropic 兼容
  `/apps/anthropic`，仅华北2地域）一键接入预设。

### Fixed
- **腾讯混元 TokenHub 修正**：`hunyuan` 预设 base_url 由旧混元地址
  `https://api.hunyuan.cloud.tencent.com/v1` 更正为 TokenHub 官方地址
  `https://tokenhub.tencentmaas.com/v1`，并补充 Responses / Anthropic 兼容协议支持。
- **浏览器自动填充静默覆盖上游 API Key**：上游 API Key / 一键接入 / 代理密码 /
  设置项密码等 secret 输入框未声明防自动填充，浏览器将其误判为登录密码框并
  自动填充管理后台登录密码，导致保存其它字段时 Key 被静默替换（表现为"刚填好
  的 Key 又变错"）。现全部加 `autocomplete="new-password"` 与主流密码管理器忽略
  标记；`upstream.update` 审计新增 `api_key_changed` 字段，Key 变更可追溯。

## [0.3.1] - 2026-09-10

### ⚠️ Fixed（紧急）
- **管理后台全站 API 404（v0.3.0 回归）**：`apiBase()` 误返回 `/api`，与 `api/index.ts` 中
  已含 `/api` 前缀的请求路径被 axios 拼接为 `/api/api/...`，导致登录、列表、保存等全部前端
  请求 404「资源不存在」（网关 `/v1/*` 不受影响）。现改为仅返回部署前缀（根路径 `/`，
  子路径 `/nextapi/`），并新增构建前自检 `web/scripts/check-api-paths.mjs` 防同类回归。
- **静态资源缓存策略**：`index.html` 加 `Cache-Control: no-cache`（升级后立即获取新首页，
  避免旧首页引用已删除的旧哈希资源）；`assets/*` 哈希资源加一年 `immutable` 强缓存；
  请求不存在的哈希资源返回 404 而非回退 HTML。

## [0.3.0] - 2026-09-10

### ⚠️ Breaking
- **Token 口径归一（计价正确性修复）**：`usage_logs.prompt_tokens` 与日志/统计中的
  「输入 token」统一为**未命中缓存的输入 token**（此前 OpenAI Chat / Responses / Codex、
  Gemini 上游为「含缓存」的全量输入，Anthropic 为「不含缓存」，口径不一致导致缓存
  token 被重复计价、并重复计入 `quota_usage` 配额）。`token_in` 计价与配额累计现与
  Anthropic 对齐；上游原始数值仍完整保留在 `usage_raw`。**历史数据不回填**，仅新记录
  按新口径；如需对比历史请以 `usage_raw` 为准。

### Added
- **模型工作台**：「模型」页新增模型视图，按对外模型名聚合展示上游、优先级、路由
  启用数、价格配置状态、别名与健康度，并提供模型详情抽屉（基本信息 / 路由上游 /
  别名 / 价格 / 调用示例）；
- **上游接入向导**：「上游供应商」页主操作改为三步向导（选择供应商 → 填写凭证 →
  连通与模型发现），接入后可直接自动同步或一键为新模型创建路由；
- **API Key 调用向导**：创建/轮换成功后展示网关地址、curl 示例与「去配置模型」入口；
- **日志清理 dry-run 汇总**：预览返回实际生效截止时间（按分区边界对齐）、待删分区、
  明细行数、Token 与成本合计，并明确不影响 `quota_usage` 配额计数器；
- **子路径部署支持**：前端改用运行时 `<base href>`（后端按 `X-Forwarded-Prefix` 注入）
  与相对资源路径，同一镜像可挂在 `/nextapi/` 等任意子路径而无需重新构建；Vue Router
  与 API 前缀随之推导，401 跳转保留部署前缀；
- **反向代理诊断**：新增 `GET /api/system/diagnostics` 与「系统设置 → 反向代理诊断」面板，
  展示 Host/scheme/部署前缀、客户端 IP 与来源、可信代理判定、转发头原文与配置提示；
- **顶栏系统状态**：主界面右上角新增状态徽标（后端可用 / 数据库就绪 / 异常上游），
  点击展开版本、运行时长、日志队列、WAL 兜底、媒体待回联与最近错误，60s 自动刷新
  （页面隐藏时跳过）；
- **列表失败态统一**：密钥、上游、模型路由、别名、价格规则在加载失败时展示失败信息与
  「重新加载」按钮，不再只弹一次性提示或显示空表格；
- **上游 API Key 安全查看**：上游列表新增「查看 Key」操作——点击后需管理员密码二次
  验证（已启用 TOTP 时还需动态码，与登录同款防重放/限速语义）通过才解密返回明文，
  明文仅弹窗内本次展示、每次查看独立验证并写审计（`upstream.key_reveal`）；
  未设置 API Key 的渠道（如 Codex OAuth）不可查看。

### Changed
- **日志详情按排障顺序分组**：请求结果 / 路由信息 / 用量与成本 / 原始记录；列表状态
  列可 hover 查看错误摘要并标记降级，窄屏自动隐藏 Key、协议链、流式、Tokens 等次要列；
- **日志列表提示**：显示最近更新时间与异步落库说明，并标注 Tokens 列口径；
- **日志游标浏览**：新增 `(ts,id)` keyset 分页（API `cursor` / `next_cursor`，配套
  `usage_logs(ts DESC, id DESC)` 索引），日志页可切换「游标浏览」模式按「加载更多」
  连续翻页，深页不再受 OFFSET 退化影响（该模式不统计总数）；
- **危险操作统一确认**：删除 Key / 上游 / 代理 / 路由规则 / 别名 / 价格规则、删除已有
  定价规则、正式导入价格、整包覆盖配置与日志分区清理统一为「标题=动作名、正文=影响范围
  与不可恢复说明、确认按钮=动作名（红色）」，并禁用点击遮罩关闭，降低误触风险；
- **清理边界归一**：`usage_hourly` 改为按被删分区的最大 `to_ts` 清理（此前按 `before`
  精确时间，可能与明细口径背离；无可删分区时不再清理聚合表）。

### Fixed
- **容器健康检查适配实际端口**：Dockerfile 与 `docker-compose.yml` 的 healthcheck 原先固定
  探测 `127.0.0.1:3220`，当 `config.yaml` 显式写 `0.0.0.0:8080`（旧默认）时容器会被持续标记
  unhealthy（可能触发编排层反复重启）。现改为「3220 → 8080」依次探测；镜像内置 HEALTHCHECK
  还会优先读取 `NEXTAPI_LISTEN` 的端口。

## [0.2.1] - 2026-09-07

### Fixed
- **协议转换（Responses 入口）容错**：省略 `type:"message"` 的输入项、纯字符串
  content、客户端回显 assistant 历史的 `output_text`/`refusal` part 不再被整条丢弃
  ——此前这些客户端常见形态会被全部丢掉，产出空 messages 被上游以
  `messages cannot be empty` 拒绝（表现为直通正常、仅转换失败）；
- **网关 fail-fast**：协议转换后消息列表为空时直接由网关返回 400（附转换降级线索），
  不再把必然失败的请求发往上游；请求解析类转换错误归 400 且不做无意义故障转移；
- **失败日志可定位**：失败终点日志回填实际尝试的 `upstream_id` 与请求侧降级标记
  （此前恒 NULL/false）；
- **调试模式覆盖失败路径**：转换错误 / 上游拒绝（含 4xx）现在也记录 debug_payload，
  内容为入口请求 + 实际发往上游的转换后请求体 + 上游错误原文（此前失败日志无任何
  调试载荷，开启调试也抓不到）。

### CI
- CI 与 Release 工作流合并为单文件：分支 push 不再触发；PR 保留检查；**打 v\* 标签
  push 即触发发布构建**（GitHub Release 用 gh 另行创建，不触发构建）；
- 多架构镜像改原生 ARM runner 分布式构建（amd64/arm64 各自原生编译，去除 QEMU
  模拟），发布耗时约 49 分钟 → 11 分钟。

## [0.2.0] - 2026-09-07

### ⚠️ Breaking
- 默认监听端口 8080 → **3220**（`server.listen` 默认值、Dockerfile EXPOSE/healthcheck、
  compose 映射、vite 开发代理、文档同步更新）。**Docker 用户升级时须把端口映射改为
  `3220:3220`**；如需保持旧端口，设 `NEXTAPI_LISTEN=0.0.0.0:8080` 或在 config.yaml
  显式写 `server.listen`（启动类参数 YAML 优先于代码默认值，显式配置者不受影响）。

### Added
- 定价页改版：默认按「供应商+模型」分组显示；新增「按模型定价」对话框，一屏配置
  同一模型的输入/输出/缓存写/缓存读四种价格（各自可含分段），提交自动 diff
  创建/更新/删除；参考定价一键填充；
- Codex 渠道模型拉取与连通测试适配 OAuth（ensure_token 临期刷新 + 目录解析，
  过滤不可见/不支持 API 的模型）；
- **渠道编辑内支持手动输入模型 ID 生成路由**：上游无模型列表接口或拉取失败时可直接
  输入（逗号/换行批量），复用既有手动路由接口，无需等待上游目录；
- 渠道编辑弹窗重构：模型列表支持搜索/状态筛选/统计/一键复制，移动端 label 顶对齐 +
  长表单内部滚动，脏表单关闭前确认，敏感字段关闭兜底清理。

### Changed（管理后台易用性全面优化）
- 高风险防护：完整密钥展示态禁止 Esc/X 误关；「按模型定价」取消勾选删除规则前确认；
  价格导入按钮文案随 dry-run 开关切换且正式导入二次确认；路由「保存全部」展示
  新增/修改/删除 diff 摘要；分段价格空值不再静默落 0 元（提交前校验 + 死段/不完整
  时间窗校验）；整包导入 YAML 覆盖前确认；
- 表单与反馈：密钥表单迁移内联校验（配额单位/窗口联动）；全站弹窗统一 Enter 提交与
  脏表单防丢；删除类按钮全部防重入；复制操作统一降级（http/LAN 场景可用
  execCommand）；request_id/模型名/别名/审计对象等高频字段一键复制；
- 列表与筛选：日志筛选同步 URL（可分享/刷新保持）、默认时间范围可见化、详情抽屉
  移动端全屏；统计页补 Key/上游筛选 + 图表数值格式化 + 查询防抖；密钥/上游/路由/
  别名/价格/代理列表支持搜索与分页；
- 仪表盘与设置：加载失败改为页面内错误态 + 重试（不再伪装「无数据」）；仪表盘手动
  刷新 + 更新时间；运行参数面板支持搜索、分组折叠、吸底保存栏、逐字段范围校验与
  恢复默认、未保存提醒；设置页 Tab 深链同步 URL；
- 移动端与可访问性：全部弹窗响应式宽度（小屏 94vw 兜底）；详情 descriptions 移动端
  单列；纯图标按钮补齐 tooltip 与 aria-label；图表容器 aria 标注。

## [0.1.0] - 2026-09-07

首个公开发布版本。

### 网关核心
- 四协议互转：OpenAI Chat Completions / OpenAI Responses / Anthropic Messages / Gemini，透传优先（SSE 边转发边改写），上游不支持入口协议时按内部 IR 自动转换；
- 聚合路由：模型通配匹配、优先级分组 + 加权随机、重试与故障转移、熔断（自动禁用 + 冷却 + 半开探活，冷却状态重启保留）；
- 鉴权限流：网关 Key（SHA-256 哈希存储）、每 Key RPM/TPM 滑窗、token/成本配额上限（fail-closed）；
- Codex OAuth 渠道：粘贴 auth.json 创建，临期自动刷新 + 轮换回写，失败联动熔断；
- 渠道模型自动同步：协议适配拉取上游模型列表，托管路由对账；
- 图片生成统一入口：OpenAI / Gemini / Dashscope（同步 + 异步任务轮询计费闭环）。

### 日志与计价
- usage_logs 30 天声明式分区（不自动清理，手动整分区 DROP 支持 dry_run）+ usage_hourly 滚动聚合；
- 异步批量写库（有界队列 + WAL 兜底，幂等重放）；
- 双币种分段计价（CNY/USD，只统计不扣费），汇率手动/自动拉取 + 内置兜底，价格表 XML/JSON 导入导出。

### 管理后台
- 内嵌 Vue 3 控制台 9 页面（登录/仪表盘/密钥/上游/路由/价格/日志/统计/系统设置），rust-embed 单二进制同源部署，移动端抽屉侧栏；
- 供应商预设一键接入（8 个内置）；登录防爆破 + 可选 TOTP 二步验证；审计日志；
- Prometheus `/metrics`（管理员 JWT 鉴权）；系统设置热加载（UI > YAML）；GitHub 更新检查。

### 安全
- 敏感字段（上游 Key / OAuth token / 代理密码 / JWT secret）AES-256-GCM 落库，展示一律掩码；
- SSRF 防护（私网段拦截 + DNS 钉住）、请求体 100MiB 上限、受控下载流式限长。

[0.6.7]: https://github.com/snnh/nextapi/releases/tag/v0.6.7
[0.6.6]: https://github.com/snnh/nextapi/releases/tag/v0.6.6
[0.6.5]: https://github.com/snnh/nextapi/releases/tag/v0.6.5
[0.6.3]: https://github.com/snnh/nextapi/releases/tag/v0.6.3
[0.6.2]: https://github.com/snnh/nextapi/releases/tag/v0.6.2
[0.6.1]: https://github.com/snnh/nextapi/releases/tag/v0.6.1
[0.6.0]: https://github.com/snnh/nextapi/releases/tag/v0.6.0
[0.2.1]: https://github.com/snnh/nextapi/releases/tag/v0.2.1
[0.2.0]: https://github.com/snnh/nextapi/releases/tag/v0.2.0
[0.1.0]: https://github.com/snnh/nextapi/releases/tag/v0.1.0

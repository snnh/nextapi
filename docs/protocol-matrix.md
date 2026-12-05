# 协议转换矩阵与不可映射能力清单

> 实现见 `src/protocol/`（IR 枢轴 + 四适配器 + SSE + 错误翻译）。
> 双向转换一律走 IR（N→1→N），降级项在转换时收集进 `ConvCtx`，由网关写入
> warning 日志与 `X-NextAPI-Degraded` 响应头。

## 1. 字段映射矩阵

| 能力 | OpenAI Chat | OpenAI Responses | Anthropic Messages | Gemini |
|------|-------------|------------------|--------------------|--------|
| 系统提示 | `messages[role=system]` | 顶层 `instructions` + `input[role=system/developer]` | 顶层 `system` + `messages[role=system]` | `systemInstruction.parts[].text` |
| 用户文本 | `content: string/parts` | `input[message]` | content block `text` | `parts[text]` |
| 图片（URL） | `image_url` | `input_image` | `image(source.type=url)` | `file_data{file_uri}`（降级：Gemini 建议内联） |
| 图片（内联） | `image_url` data: URL | `input_image` base64 | `image(source.base64)` | `inline_data{mime_type,data}` |
| 工具定义 | `tools[type=function]` | `tools`（平铺 function） | `tools[{name,input_schema}]` | `tools[functionDeclarations]` |
| 工具调用 | `tool_calls[{id,function}]` | `function_call{call_id,...}` | content block `tool_use` | `parts[functionCall]` |
| 工具结果 | `messages[role=tool]` | `function_call_output` | content block `tool_result` | `parts[functionResponse]` |
| 思考/推理 | `reasoning_content` | `reasoning` item | `thinking` block（signature 原样携带） | `parts[thought:true]` |
| 思考强度 | `reasoning_effort` | `reasoning.effort` | `output_config.effort` | `generationConfig.thinkingConfig.thinkingLevel` |
| 输出详略 | `verbosity` | `text.verbosity` | —（降级） | —（降级） |
| 思考开关 | `thinking{type}` | 同上（`reasoning` 块） | `thinking{type: enabled/disabled/adaptive}` | `generationConfig.thinkingConfig` |
| 工具调用签名 | `thought_signature`（扩展字段） | `thought_signature`（扩展字段） | —（降级） | `parts[].thoughtSignature` |
| max_tokens | `max_tokens`/`max_completion_tokens` | `max_output_tokens` | `max_tokens`（必填，缺省填 65536） | `generationConfig.maxOutputTokens` |
| 停止序列 | `stop` | —（降级） | `stop_sequences` | `generationConfig.stopSequences` |
| top_k | —（降级） | —（降级） | `top_k` | `generationConfig.topK` |
| usage | `prompt/completion_tokens`（+details.cached） | `input/output_tokens`（+details） | `input/output/cache_read_input/cache_creation_input` | `usageMetadata` |
| 流式 | SSE `chat.completion.chunk` + `[DONE]` | SSE `response.*` 事件 | SSE `message_*`/`content_block_*` 事件 | SSE `data:` 增量块（同响应结构） |
| 停止原因 | `finish_reason` | `status: completed/incomplete` | `stop_reason` | `finishReason` |

finish_reason 归一化为 OpenAI 词汇（`stop/length/tool_calls/content_filter`），原始值保留在
`IrResponse.extra`（如 `anthropic_stop_reason`、`gemini_finish_reason`）。

### 1.1 消息级 system / developer

`system` / `developer` 不只出现在协议顶层，也可能作为会话中的一条消息。转换时按
“前导”和“会话中”分别处理，不再把所有 system 都合并到目标顶层：

| 源形态 | 目标落点 |
|------|------|
| 前导 system / developer | Responses 顶层 `instructions`；Anthropic 顶层 `system`；Chat 首条 system；Gemini `systemInstruction` |
| 会话中的 system / developer | Responses `input[role=system]` 原位；Anthropic `messages[role=system]` 原位；Chat `messages[role=system]` 原位；Gemini 合并到 `systemInstruction` 并记降级 |
| OpenAI Responses 顶层 `instructions`（GPT-6.2+ 在 input 之后追加） | Anthropic 末尾 `messages[role=system]`（满足位置规则时）；Chat 末尾 system；位置不满足或 Gemini 目标时合并到顶层并记降级 |

Anthropic 的消息级 system 有严格位置规则：必须紧跟 user（或承载 `tool_result` 的
user turn），且位于末尾或后面紧跟 assistant。不满足时回退到顶层 `system` 并记降级。
把消息级 system 搬到顶层会改变已有 thinking 的前缀校验，网关不应静默合并。

注意：网关不感知源模型版本，Responses 顶层 `instructions` 统一按 GPT-6.2+ 的追加语义
处理。若源请求是旧模型、`instructions` 实际是稳定系统提示，转换到 Anthropic 后会放到
消息末尾，系统提示的前缀缓存亲和不如顶层 `system`；这是保证追加语义的取舍。

目标 Anthropic 兼容渠道若只接受 `user` / `assistant`（不接受 `messages[role=system]`），
可在上游 `extra.params` 设置 `mid_conversation_system: false`，网关会把消息级 system
折叠到顶层 `system` 并记录 `mid_conversation_system` 降级；该字段同样支持 `by_model`
按模型覆盖。默认（未设置 / `true`）保留消息级 system。开关在透传与协议转换两条路径
都生效。

## 2. 不可映射能力清单（降级项）

转换时按字段逐一判定，三级策略：直接映射 → 降级 + 记录 → 扩展透传。
以下为当前实现会记录降级的字段（`ConvCtx.degrade`）：

### 2.1 转入 OpenAI Chat（出口）

| 字段 | 原因 |
|------|------|
| `ext.thinking` | 仅 `thinking{type: enabled/disabled}` 形状下发；其它形状（Anthropic `adaptive` 等）降级 |
| `ext.web_search` / `ext.cache_control` / `ext.top_k` / `ext.service_tier` | Chat 无对应字段 |
| `usage.cache_write_tokens` | Chat 无缓存写字段 |
| 未知 role / content part 类型 / 非 function 工具 | 结构不可映射 |

### 2.2 转入 Anthropic（出口）

| 字段 | 原因 |
|------|------|
| `max_tokens` | 入口未提供时填充默认 65536（非能力缺失，但记录以便追踪） |
| `response_format` / `seed` / `n` | Anthropic 无对应字段 |
| `ext.web_search` / `ext.service_tier` / `ext.verbosity` | 同上 |
| `ext.thinking`（非 Anthropic 形状） | Gemini `thinkingConfig` 等其它协议形状不下发 |
| `input_audio` / `file` part | Anthropic 不支持音频/文件 part |

### 2.3 转入 OpenAI Responses（出口）

| 字段 | 原因 |
|------|------|
| `n` | Responses 不支持多候选 |
| `content.input_audio` | Responses 不支持音频输入 |
| `usage.cache_write_tokens` | Responses 无缓存写字段 |
| `ext.*`（thinking/web_search/cache_control/top_k/service_tier） | Responses 无对应输入字段 |
| `ext.thinking` 非 Anthropic 形状 | Anthropic 出站会校验 `type` 取值，其它协议的 thinking 配置不发 |

### 2.4 转入 Gemini（出口）

| 字段 | 原因 |
|------|------|
| `image_url` | Gemini 需内联数据；`media_download.enabled` 开启时受控下载转 inlineData，关闭（默认）时记录降级并丢弃 URL 图片 |
| 会话中的 system / developer | Gemini 只有顶层 `systemInstruction`，消息级 system 合并到最前并记降级 |
| OpenAI Responses `instructions` 追加语义 | Gemini 无追加式指令，合并到 `systemInstruction` 并记降级 |
| `tool_response_name` | `functionResponse` 需要函数名，缺失时用 `tool_call_id` 代替 |
| `tool_choice` / `seed` / `n` / `user` | Gemini 无对应字段 |
| `usage.cache_write_tokens` | Gemini 无对应 |
| `input_audio` | Gemini 不支持（音频模型后续扩展） |

### 2.5 从 OpenAI Responses 转出（入口降级）

| 字段 | 原因 |
|------|------|
| `previous_response_id` / `store` / `include` / `background` | Responses 有状态能力，无法映射到无状态协议 |
| `input.reasoning` item | 推理 item 无法回放为消息 |
| 顶层 `instructions` 的末尾追加语义 | 目标不支持消息级 system（Gemini）或末尾是 assistant（Anthropic）时，合并到目标顶层 system 并记降级 |

### 2.6 思考强度与输出详略

- 思考强度**不做档位换算**：入口写什么值，就按目标协议的字段名原样回写（`high` 不会变成 `medium`）；
- 输出详略只在 OpenAI 两协议之间互通（`verbosity` ↔ `text.verbosity`），转出到 Anthropic/Gemini 记降级；
- 各协议对取值集合的校验交给上游：网关不裁剪、不补默认值；
- 工具调用签名（Gemini `thoughtSignature`）在 OpenAI 两协议以扩展字段 `thought_signature` 携带，客户端原样回传即可续接 Gemini 工具循环；Anthropic 无槽位，记录降级。

### 2.7 入口专有字段的跨协议隔离

入口协议的未知顶层字段原先会原样铺到目标请求体，这对 Anthropic/Gemini 是**非法请求**（未知字段直接 400）。
现在只有目标协议与字段来源一致时才回写，跨协议一律丢弃并记降级（`X-NextAPI-Degraded`）。

## 3. 渠道参数整形（`upstreams.extra.params`）

同一协议下的不同渠道对参数形状的接受度不同，按官方文档逐渠道声明覆盖（未声明 = 不改写）：

| 声明 | 作用 | 典型渠道 |
|------|------|----------|
| `thinking_style: enable_thinking` | 用私有开关 `enable_thinking: bool` 替代 `thinking{type}` | 阿里云百炼 Qwen 系 |
| `thinking_style: effort_only` | 删除 `thinking` 块，只留思考强度 | Kimi K3 |
| `thinking_style: fixed` | 思考恒开，强制 `thinking{type: enabled}` | GLM-5.3 |
| `thinking_style: extended` + `thinking_budget` | Anthropic 旧形状 `thinking{type: enabled, budget_tokens}` | 旧版扩展思考 |
| `thinking_style: adaptive` | 思考块统一改为 `thinking{type: adaptive}`（含 `disabled`），并删除 `effort=none` | MiniMax-M4 / M3.1（恒开思考） |
| `thinking_style: adaptive_keep_disabled` | 思考块改为 adaptive，但保留 `disabled` | MiniMax-M3（可关闭思考） |
| `thinking_style: none` | 删除全部思考参数 | 不支持思考的渠道 |
| `effort_field: <点路径>` | 思考强度改投到渠道字段（默认按协议规范落点） | 私有 `reasoning_effort` 变体 |
| `strip: [<点路径>…]` | 剔除渠道不接受的字段 | Gemini 3.6+ 采样参数 |
| `max_tokens_field` | `max_tokens` ↔ `max_completion_tokens` | OpenAI o 系 / gpt-5、MiniMax 等新字段渠道 |
| `include_thoughts` | Gemini `thinkingConfig.includeThoughts` | 需要回传思考内容的渠道 |
| `reasoning_object` | 把 `reasoning_effort` 收敛进 `reasoning: {effort}` | OpenRouter |
| `by_model` | 按模型通配覆盖同名字段（最长通配优先） | 同渠道混用多代模型 |

整形在 `upstream::params::apply_for_model`，透传与协议转换两条路径都生效；执行顺序为
渠道 body 覆盖（`extra.overrides`）→ 参数整形。模型规则先按 `by_model` 的最长通配命中，
再与渠道级声明合并。

> **不主动加默认上限**：参数整形只改写调用方已给出的字段，不注入
> `max_tokens` / `max_output_tokens` / `max_completion_tokens` / `maxOutputTokens`
> 默认值。Anthropic 的 `max_tokens` 是协议强制必填，才沿用既有 65536 兜底并记降级。

### 3.1 渠道专属模型规则

各预设写入 `extra.params.by_model`，只影响命中的模型：

| 渠道 | 模型通配 | 规则 | 原因 |
|------|----------|------|------|
| 阿里云百炼 / Token Plan | `qwen*` / `qwq*` / `qvq*` | `enable_thinking` | Qwen 系用私有布尔开关，不认 `thinking{type}` |
| 月之暗面 Kimi | `kimi-k3*` | `effort_only` | K3 只收顶层 `reasoning_effort`；K2.x 保留 `thinking{type}` |
| MiniMax / Token Plan | `minimax-m4*` / `minimax-m3.1*` | `adaptive` | 恒开思考，只接受 adaptive；Anthropic 的 enabled 形状需归一 |
| MiniMax / Token Plan | `minimax-m3*` | `adaptive_keep_disabled` | M3 可关闭思考，disabled 保留，enabled 归一为 adaptive |
| 智谱 GLM | `glm-5.3*` | `fixed` | GLM-5.3 思考恒开 |
| OpenAI | `o1*` / `o3*` / `o4*` / `gpt-5*` | `max_completion_tokens` | 新推理模型 Chat 端点不接受 `max_tokens` 字段名 |
| OpenRouter | 全部 Chat 模型 | `reasoning_object` | 规范形状为 `reasoning{effort,...}` |

MiniMax 预设另声明 `max_tokens_field: max_completion_tokens`（Chat 端点已弃用
`max_tokens`）。思考块只在 Chat/Anthropic 目标上归一；Responses 的请求 schema 没有
`thinking` 字段，不写入，思考强度仍走 `reasoning.effort`（`none` 会被删除）。

`enable_thinking` 只在调用方出现 `thinking` 或思考强度时写值，不会对未表达思考意图的
请求凭空补 `true`；非 Qwen 模型走百炼兼容根时不会被注入该私有字段。

### 3.2 透传请求与响应头

透传不是「完全裸转」：网关只做模型名/鉴权/覆盖与协议必需字段，其余保持上游语义。

**请求侧**

- 固定发送 `Content-Type: application/json`；流式请求 `Accept: text/event-stream`，非流式
  `Accept: application/json`。
- 鉴权按目标协议替换：OpenAI Bearer、Anthropic `x-api-key` + `anthropic-version`、
  Gemini `x-goog-api-key`。
- `anthropic-beta` / `openai-beta` 默认透传（分别对应 Anthropic 与 OpenAI 目标）；
  渠道可用 `extra.forward_anthropic_beta=false` / `extra.forward_openai_beta=false` 关闭。
- 管理员 `extra.overrides.headers` 最后应用，可覆盖上述默认头。

**响应侧（成功响应）**

- 安全透传：`Retry-After`、`x-ratelimit-*`、`anthropic-ratelimit-*`；上游 `x-request-id` /
  `request-id` 改名为 `x-upstream-request-id`，不覆盖网关自己的 `x-request-id`。
- 不复制 `set-cookie`、`content-length`、`transfer-encoding`、`connection` 等会改变响应语义
  或泄露上游会话的头；响应体仍由网关按入口协议返回。
- SSE 逐事件改写 `model`（含 `message.model` / `response.model` 嵌套），`id` 与未知字段保真。

### 3.3 官方工具（provider-native tools）

官方工具是上游协议私有的扩展，不进入 IR，也不做跨协议翻译：

| 协议 | 常见官方工具 |
|------|--------------|
| OpenAI Chat | 顶层 `web_search_options`、`tools[]` 中非 `function` 的条目 |
| OpenAI Responses | `web_search_preview`、`file_search`、`code_interpreter`、`computer_use_preview`、`image_generation`、`mcp` |
| Anthropic | `web_search_*`、`web_fetch_*`、`code_execution_*`、`computer_*`、`bash_*`、`text_editor_*`、`memory_*`、`tool_search_tool_*`、`deepseek_*` |
| Gemini | `googleSearch`、`codeExecution`、`urlContext`、`fileSearch`、`computerUse`、`googleMaps`、`mcpServers` |
| DeepSeek（Chat/Responses/Anthropic） | `deepseek_web_search`、`deepseek_read_url`；Responses 也接受 `web_search` |

行为：

- **同协议透传**：`tools` / `tool_choice` / `toolConfig` 与响应中的官方工具事件、调用项原样保留；
  网关只改写 model，不解析或重建官方工具。
- **按形状识别，不维护工具名白名单**：OpenAI 系非 `function` 工具、Anthropic 缺
  `input_schema` 的工具、Gemini 非 `functionDeclarations` 的键、未登记的 `*_call` /
  `*_tool_use` 产物都按 server tool 兜底；新增官方工具通常无需改网关。
- **原样兜底**：一旦判定为透传，请求体按原始 JSON 发送，网关不重建 `tools`；仅执行模型名
  改写、鉴权头替换、用户配置的 body 覆盖和渠道参数整形。
- **候选限制**：检测到官方工具时，只保留支持入口协议的上游（即必然走 passthrough）。
  没有同协议上游时返回 503，原因写入 `无可用上游（跳过：… 不支持 … 官方工具透传）`，
  不会静默丢弃 tools 后走协议转换。
- **多轮产物识别**：后续轮次即使不再带 `tools` 定义，只要带 Responses `web_search_call` /
  `computer_call`、Anthropic `server_tool_use` / `*_tool_result`、Chat `server_tool_calls` /
  `url_citation` 标注、Gemini `executableCode` / `codeExecutionResult` 等官方工具产物，
  同样按同协议透传处理。DeepSeek 的 `signature` 等加密上下文必须原样回传，网关不解析。
- **DeepSeek**：官方服务端工具只在 `deepseek-flash` 等支持的模型上生效，且要求模型入口与
  上游协议一致；独立的 `/v1/tools/search` / `/v1/tools/fetch` 原始 Search & Fetch API
  不属于模型网关代理范围。
- **延迟加载 / 工具追加（DeepSeek）**：Anthropic 的 `defer_loading`、消息级
  `tool_addition` / `tool_removal`、`tool_result.content` 内的 `tool_reference`，以及
  Responses 的 `tool_search` / `tool_search_call` / `tool_search_output` 都是协议私有
  工具扩展，与官方工具同等处理：声明或产物命中时只保留支持入口协议的上游，按原始
  JSON 透传，不进入 IR、不做跨协议翻译；没有同协议上游时返回 503。DeepSeek 的
  `tool_addition` 必须留在消息级 `role:"system"` 的 content 中，不能折叠到顶层
  `system`；`mid_conversation_system=false` 仅用于不支持消息级 system 的兼容渠道，
  此时工具追加块会被丢弃并记录 `mid_conversation_tool_changes` 降级。Anthropic
  官方端的工具变更依赖 `anthropic-beta`（如 `mid-conversation-tool-changes-2026-07-01`
  或 `inline-tools-2026-09-15`），网关默认透传该头。
- **beta 头**：依赖 beta 的官方工具由 `anthropic-beta` / `openai-beta` 默认透传；渠道可关闭。
- **跨协议**：官方工具无法等价转换；需要跨协议时请改用普通 function tools。

### 3.4 Anthropic 兼容渠道

- 客户端的 `anthropic-beta` 头默认透传到 Anthropic 目标协议（prompt caching、context
  editing 等能力依赖该头）；渠道可用 `extra.forward_anthropic_beta=false` 关闭。
- `anthropic-version` 由渠道 `extra.anthropic_version` > `gateway.anthropic_version` >
  内置兜底决定；客户端自带版本头不覆盖。
- 不因为渠道不同而静默降低 `max_tokens`：调用方没给就不加（Anthropic 协议强制必填的
  兜底除外），渠道需要更低上限时由调用方或管理员显式配置。

### 3.5 图片能力

预设中声明图片协议后，`/v1/images/generations` 会按 `media::image_api_of` 选择适配器：

| 渠道 | 图片协议 | 根地址 |
|------|----------|--------|
| OpenAI | `images_openai` | `https://api.openai.com` + `/v1/images/generations` |
| Google Gemini | `images_gemini` | `https://generativelanguage.googleapis.com` + `/v1beta/models/{model}:generateContent` |
| 阿里云百炼 / Token Plan | `images_dashscope_sync` / `images_dashscope_async` | DashScope 原生根 |

### 3.6 Gemini 3.6+ 的模型级规则

- 禁止末轮 `model` 预填（400）：跨协议带入的 assistant 预填会被丢弃并记降级；
- `temperature` / `top_p` / `top_k` 已弃用（当前被忽略、后续版本报错）：新代模型不再下发；
- 思考档位不做换算，原样透传：Gemini 4 系（`gemini-4-*`）只认 `low/medium/high/xhigh`，
  客户端传 `minimal` 时由上游返回 400，网关不代改档位；
- Gemini 4 系的 `frequency_penalty` / `presence_penalty` / `candidate_count` 一律 400，
  IR 不承载这三个字段，转换时不会下发。

## 4. 流式转换要点

- 各协议流式事件经 `StreamState` 状态机转为 IR chunk（`chunk_to_ir`），再编码为目标协议事件（`chunk_from_ir`）；
- 工具调用增量按 index 对齐累积（各协议 `StreamState` 自行累积，`ir::ToolCallAggregator` 仅供单测校验）；Gemini 的 `functionCall` 需完整 `args`，聚合到合法 JSON 才发送，`finish_reason` 到达时强制冲刷；
- Anthropic 事件序列保证 `message_start → content_block_start/delta*/stop → message_delta → message_stop`；
- OpenAI 流终止载荷 `[DONE]`；Responses 补发 `response.completed`；Gemini 无终止事件；
- 转换失败不回退透传：直接转移到下一候选上游（`convert_mode` 取值见 `logging::LogEvent`：`none|passthrough|convert|media_adapt|media_task`）。

## 5. 错误体翻译

`protocol::errors`：上游错误 JSON → `IrError{status,message,type,code}` → 入口协议错误结构。
message 尽量保留上游原文；`usage_logs.error` 仅存 ≤2000 字符摘要。

#![allow(clippy::field_reassign_with_default)]

//! Anthropic Messages 适配器（/v1/messages）。
//!
//! 要点：
//! - 顶层系统提示 → `system` 字段；消息级 system（mid-conversation）原位保留，
//!   位置不满足 Anthropic 规则时才回退到顶层并记降级；
//! - `max_tokens` 必填，入口未提供时转换填充默认 65536；
//! - thinking 扩展块（含 signature 原样携带）、cache_control 透传；
//! - 流式事件：message_start / content_block_* / message_delta / message_stop；
//! - usage：input/output/cache_read_input/cache_creation_input tokens。
//!
//! 转换策略：能直接映射的字段直接映射；Anthropic 无对应能力的字段（如
//! response_format/seed/n/联网搜索等）记 `ctx.degrade`；Anthropic 原生扩展字段
//! （thinking/top_k/cache_control）通过 `req.ext`/`IrExt` 透传。

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::ir::*;
use super::{ConvCtx, ConvertError};

/// 转 Anthropic 时缺省 max_tokens（v1.12 确认：64k）。
pub const DEFAULT_MAX_TOKENS: u64 = 65536;

/// 请求体中被本适配器识别并映射的顶层字段；其余进 `extra`。
const KNOWN_REQUEST_FIELDS: [&str; 14] = [
    "model",
    "system",
    "messages",
    "tools",
    "tool_choice",
    "temperature",
    "top_p",
    "top_k",
    "stop_sequences",
    "max_tokens",
    "stream",
    "metadata",
    "thinking",
    "output_config",
];

/// 响应体顶层规范字段；其余进 `extra`。
const KNOWN_RESPONSE_FIELDS: [&str; 8] = [
    "id",
    "type",
    "role",
    "content",
    "model",
    "stop_reason",
    "stop_sequence",
    "usage",
];

fn json_object() -> Value {
    Value::Object(Map::new())
}

/// 把零散的文本片段规整为 IR 内容：空 → None；单个 text part → Text；否则 → Parts。
/// 归一化后便于多协议往返保持稳定（单个文本块回落为字符串）。
fn parts_content(parts: Vec<IrPart>) -> Option<IrContent> {
    if parts.is_empty() {
        return None;
    }
    if parts.len() == 1 {
        if let IrPart::Text { text } = &parts[0] {
            return Some(IrContent::Text(text.clone()));
        }
    }
    Some(IrContent::Parts(parts))
}

/// 将 Anthropic `input`（对象）转为 JSON 字符串；字符串原样、null → 空串。
fn input_to_arguments(input: &Value) -> String {
    if input.is_string() {
        return input.as_str().unwrap_or_default().to_string();
    }
    if input.is_null() {
        return String::new();
    }
    serde_json::to_string(input).unwrap_or_default()
}

/// 将 `tool_result` 的 content（字符串或 text block 数组）抽取为纯文本。
fn tool_result_text(content: Option<&Value>) -> String {
    match content {
        Some(v) if v.is_string() => v.as_str().unwrap_or_default().to_string(),
        Some(v) if v.is_null() => String::new(),
        Some(v) if v.is_array() => v
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|b| b["text"].as_str().map(String::from))
                    .collect::<Vec<_>>()
                    .join("")
            })
            .unwrap_or_default(),
        _ => String::new(),
    }
}

// ---------------------------------------------------------------------------
// 请求：Anthropic JSON → IR
// ---------------------------------------------------------------------------

/// 解析 `system` 字段（字符串或 text block 数组）为一条 System 消息；
/// 提取文本，带 cache_control 的 block 的 cache_control 进 `req.ext.cache_control`。
fn parse_system(sys: &Value, req: &mut IrRequest, ctx: &mut ConvCtx) -> Result<(), ConvertError> {
    if sys.is_null() {
        return Ok(());
    }
    let text = if let Some(s) = sys.as_str() {
        s.to_string()
    } else if let Some(arr) = sys.as_array() {
        let mut buf = String::new();
        for block in arr {
            match block["type"].as_str().unwrap_or_default() {
                "text" => buf.push_str(block["text"].as_str().unwrap_or_default()),
                other => ctx.degrade(
                    "system.block.type",
                    format!("未知 system block 类型: {other}"),
                ),
            }
            if let Some(cc) = block.get("cache_control") {
                if req.ext.cache_control.is_none() {
                    req.ext.cache_control = Some(cc.clone());
                }
            }
        }
        buf
    } else {
        ctx.degrade("system", "system 既非字符串也非数组，丢弃");
        return Ok(());
    };

    // 无文本且无 cache_control 时忽略空 system。
    if text.is_empty() && req.ext.cache_control.is_none() {
        return Ok(());
    }
    req.messages.push(IrMessage {
        role: IrRole::System,
        content: Some(IrContent::Text(text)),
        ..Default::default()
    });
    Ok(())
}

/// 解析单条 Anthropic message（user/assistant）。
/// 由于 `tool_result` block 会展开为独立 Tool 消息，此函数返回 Vec<IrMessage>。
fn parse_anth_message(
    msg: &Value,
    ext: &mut IrExt,
    ctx: &mut ConvCtx,
) -> Result<Vec<IrMessage>, ConvertError> {
    if !msg.is_object() {
        return Err(ConvertError::Parse("message 不是对象".into()));
    }
    let role = msg["role"].as_str().unwrap_or_default();
    let ir_role = match role {
        "user" => IrRole::User,
        "assistant" => IrRole::Assistant,
        // Anthropic 支持消息级 system（mid-conversation system message）；
        // 与顶层 system 分开保留位置，避免转出/转入时被合并到最前。
        "system" => IrRole::System,
        other => {
            ctx.degrade("message.role", format!("未知角色按 user 处理: {other}"));
            IrRole::User
        }
    };
    let content = msg.get("content");
    let mut out = Vec::new();

    if ir_role == IrRole::System && msg.get("clear_at").is_some() {
        ctx.degrade(
            "message.system.clear_at",
            "消息级 system 的 clear_at 无 IR 槽位，丢弃",
        );
    }

    // 字符串 content
    if let Some(s) = content.and_then(|c| c.as_str()) {
        out.push(IrMessage {
            role: ir_role,
            content: Some(IrContent::Text(s.to_string())),
            ..Default::default()
        });
        return Ok(out);
    }

    // block 数组 content
    if let Some(arr) = content.and_then(|c| c.as_array()) {
        let mut parts: Vec<IrPart> = Vec::new();
        let mut tool_calls: Vec<IrToolCall> = Vec::new();
        let mut reasoning: Option<String> = None;
        let mut reasoning_signature: Option<String> = None;
        let mut tool_msgs: Vec<IrMessage> = Vec::new();

        for block in arr {
            if !block.is_object() {
                continue;
            }
            // 块级 cache_control 无 IR 槽位（顶层 system 的 cache_control 已在 parse_system 处理）
            if block.get("cache_control").is_some() {
                if ir_role == IrRole::System {
                    ctx.degrade(
                        "message.system.cache_control",
                        "消息级 system 的 cache_control 无 IR 槽位，丢弃",
                    );
                } else {
                    ctx.degrade(
                        "content.cache_control",
                        "非 system 位置的 cache_control 不支持，丢弃",
                    );
                }
            }
            // 消息级 system 只接受 text block。tool_addition/tool_removal/
            // tool_reference 属于延迟加载的私有扩展，server_tools 会要求同协议
            // 透传，不应走到转换；若确被转换，IR 无等价槽位，只能降级丢弃。
            if ir_role == IrRole::System {
                match block["type"].as_str().unwrap_or_default() {
                    "text" => parts.push(IrPart::Text {
                        text: block["text"].as_str().unwrap_or_default().to_string(),
                    }),
                    other => ctx.degrade(
                        "message.system.content",
                        format!("消息级 system 仅支持 text block，丢弃: {other}"),
                    ),
                }
                continue;
            }
            match block["type"].as_str().unwrap_or_default() {
                "text" => parts.push(IrPart::Text {
                    text: block["text"].as_str().unwrap_or_default().to_string(),
                }),
                "image" => {
                    let src = &block["source"];
                    match src["type"].as_str().unwrap_or_default() {
                        "base64" => parts.push(IrPart::ImageInline {
                            media_type: src["media_type"].as_str().unwrap_or_default().to_string(),
                            data: src["data"].as_str().unwrap_or_default().to_string(),
                        }),
                        "url" => parts.push(IrPart::ImageUrl {
                            url: src["url"].as_str().unwrap_or_default().to_string(),
                        }),
                        other => ctx.degrade(
                            "content.block.image.source",
                            format!("未知图片源类型: {other}"),
                        ),
                    }
                }
                "tool_use" => tool_calls.push(IrToolCall {
                    id: block["id"].as_str().unwrap_or_default().to_string(),
                    name: block["name"].as_str().unwrap_or_default().to_string(),
                    arguments: input_to_arguments(&block["input"]),
                    // Anthropic 没有工具调用签名槽位（thinking signature 属于思考块）
                    signature: None,
                }),
                "tool_result" => {
                    // is_error 与非 text 内容（如 image 块）无 IR 槽位（此前静默丢弃）。
                    // tool_reference（延迟加载工具）同样无 IR 槽位；server_tools 会
                    // 强制同协议透传，避免在转换中被丢弃。
                    if block["is_error"].as_bool().unwrap_or(false) {
                        ctx.degrade("tool_result.is_error", "is_error 标记无 IR 槽位，丢弃");
                    }
                    if let Some(arr) = block.get("content").and_then(|c| c.as_array()) {
                        if arr.iter().any(|b| b["type"].as_str() != Some("text")) {
                            ctx.degrade(
                                "tool_result.content",
                                "tool_result 仅抽取 text 块，其余类型丢弃",
                            );
                        }
                    }
                    let tid = block["tool_use_id"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string();
                    tool_msgs.push(IrMessage {
                        role: IrRole::Tool,
                        tool_call_id: Some(tid),
                        content: Some(IrContent::Text(tool_result_text(block.get("content")))),
                        ..Default::default()
                    });
                }
                "thinking" => {
                    reasoning = Some(block["thinking"].as_str().unwrap_or_default().to_string());
                    if let Some(sig) = block["signature"].as_str() {
                        reasoning_signature = Some(sig.to_string());
                        // 兼容旧 IR/测试：保留请求级最后签名镜像，但回写优先用消息级。
                        ext.extra
                            .insert("thinking_signature".into(), Value::String(sig.to_string()));
                    }
                }
                other => ctx.degrade("content.block.type", format!("未知块类型: {other}")),
            }
        }

        let content_val = parts_content(parts);
        let main = IrMessage {
            role: ir_role,
            content: content_val,
            tool_calls,
            reasoning_content: reasoning,
            reasoning_signature,
            ..Default::default()
        };
        if main.content.is_some() || !main.tool_calls.is_empty() || main.reasoning_content.is_some()
        {
            out.push(main);
        }
        out.extend(tool_msgs);
        return Ok(out);
    }

    // content 为 null/缺失：保留角色但无内容
    out.push(IrMessage {
        role: ir_role,
        ..Default::default()
    });
    Ok(out)
}

/// 解析工具定义（name/description/input_schema → parameters）。`input_schema` 缺省为空对象。
fn parse_tools(v: &Value, ctx: &mut ConvCtx) -> Result<Vec<IrTool>, ConvertError> {
    let arr = v
        .as_array()
        .ok_or_else(|| ConvertError::Parse("tools 不是数组".into()))?;
    let mut out = Vec::new();
    for t in arr {
        if !t.is_object() {
            continue;
        }
        // 工具级 cache_control 无 IR 槽位（此前静默丢弃）
        if t.get("cache_control").is_some() {
            ctx.degrade("tools.cache_control", "工具级 cache_control 不支持，丢弃");
        }
        out.push(IrTool {
            name: t["name"].as_str().unwrap_or_default().to_string(),
            description: t["description"].as_str().map(String::from),
            parameters: t.get("input_schema").cloned().unwrap_or_else(json_object),
        });
    }
    Ok(out)
}

/// Anthropic tool_choice → OpenAI 形态。
/// `auto`→"auto"，`any`→"required"，`none`→"none"，`tool`→{type:"function",function:{name}}。
fn parse_tool_choice(tc: &Value) -> Option<Value> {
    if tc.is_null() {
        return None;
    }
    let t = tc["type"].as_str().unwrap_or_default();
    match t {
        "auto" => Some(Value::String("auto".into())),
        "any" => Some(Value::String("required".into())),
        // none 归一为字符串（此前原样透传 Anthropic 形状对象，转到
        // OpenAI 系成为非法 tool_choice）
        "none" => Some(Value::String("none".into())),
        "tool" => Some(serde_json::json!({
            "type": "function",
            "function": {"name": tc["name"].as_str().unwrap_or_default()},
        })),
        _ => Some(tc.clone()),
    }
}

/// 请求 JSON → IR。未知主体字段进 `req.extra`。
pub fn request_to_ir(v: &Value, ctx: &mut ConvCtx) -> Result<IrRequest, ConvertError> {
    let obj = v
        .as_object()
        .ok_or_else(|| ConvertError::Parse("请求体不是对象".into()))?;
    let mut req = IrRequest::default();
    req.model = v["model"].as_str().unwrap_or_default().to_string();

    if let Some(sys) = v.get("system") {
        parse_system(sys, &mut req, ctx)?;
    }

    if let Some(msgs) = v.get("messages") {
        let arr = msgs
            .as_array()
            .ok_or_else(|| ConvertError::Parse("messages 不是数组".into()))?;
        for m in arr {
            req.messages
                .extend(parse_anth_message(m, &mut req.ext, ctx)?);
        }
    }

    req.max_tokens = v["max_tokens"].as_u64();

    // stop_sequences → stop（字符串或数组统一为 Vec<String>）
    if let Some(ss) = v.get("stop_sequences") {
        req.stop = if let Some(s) = ss.as_str() {
            Some(vec![s.to_string()])
        } else {
            ss.as_array().map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
        };
    }

    req.temperature = v["temperature"].as_f64();
    req.top_p = v["top_p"].as_f64();
    if let Some(k) = v["top_k"].as_u64() {
        match u32::try_from(k) {
            Ok(n) => req.ext.top_k = Some(n),
            Err(_) => ctx.degrade("top_k", "超出 u32 范围，丢弃"),
        }
    }
    req.stream = v["stream"].as_bool().unwrap_or(false);

    if let Some(tools) = v.get("tools") {
        req.tools = parse_tools(tools, ctx)?;
    }
    req.tool_choice = v.get("tool_choice").and_then(parse_tool_choice);

    // metadata.user_id → user；metadata 其余键无 IR 槽位（此前静默丢弃）
    req.user = v["metadata"]["user_id"].as_str().map(String::from);
    if let Some(md) = v.get("metadata").and_then(|m| m.as_object()) {
        for k in md.keys() {
            if k != "user_id" {
                ctx.degrade(
                    format!("metadata.{k}"),
                    "metadata 仅 user_id 有 IR 槽位，其余键丢弃",
                );
            }
        }
    }

    // thinking 请求参数 → ext.thinking（如 {type:"enabled",budget_tokens:N} 或 {type:"adaptive"}）
    if let Some(t) = v.get("thinking") {
        req.ext.thinking = Some(t.clone());
    }

    // output_config.effort → ext.effort（原值，不做档位换算）；其余子字段无 IR 槽位
    if let Some(oc) = v.get("output_config") {
        match oc.as_object() {
            Some(o) => {
                req.ext.effort = o["effort"].as_str().map(String::from);
                for k in o.keys() {
                    if k != "effort" {
                        ctx.degrade(
                            format!("output_config.{k}"),
                            "output_config 子字段无 IR 槽位，丢弃",
                        );
                    }
                }
            }
            None => ctx.degrade("output_config", "output_config 非对象，忽略"),
        }
    }

    // 未知字段进 extra
    for (k, val) in obj {
        if !KNOWN_REQUEST_FIELDS.contains(&k.as_str()) {
            req.extra.insert(k.clone(), val.clone());
        }
    }
    req.extra_proto = Some(Protocol::Anthropic);

    Ok(req)
}

// ---------------------------------------------------------------------------
// 请求：IR → Anthropic JSON
// ---------------------------------------------------------------------------

fn number_f64(v: f64) -> Value {
    serde_json::Number::from_f64(v)
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

fn text_block(text: &str) -> Value {
    serde_json::json!({"type": "text", "text": text})
}

/// 将 IR 内容（Text/Parts）转为 Anthropic content block 数组。
fn content_to_anthropic_blocks(content: &IrContent, ctx: &mut ConvCtx) -> Vec<Value> {
    match content {
        IrContent::Text(s) => vec![text_block(s)],
        IrContent::Parts(parts) => parts
            .iter()
            .filter_map(|p| part_to_anth_block(p, ctx))
            .collect(),
    }
}

/// 单个 content part → Anthropic block。Anthropic 不支持的 part（音频/文件）降级并跳过。
fn part_to_anth_block(p: &IrPart, ctx: &mut ConvCtx) -> Option<Value> {
    match p {
        IrPart::Text { text } => Some(text_block(text)),
        IrPart::ImageUrl { url } => Some(serde_json::json!({
            "type": "image",
            "source": {"type": "url", "url": url},
        })),
        IrPart::ImageInline { media_type, data } => Some(serde_json::json!({
            "type": "image",
            "source": {"type": "base64", "media_type": media_type, "data": data},
        })),
        IrPart::InputAudio { .. } => {
            ctx.degrade("content.input_audio", "Anthropic 不支持音频");
            None
        }
        IrPart::File { .. } => {
            ctx.degrade("content.file", "Anthropic 不支持文件");
            None
        }
    }
}

/// assistant 消息的 thinking block；优先使用该消息自己的签名，旧数据回退请求级 ext。
fn thinking_block(rc: &str, msg_sig: Option<&str>, req: &IrRequest) -> Value {
    let mut b = serde_json::json!({"type": "thinking", "thinking": rc});
    let sig = msg_sig.or_else(|| {
        req.ext
            .extra
            .get("thinking_signature")
            .and_then(|v| v.as_str())
    });
    if let Some(sig) = sig {
        b["signature"] = Value::String(sig.to_string());
    }
    b
}

/// assistant 消息的 tool_use block；arguments JSON 字符串解析回对象，解析失败用原字符串兜底。
fn tool_use_block(tc: &IrToolCall) -> Value {
    let input = serde_json::from_str::<Value>(&tc.arguments)
        .unwrap_or_else(|_| Value::String(tc.arguments.clone()));
    serde_json::json!({"type": "tool_use", "id": tc.id, "name": tc.name, "input": input})
}

/// tool_result block（Tool 消息 → 用户消息内 content block）。
fn tool_result_block(m: &IrMessage, ctx: &mut ConvCtx) -> Value {
    let content = match &m.content {
        Some(IrContent::Text(s)) => Value::String(s.clone()),
        Some(IrContent::Parts(parts)) => Value::Array(
            parts
                .iter()
                .filter_map(|p| part_to_anth_block(p, ctx))
                .collect(),
        ),
        None => Value::String(String::new()),
    };
    serde_json::json!({
        "type": "tool_result",
        "tool_use_id": m.tool_call_id.clone().unwrap_or_default(),
        "content": content,
    })
}

/// 消息级 System 在 Anthropic messages 中的落点。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SystemPlacement {
    /// 前导 system：写入顶层 `system`。
    TopLevel,
    /// 位于 user/tool 之后且以 assistant/末尾收尾：保留为 `role:"system"` 消息。
    MidConversation,
    /// 位置不满足 Anthropic 规则：合并到顶层 `system` 并记录降级。
    FallbackTopLevel,
}

/// 连续的 System 消息作为一组判断位置：
/// - 前导组 → 顶层 system；
/// - 消息组必须紧跟 user（或承载 tool_result 的 Tool）；
/// - 且位于末尾或后面紧跟 assistant。
fn classify_system_placements(messages: &[IrMessage]) -> Vec<SystemPlacement> {
    let mut out = vec![SystemPlacement::TopLevel; messages.len()];
    let mut i = 0;
    let mut seen_non_system = false;
    while i < messages.len() {
        if messages[i].role != IrRole::System {
            seen_non_system = true;
            i += 1;
            continue;
        }
        let start = i;
        while i < messages.len() && messages[i].role == IrRole::System {
            i += 1;
        }
        let end = i;
        if !seen_non_system {
            continue;
        }
        let prev_ok = matches!(messages[start - 1].role, IrRole::User | IrRole::Tool);
        let next_ok = matches!(
            messages.get(end).map(|m| m.role),
            None | Some(IrRole::Assistant)
        );
        let placement = if prev_ok && next_ok {
            SystemPlacement::MidConversation
        } else {
            SystemPlacement::FallbackTopLevel
        };
        for p in &mut out[start..end] {
            *p = placement;
        }
    }
    out
}

/// 合并顶层 System 消息（以及位置非法的消息级 System）为 Anthropic `system`。
/// 带 cache_control 时输出为数组，否则单个文本输出为字符串。
fn system_to_anthropic(
    req: &IrRequest,
    placements: &[SystemPlacement],
    ctx: &mut ConvCtx,
) -> Option<Value> {
    let mut parts: Vec<String> = Vec::new();
    let mut fallback = 0usize;
    for (i, m) in req.messages.iter().enumerate() {
        if m.role != IrRole::System {
            continue;
        }
        match placements
            .get(i)
            .copied()
            .unwrap_or(SystemPlacement::TopLevel)
        {
            SystemPlacement::MidConversation => continue,
            SystemPlacement::FallbackTopLevel => fallback += 1,
            SystemPlacement::TopLevel => {}
        }
        match &m.content {
            Some(IrContent::Text(s)) => parts.push(s.clone()),
            Some(IrContent::Parts(ps)) => {
                for p in ps {
                    if let IrPart::Text { text } = p {
                        parts.push(text.clone());
                    } else {
                        ctx.degrade(
                            "message.system.content",
                            "非 text part 不能写入 system，丢弃",
                        );
                    }
                }
            }
            None => {}
        }
    }
    if fallback > 0 {
        ctx.degrade(
            "message.system",
            format!("{fallback} 条消息级 system 不满足 Anthropic 位置规则，已合并到顶层 system"),
        );
    }
    if parts.is_empty() {
        return None;
    }
    if let Some(cc) = &req.ext.cache_control {
        let joined = parts.join("");
        let mut b = text_block(&joined);
        b["cache_control"] = cc.clone();
        return Some(Value::Array(vec![b]));
    }
    if parts.len() == 1 {
        return Some(Value::String(parts[0].clone()));
    }
    Some(Value::Array(parts.iter().map(|t| text_block(t)).collect()))
}

/// 消息级 System → Anthropic system content（仅 text）。
fn mid_system_content(m: &IrMessage, ctx: &mut ConvCtx) -> Option<Value> {
    let mut texts: Vec<String> = Vec::new();
    match &m.content {
        Some(IrContent::Text(s)) => {
            if !s.is_empty() {
                texts.push(s.clone());
            }
        }
        Some(IrContent::Parts(ps)) => {
            for p in ps {
                if let IrPart::Text { text } = p {
                    if !text.is_empty() {
                        texts.push(text.clone());
                    }
                } else {
                    ctx.degrade(
                        "message.system.content",
                        "消息级 system 仅支持 text，非 text part 丢弃",
                    );
                }
            }
        }
        None => {}
    }
    if texts.is_empty() {
        ctx.degrade("message.system.content", "消息级 system 内容为空，忽略");
        return None;
    }
    if texts.len() == 1 {
        return Some(Value::String(texts.remove(0)));
    }
    Some(Value::Array(texts.iter().map(|t| text_block(t)).collect()))
}

fn flush_pending_tool_results(out: &mut Vec<Value>, pending: &mut Vec<Value>) {
    if !pending.is_empty() {
        out.push(serde_json::json!({
            "role": "user",
            "content": std::mem::take(pending),
        }));
    }
}

/// 遍历 IR 消息产出 Anthropic `messages` 数组。
/// 规则：前导/位置非法的 System 汇入顶层 `system`；合法的消息级 System 原位保留；
/// Tool 合并成用户消息内 tool_result block；user/assistant 直接转换。
fn messages_to_anthropic(
    req: &IrRequest,
    placements: &[SystemPlacement],
    ctx: &mut ConvCtx,
) -> Result<Value, ConvertError> {
    let mut out: Vec<Value> = Vec::new();
    let mut pending_tool_results: Vec<Value> = Vec::new();

    for (i, m) in req.messages.iter().enumerate() {
        match m.role {
            IrRole::System => {
                if placements.get(i).copied() != Some(SystemPlacement::MidConversation) {
                    continue;
                }
                if let Some(content) = mid_system_content(m, ctx) {
                    flush_pending_tool_results(&mut out, &mut pending_tool_results);
                    out.push(serde_json::json!({"role": "system", "content": content}));
                }
            }
            IrRole::User => {
                let mut blocks = std::mem::take(&mut pending_tool_results);
                if let Some(content) = &m.content {
                    blocks.extend(content_to_anthropic_blocks(content, ctx));
                }
                out.push(serde_json::json!({"role": "user", "content": blocks}));
            }
            IrRole::Assistant => {
                flush_pending_tool_results(&mut out, &mut pending_tool_results);
                out.push(message_to_anthropic(m, req, ctx));
            }
            IrRole::Tool => pending_tool_results.push(tool_result_block(m, ctx)),
        }
    }
    flush_pending_tool_results(&mut out, &mut pending_tool_results);
    Ok(Value::Array(out))
}

/// 末尾追加 role:"system" 时，前一条有效消息是否为 user（含 tool_result）。
/// Anthropic 要求消息级 system 紧跟 user 或 server tool result，且位于末尾。
fn trailing_system_can_follow(messages: &Value) -> bool {
    let Some(arr) = messages.as_array() else {
        return false;
    };
    for m in arr.iter().rev() {
        match m["role"].as_str().unwrap_or_default() {
            "system" => continue,
            "user" => return true,
            _ => return false,
        }
    }
    false
}

/// 把追加语义的 instructions 合并进已有顶层 `system`。
fn merge_system_value(system: &mut Option<Value>, instructions: &str) {
    match system {
        None => *system = Some(Value::String(instructions.to_string())),
        Some(Value::String(s)) => {
            if !s.is_empty() {
                s.push('\n');
            }
            s.push_str(instructions);
        }
        Some(Value::Array(arr)) => arr.push(text_block(instructions)),
        Some(other) => {
            let old = other.clone();
            *other = Value::Array(vec![old, text_block(instructions)]);
        }
    }
}

/// assistant 消息 → Anthropic 消息（thinking/text/tool_use blocks）。
fn message_to_anthropic(m: &IrMessage, req: &IrRequest, _ctx: &mut ConvCtx) -> Value {
    let mut blocks: Vec<Value> = Vec::new();
    if let Some(rc) = &m.reasoning_content {
        blocks.push(thinking_block(rc, m.reasoning_signature.as_deref(), req));
    }
    if let Some(content) = &m.content {
        blocks.extend(content_to_anthropic_blocks(content, _ctx));
    }
    for tc in &m.tool_calls {
        if tc.signature.is_some() {
            _ctx.degrade(
                "tool_call.signature",
                "Anthropic tool_use 无签名槽位，供应商工具签名丢失",
            );
        }
        blocks.push(tool_use_block(tc));
    }
    serde_json::json!({"role": "assistant", "content": blocks})
}

/// 是否 Anthropic 形态的 thinking 配置（`type` 为已知枚举值）。
fn is_anthropic_thinking(v: &Value) -> bool {
    matches!(
        v["type"].as_str(),
        Some("enabled" | "disabled" | "adaptive" | "between_tools")
    )
}

/// 记录在 Anthropic 无对应能力的字段 → 降级。
fn degrade_request_ext(req: &IrRequest, ctx: &mut ConvCtx) {
    if req.response_format.is_some() {
        ctx.degrade("response_format", "Anthropic 无对应字段");
    }
    if req.seed.is_some() {
        ctx.degrade("seed", "Anthropic 无对应字段");
    }
    if req.n.is_some() {
        ctx.degrade("n", "Anthropic 无对应字段");
    }
    if req.ext.web_search.is_some() {
        ctx.degrade("ext.web_search", "Anthropic 无对应字段");
    }
    if req.ext.service_tier.is_some() {
        ctx.degrade("ext.service_tier", "Anthropic 无对应字段");
    }
    if req.ext.verbosity.is_some() {
        ctx.degrade("ext.verbosity", "Anthropic 无 verbosity 字段");
    }
    for k in req.ext.extra.keys() {
        // thinking_signature 为跨协议携带的扩展思考签名，用于重建 thinking block，不算降级。
        if k == "thinking_signature" {
            continue;
        }
        ctx.degrade(k.clone(), "Anthropic 无对应字段");
    }
}

/// OpenAI 形态 tool_choice → Anthropic 形态。
fn tool_choice_to_anthropic(tc: &Value) -> Value {
    if let Some(s) = tc.as_str() {
        return match s {
            "auto" => serde_json::json!({"type": "auto"}),
            "required" => serde_json::json!({"type": "any"}),
            _ => serde_json::json!({"type": "auto"}),
        };
    }
    if let Some(o) = tc.as_object() {
        if o.get("type").and_then(|t| t.as_str()) == Some("function") {
            let name = o
                .get("function")
                .and_then(|f| f.get("name"))
                .and_then(|n| n.as_str())
                .unwrap_or_default();
            return serde_json::json!({"type": "tool", "name": name});
        }
        return tc.clone();
    }
    serde_json::json!({"type": "auto"})
}

/// IR → 请求 JSON。max_tokens 缺失时填充 DEFAULT_MAX_TOKENS 并记录降级。
pub fn request_from_ir(req: &IrRequest, ctx: &mut ConvCtx) -> Result<Value, ConvertError> {
    // 入口未知字段先铺底（仅同源协议），规范字段再覆盖。
    let mut body = super::request_body_extras(req, Protocol::Anthropic, ctx);
    degrade_request_ext(req, ctx);

    let max_tokens = req.max_tokens.unwrap_or_else(|| {
        ctx.degrade("max_tokens", "入口未提供，填充默认 65536");
        DEFAULT_MAX_TOKENS
    });

    body.insert("model".into(), Value::String(req.model.clone()));
    let placements = classify_system_placements(&req.messages);
    let mut system_value = system_to_anthropic(req, &placements, ctx);
    let mut messages = messages_to_anthropic(req, &placements, ctx)?;
    // Responses 顶层 instructions 在 GPT-6.2+ 是 input 之后追加。
    // Anthropic 用 messages 末尾的 role:"system" 保留该位置；若末尾是 assistant，
    // 无法合法追加，退回顶层 system 并记录降级。
    if let Some(instr) = req.instructions.as_deref().filter(|s| !s.trim().is_empty()) {
        if trailing_system_can_follow(&messages) {
            if let Value::Array(arr) = &mut messages {
                arr.push(serde_json::json!({"role": "system", "content": instr}));
            }
        } else {
            merge_system_value(&mut system_value, instr);
            ctx.degrade(
                "instructions",
                "Anthropic 消息末尾不满足 role:system 位置规则，已合并到顶层 system",
            );
        }
    }
    if let Some(sys) = system_value {
        body.insert("system".into(), sys);
    }
    body.insert("messages".into(), messages);
    body.insert("max_tokens".into(), Value::from(max_tokens));

    if !req.tools.is_empty() {
        body.insert(
            "tools".into(),
            Value::Array(req.tools.iter().map(tool_to_json).collect()),
        );
    }
    if let Some(tc) = &req.tool_choice {
        body.insert("tool_choice".into(), tool_choice_to_anthropic(tc));
    }
    if let Some(t) = req.temperature {
        body.insert("temperature".into(), number_f64(t));
    }
    if let Some(tp) = req.top_p {
        body.insert("top_p".into(), number_f64(tp));
    }
    if let Some(tk) = req.ext.top_k {
        body.insert("top_k".into(), Value::from(tk));
    }
    if let Some(stop) = &req.stop {
        body.insert(
            "stop_sequences".into(),
            Value::Array(stop.iter().map(|s| Value::String(s.clone())).collect()),
        );
    }
    body.insert("stream".into(), Value::Bool(req.stream));
    if let Some(u) = &req.user {
        body.insert("metadata".into(), serde_json::json!({"user_id": u}));
    }
    if let Some(t) = &req.ext.thinking {
        // ext.thinking 由各协议共用：只有 Anthropic 形状才能下发，
        // 其它协议（如 Gemini thinkingConfig）原样写入会被上游拒绝
        if is_anthropic_thinking(t) {
            body.insert("thinking".into(), t.clone());
        } else {
            ctx.degrade(
                "ext.thinking",
                "非 Anthropic thinking 形状（来自其它协议），丢弃",
            );
        }
    }
    if let Some(e) = &req.ext.effort {
        body.insert("output_config".into(), serde_json::json!({ "effort": e }));
    }

    Ok(Value::Object(body))
}

/// 工具定义 → Anthropic tool（name/description/input_schema）。
fn tool_to_json(t: &IrTool) -> Value {
    let mut o = Map::new();
    o.insert("name".into(), Value::String(t.name.clone()));
    if let Some(d) = &t.description {
        o.insert("description".into(), Value::String(d.clone()));
    }
    o.insert("input_schema".into(), t.parameters.clone());
    Value::Object(o)
}

// ---------------------------------------------------------------------------
// 非流式响应：Anthropic JSON → IR
// ---------------------------------------------------------------------------

/// usage：input_tokens→prompt_tokens、output_tokens→completion_tokens、
/// cache_read_input_tokens→cache_read_tokens、cache_creation_input_tokens→cache_write_tokens。
/// 口径归一（计价修复）：Anthropic input_tokens 本身「不含」cache_read（缓存命中
/// 单列），与 IR「未命中缓存的输入 token」语义天然一致，进出站均不加减。
fn parse_usage(u: &Value) -> IrUsage {
    let mut usage = IrUsage::default();
    usage.prompt_tokens = u["input_tokens"]
        .as_u64()
        .or_else(|| u["prompt_tokens"].as_u64())
        .unwrap_or(0);
    usage.completion_tokens = u["output_tokens"]
        .as_u64()
        .or_else(|| u["completion_tokens"].as_u64())
        .unwrap_or(0);
    usage.cache_read_tokens = u["cache_read_input_tokens"]
        .as_u64()
        .or_else(|| u["cache_read_tokens"].as_u64());
    usage.cache_write_tokens = u["cache_creation_input_tokens"]
        .as_u64()
        .or_else(|| u["cache_creation_tokens"].as_u64());
    usage.total_tokens = u["total_tokens"].as_u64();
    if let Some(o) = u.as_object() {
        for (k, v) in o {
            if !matches!(
                k.as_str(),
                "input_tokens"
                    | "output_tokens"
                    | "prompt_tokens"
                    | "completion_tokens"
                    | "total_tokens"
                    | "cache_read_input_tokens"
                    | "cache_read_tokens"
                    | "cache_creation_input_tokens"
                    | "cache_creation_tokens"
            ) {
                usage.extra.entry(k.clone()).or_insert_with(|| v.clone());
            }
        }
    }
    usage
}

/// 解析响应 content blocks 为单条 assistant 消息。
/// text 拼接为 IrContent（单个 text 回落 Text，多文本/含图则 Parts）；tool_use→tool_calls；
/// thinking→reasoning_content；signature 存响应级 extra["thinking_signature"]。
fn parse_response_content(
    content: &Value,
    resp: &mut IrResponse,
    ctx: &mut ConvCtx,
) -> Result<IrMessage, ConvertError> {
    let arr = content
        .as_array()
        .ok_or_else(|| ConvertError::Parse("响应 content 不是数组".into()))?;
    let mut parts: Vec<IrPart> = Vec::new();
    let mut tool_calls: Vec<IrToolCall> = Vec::new();
    let mut reasoning: Option<String> = None;

    for block in arr {
        if !block.is_object() {
            continue;
        }
        match block["type"].as_str().unwrap_or_default() {
            "text" => parts.push(IrPart::Text {
                text: block["text"].as_str().unwrap_or_default().to_string(),
            }),
            "tool_use" => tool_calls.push(IrToolCall {
                id: block["id"].as_str().unwrap_or_default().to_string(),
                name: block["name"].as_str().unwrap_or_default().to_string(),
                arguments: input_to_arguments(&block["input"]),
                signature: None,
            }),
            "thinking" => {
                reasoning = Some(block["thinking"].as_str().unwrap_or_default().to_string());
                if let Some(sig) = block["signature"].as_str() {
                    resp.extra
                        .insert("thinking_signature".into(), Value::String(sig.to_string()));
                }
            }
            other => ctx.degrade("content.block.type", format!("未知响应块类型: {other}")),
        }
    }

    Ok(IrMessage {
        role: IrRole::Assistant,
        content: parts_content(parts),
        tool_calls,
        reasoning_content: reasoning,
        ..Default::default()
    })
}

/// 非流式响应 JSON → IR。stop_reason 归一化后放 finish_reason，原始值放 extra["anthropic_stop_reason"]。
pub fn response_to_ir(v: &Value, ctx: &mut ConvCtx) -> Result<IrResponse, ConvertError> {
    let obj = v
        .as_object()
        .ok_or_else(|| ConvertError::Parse("响应体不是对象".into()))?;
    let mut resp = IrResponse::default();
    resp.id = v["id"].as_str().unwrap_or_default().to_string();
    resp.model = v["model"].as_str().unwrap_or_default().to_string();
    resp.created = v["created"].as_i64().unwrap_or(0); // Anthropic 无 created

    if let Some(content) = v.get("content") {
        let msg = parse_response_content(content, &mut resp, ctx).unwrap_or_else(|_| {
            ctx.degrade("content", "响应 content 解析失败，置空");
            IrMessage::default()
        });
        resp.choices.push(IrChoice {
            index: 0,
            message: msg,
            finish_reason: None,
        });
    }
    if let Some(sr) = v["stop_reason"].as_str() {
        if let Some(ch) = resp.choices.first_mut() {
            ch.finish_reason = Some(normalize_finish_reason(sr));
        }
        resp.extra.insert(
            "anthropic_stop_reason".into(),
            Value::String(sr.to_string()),
        );
    }
    if let Some(u) = v.get("usage") {
        resp.usage = Some(parse_usage(u));
    }

    // 未知响应字段进 extra（stop_reason 已单独用 anthropic_stop_reason 保留原始值）
    for (k, val) in obj {
        if !KNOWN_RESPONSE_FIELDS.contains(&k.as_str()) {
            resp.extra.insert(k.clone(), val.clone());
        }
    }

    Ok(resp)
}

// ---------------------------------------------------------------------------
// 非流式响应：IR → Anthropic JSON
// ---------------------------------------------------------------------------

/// finish_reason 反归一化为 Anthropic stop_reason 词汇。
fn reverse_finish_reason(fr: &str) -> String {
    match fr {
        "stop" => "end_turn".into(),
        "length" => "max_tokens".into(),
        "tool_calls" => "tool_use".into(),
        other => other.into(),
    }
}

fn usage_to_anthropic(u: &IrUsage, ctx: &mut ConvCtx) -> Value {
    let mut o = u.extra.clone();
    // 过滤其它协议的 usage 专属键，避免脏字段进入 Anthropic usage。
    for k in [
        "reasoning_tokens",
        "thoughtsTokenCount",
        "completion_tokens_details",
        "prompt_tokens_details",
        "input_tokens_details",
        "output_tokens_details",
        "prompt_tokens",
        "completion_tokens",
        "total_tokens",
    ] {
        o.remove(k);
    }
    // 口径归一（计价修复）：Anthropic input_tokens 本身不含缓存命中，
    // 与 IR prompt_tokens（未缓存输入）语义一致 → 直接写，不加回 cache_read。
    o.insert("input_tokens".into(), Value::from(u.prompt_tokens));
    o.insert("output_tokens".into(), Value::from(u.completion_tokens));
    if let Some(c) = u.cache_read_tokens {
        o.insert("cache_read_input_tokens".into(), Value::from(c));
    }
    if let Some(c) = u.cache_write_tokens {
        o.insert("cache_creation_input_tokens".into(), Value::from(c));
    }
    if u.total_tokens.is_some() {
        ctx.degrade("usage.total_tokens", "Anthropic 无 total_tokens");
    }
    Value::Object(o)
}

/// assistant 消息 → 响应 content blocks（thinking/text/tool_use）。
fn response_blocks(msg: &IrMessage, resp: &IrResponse, ctx: &mut ConvCtx) -> Vec<Value> {
    let mut blocks: Vec<Value> = Vec::new();
    if let Some(rc) = &msg.reasoning_content {
        let mut b = serde_json::json!({"type": "thinking", "thinking": rc});
        if let Some(sig) = msg.reasoning_signature.as_deref().or_else(|| {
            resp.extra
                .get("thinking_signature")
                .and_then(|v| v.as_str())
        }) {
            b["signature"] = Value::String(sig.to_string());
        }
        blocks.push(b);
    }
    if let Some(content) = &msg.content {
        blocks.extend(content_to_anthropic_blocks(content, ctx));
    }
    for tc in &msg.tool_calls {
        if tc.signature.is_some() {
            ctx.degrade(
                "tool_call.signature",
                "Anthropic tool_use 无签名槽位，供应商工具签名丢失",
            );
        }
        blocks.push(tool_use_block(tc));
    }
    blocks
}

/// IR → 非流式响应 JSON。
pub fn response_from_ir(resp: &IrResponse, ctx: &mut ConvCtx) -> Result<Value, ConvertError> {
    let mut body = resp.extra.clone();
    // 移除内部标记，避免作为未知顶层字段导出。
    body.remove("anthropic_stop_reason");
    body.remove("thinking_signature");

    body.insert("id".into(), Value::String(resp.id.clone()));
    body.insert("type".into(), Value::String("message".into()));
    body.insert("role".into(), Value::String("assistant".into()));

    let (msg, finish_reason) = match resp.choices.first() {
        Some(c) => (&c.message, c.finish_reason.as_deref()),
        None => (&IrMessage::default(), None),
    };
    if resp.choices.len() > 1 {
        // Anthropic 响应单候选语义（此前静默截断）
        ctx.degrade(
            "choices",
            format!("多候选（{}）仅取首个，其余丢弃", resp.choices.len()),
        );
    }
    body.insert(
        "content".into(),
        Value::Array(response_blocks(msg, resp, ctx)),
    );
    body.insert("model".into(), Value::String(resp.model.clone()));

    // stop_reason：优先用入站保留的原始值（stop_sequence 等；  修复语义回写丢失）；
    // 无 finish 信息时不伪造 end_turn（此前 unwrap_or_else 恒补 end_turn）。
    let raw_sr = resp
        .extra
        .get("anthropic_stop_reason")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty());
    let sr: Option<String> = match (raw_sr, finish_reason) {
        (Some(raw), _) => {
            if raw == "stop_sequence" {
                ctx.degrade(
                    "stop_sequence",
                    "stop_sequence 原始值未保留，stop_sequence 字段回写为 null",
                );
            }
            Some(raw.to_string())
        }
        (None, Some(fr)) => Some(reverse_finish_reason(fr)),
        (None, None) => None,
    };
    match sr {
        Some(s) => body.insert("stop_reason".into(), Value::String(s)),
        None => body.insert("stop_reason".into(), Value::Null),
    };
    body.insert("stop_sequence".into(), Value::Null);

    if let Some(u) = &resp.usage {
        body.insert("usage".into(), usage_to_anthropic(u, ctx));
    }

    Ok(Value::Object(body))
}

// ---------------------------------------------------------------------------
// 流式 chunk
// ---------------------------------------------------------------------------

/// Anthropic 流式状态（双向复用）：
/// - 入站（Anthropic 流 → IR chunk）：id/model、usage 累积、content block 索引 ↔ 工具序号映射。
/// - 出站（IR chunk → Anthropic 事件）：message_start 是否已发、各内容块 open/index、消息停止标记。
#[derive(Debug, Default)]
pub struct StreamState {
    pub id: String,
    pub model: String,
    pub usage: IrUsage,
    // 入站：content block index → 工具调用序号
    pub block_to_tool: HashMap<u64, u32>,
    pub next_tool_index: u32,
    // 出站：内容块编排
    pub message_start_emitted: bool,
    pub message_stop_emitted: bool,
    message_delta_emitted: bool,
    pub next_block_index: u32,
    /// 当前唯一打开的内容块（Anthropic 协议要求任一时刻至多一个块打开，
    /// 严格 start→delta*→stop 顺序；此前 text/thinking/tool 块可并行打开，产生
    /// index N 未 stop 即 start N+1 的非法序列）。
    open_block: Option<OpenBlock>,
    /// 工具调用序号 → 最近分配的块 index（交错重开时更新）
    tool_block_of: HashMap<u32, u32>,
    /// 工具调用序号 → (id, name) 元数据（后续增量不再携带，重开块时兜底）
    tool_meta: HashMap<u32, (String, String)>,
    /// finish 已收但本帧无 usage：延迟 message_delta 至 usage 尾帧或 stream_end
    /// （OpenAI include_usage 下 usage 在 finish 后的独立尾帧）
    pending_finish: Option<String>,
}

/// 出站当前打开的内容块。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpenBlock {
    Text(u32),
    Thinking(u32),
    Tool(u32),
}

/// 关闭当前打开的块（如有），返回应追加的 content_block_stop 事件。
fn close_open_block(st: &mut StreamState) -> Option<Value> {
    let b = st.open_block.take()?;
    let idx = match b {
        OpenBlock::Text(i) | OpenBlock::Thinking(i) | OpenBlock::Tool(i) => i,
    };
    Some(content_block_stop(idx))
}

fn event_str(v: Value) -> Result<String, ConvertError> {
    serde_json::to_string(&v).map_err(|e| ConvertError::Parse(e.to_string()))
}

/// SSE data 载荷 → IR chunk；无业务内容（ping/text 空帧/stop）返回 Ok(None)。
pub fn chunk_to_ir(
    data: &str,
    st: &mut StreamState,
    ctx: &mut ConvCtx,
) -> Result<Option<IrChunk>, ConvertError> {
    let v: Value = serde_json::from_str(data).map_err(|e| ConvertError::Parse(e.to_string()))?;
    let _obj = v
        .as_object()
        .ok_or_else(|| ConvertError::Parse("chunk 不是对象".into()))?;
    let etype = v["type"].as_str().unwrap_or_default();

    match etype {
        "message_start" => {
            let msg = &v["message"];
            st.id = msg["id"].as_str().unwrap_or_default().to_string();
            st.model = msg["model"].as_str().unwrap_or_default().to_string();
            if let Some(u) = msg.get("usage") {
                st.usage = parse_usage(u);
            }
            let mut chunk = IrChunk::default();
            chunk.id = st.id.clone();
            chunk.model = st.model.clone();
            let delta = IrDelta {
                role: Some(IrRole::Assistant),
                ..Default::default()
            };
            chunk.choices.push(IrChunkChoice {
                index: 0,
                delta,
                finish_reason: None,
            });
            Ok(Some(chunk))
        }
        "content_block_start" => {
            let idx = v["index"].as_u64().unwrap_or(0);
            let bt = v["content_block"]["type"].as_str().unwrap_or_default();
            match bt {
                // text/thinking 空帧跳过（其增量经 content_block_delta 给出）
                "text" => Ok(None),
                "thinking" => Ok(None),
                "tool_use" => {
                    let tool_idx = st.next_tool_index;
                    st.next_tool_index += 1;
                    st.block_to_tool.insert(idx, tool_idx);
                    let mut chunk = IrChunk::default();
                    chunk.id = st.id.clone();
                    chunk.model = st.model.clone();
                    let delta = IrDelta {
                        tool_calls: vec![IrToolCallDelta {
                            index: tool_idx,
                            id: v["content_block"]["id"].as_str().map(String::from),
                            name: v["content_block"]["name"].as_str().map(String::from),
                            arguments: None,
                            signature: None,
                        }],
                        ..Default::default()
                    };
                    chunk.choices.push(IrChunkChoice {
                        index: 0,
                        delta,
                        finish_reason: None,
                    });
                    Ok(Some(chunk))
                }
                other => {
                    ctx.degrade(
                        "stream.content_block_start.type",
                        format!("未知内容块类型: {other}"),
                    );
                    Ok(None)
                }
            }
        }
        "content_block_delta" => {
            let idx = v["index"].as_u64().unwrap_or(0);
            let dt = v["delta"]["type"].as_str().unwrap_or_default();
            let mut delta = IrDelta::default();
            match dt {
                "text_delta" => {
                    delta.content =
                        Some(v["delta"]["text"].as_str().unwrap_or_default().to_string())
                }
                "thinking_delta" => {
                    delta.reasoning_content = Some(
                        v["delta"]["thinking"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                    )
                }
                "input_json_delta" => {
                    // 未登记的内容块 index（content_block_start 未到/不匹配）：此前静默归入
                    // 工具 0 且无日志，现记 degrade 并丢弃该增量，避免拼错工具。
                    let Some(&tool_idx) = st.block_to_tool.get(&idx) else {
                        ctx.degrade(
                            "stream.content_block_delta",
                            format!("未登记的内容块 index，丢弃工具增量: {idx}"),
                        );
                        return Ok(None);
                    };
                    delta.tool_calls.push(IrToolCallDelta {
                        index: tool_idx,
                        id: None,
                        name: None,
                        signature: None,
                        arguments: Some(
                            v["delta"]["partial_json"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string(),
                        ),
                    });
                }
                other => {
                    ctx.degrade(
                        "stream.content_block_delta.type",
                        format!("未知增量类型: {other}"),
                    );
                    return Ok(None);
                }
            }
            let mut chunk = IrChunk::default();
            chunk.id = st.id.clone();
            chunk.model = st.model.clone();
            chunk.choices.push(IrChunkChoice {
                index: 0,
                delta,
                finish_reason: None,
            });
            Ok(Some(chunk))
        }
        "content_block_stop" => {
            if let Some(idx) = v["index"].as_u64() {
                st.block_to_tool.remove(&idx);
            }
            Ok(None)
        }
        "message_delta" => {
            if let Some(u) = v.get("usage") {
                // output_tokens 为「截至当前累计」值：多次 delta 用 max 而非累加，防虚增
                let ot = u["output_tokens"].as_u64().unwrap_or(0);
                st.usage.completion_tokens = st.usage.completion_tokens.max(ot);
                if let Some(c) = u["cache_read_input_tokens"].as_u64() {
                    st.usage.cache_read_tokens = Some(c);
                }
                if let Some(c) = u["cache_creation_input_tokens"].as_u64() {
                    st.usage.cache_write_tokens = Some(c);
                }
            }
            let mut chunk = IrChunk::default();
            chunk.id = st.id.clone();
            chunk.model = st.model.clone();
            let mut choice = IrChunkChoice::default();
            if let Some(sr) = v["delta"]["stop_reason"].as_str() {
                choice.finish_reason = Some(normalize_finish_reason(sr));
            }
            choice.delta = IrDelta::default();
            chunk.choices.push(choice);
            chunk.usage = Some(st.usage.clone());
            Ok(Some(chunk))
        }
        "message_stop" => {
            st.message_stop_emitted = true;
            Ok(None)
        }
        "ping" => Ok(None),
        // 上游流式错误：此前返回 Err 被上层 warn 后丢弃，下游收不到任何
        // 失败信号。现映射为 finish=failed 的终止 chunk，由出站侧发各协议的失败终止。
        "error" => {
            let msg = v["error"]["message"].as_str().unwrap_or("未知错误");
            ctx.degrade("stream.error", format!("Anthropic 流错误: {msg}"));
            let mut chunk = IrChunk::default();
            chunk.id = st.id.clone();
            chunk.model = st.model.clone();
            chunk.choices.push(IrChunkChoice {
                index: 0,
                delta: IrDelta::default(),
                finish_reason: Some("failed".into()),
            });
            chunk.usage = Some(st.usage.clone());
            Ok(Some(chunk))
        }
        other => {
            ctx.degrade("stream.event.type", format!("未知事件: {other}"));
            Ok(None)
        }
    }
}

fn message_start_event(st: &StreamState) -> Value {
    let mut usage = Map::new();
    usage.insert("input_tokens".into(), Value::from(st.usage.prompt_tokens));
    usage.insert(
        "output_tokens".into(),
        Value::from(st.usage.completion_tokens),
    );
    if let Some(c) = st.usage.cache_read_tokens {
        usage.insert("cache_read_input_tokens".into(), Value::from(c));
    }
    if let Some(c) = st.usage.cache_write_tokens {
        usage.insert("cache_creation_input_tokens".into(), Value::from(c));
    }
    serde_json::json!({
        "type": "message_start",
        "message": {
            "id": st.id,
            "type": "message",
            "role": "assistant",
            "model": st.model,
            "content": [],
            "usage": usage,
            "stop_reason": null,
            "stop_sequence": null,
        }
    })
}

fn content_block_start_text(idx: u32) -> Value {
    serde_json::json!({"type": "content_block_start", "index": idx, "content_block": {"type": "text", "text": ""}})
}

fn content_block_delta_text(idx: u32, text: &str) -> Value {
    serde_json::json!({"type": "content_block_delta", "index": idx, "delta": {"type": "text_delta", "text": text}})
}

fn content_block_start_thinking(idx: u32) -> Value {
    serde_json::json!({"type": "content_block_start", "index": idx, "content_block": {"type": "thinking", "thinking": "", "signature": ""}})
}

fn content_block_delta_thinking(idx: u32, thinking: &str) -> Value {
    serde_json::json!({"type": "content_block_delta", "index": idx, "delta": {"type": "thinking_delta", "thinking": thinking}})
}

fn content_block_start_tool_use(idx: u32, tc: &IrToolCallDelta) -> Value {
    let mut cb = Map::new();
    cb.insert("type".into(), Value::String("tool_use".into()));
    cb.insert(
        "id".into(),
        Value::String(tc.id.clone().unwrap_or_default()),
    );
    cb.insert(
        "name".into(),
        Value::String(tc.name.clone().unwrap_or_default()),
    );
    cb.insert("input".into(), json_object());
    serde_json::json!({"type": "content_block_start", "index": idx, "content_block": Value::Object(cb)})
}

fn content_block_delta_input_json(idx: u32, tc: &IrToolCallDelta) -> Value {
    serde_json::json!({
        "type": "content_block_delta",
        "index": idx,
        "delta": {"type": "input_json_delta", "partial_json": tc.arguments.clone().unwrap_or_default()},
    })
}

fn content_block_stop(idx: u32) -> Value {
    serde_json::json!({"type": "content_block_stop", "index": idx})
}

fn message_delta_event(fr: &str, st: &StreamState) -> Value {
    let sr = reverse_finish_reason(fr);
    let mut usage = Map::new();
    usage.insert("input_tokens".into(), Value::from(st.usage.prompt_tokens));
    usage.insert(
        "output_tokens".into(),
        Value::from(st.usage.completion_tokens),
    );
    if let Some(c) = st.usage.cache_read_tokens {
        usage.insert("cache_read_input_tokens".into(), Value::from(c));
    }
    if let Some(c) = st.usage.cache_write_tokens {
        usage.insert("cache_creation_input_tokens".into(), Value::from(c));
    }
    serde_json::json!({
        "type": "message_delta",
        "delta": {"stop_reason": sr, "stop_sequence": null},
        "usage": usage,
    })
}

/// 无 stop_reason 的 message_delta（流截断/失败兜底：Anthropic stop_reason 可空）。
fn message_delta_end_event(st: &StreamState) -> Value {
    let mut usage = Map::new();
    usage.insert(
        "output_tokens".into(),
        Value::from(st.usage.completion_tokens),
    );
    serde_json::json!({
        "type": "message_delta",
        "delta": {"stop_reason": null, "stop_sequence": null},
        "usage": usage,
    })
}

fn message_stop_event() -> Value {
    serde_json::json!({"type": "message_stop"})
}

/// IR chunk → Anthropic 事件 JSON 字符串列表。事件序列保证合法（start→delta*→stop，
/// 任一时刻至多一个块打开）。
pub fn chunk_from_ir(
    chunk: &IrChunk,
    st: &mut StreamState,
    ctx: &mut ConvCtx,
) -> Result<Vec<String>, ConvertError> {
    let mut events: Vec<String> = Vec::new();

    // 首个 chunk 产出 message_start
    if !st.message_start_emitted {
        st.message_start_emitted = true;
        st.id = chunk.id.clone();
        st.model = chunk.model.clone();
        if let Some(u) = &chunk.usage {
            st.usage.prompt_tokens = u.prompt_tokens;
            st.usage.cache_read_tokens = u.cache_read_tokens;
            st.usage.cache_write_tokens = u.cache_write_tokens;
        }
        events.push(event_str(message_start_event(st))?);
    }

    let (delta, finish_reason) = match chunk.choices.first() {
        Some(c) => (&c.delta, c.finish_reason.as_deref()),
        None => (&IrDelta::default(), None),
    };

    // 文本增量（开启前关闭当前打开的其它块）
    if let Some(text) = &delta.content {
        if !matches!(st.open_block, Some(OpenBlock::Text(_))) {
            if let Some(ev) = close_open_block(st) {
                events.push(event_str(ev)?);
            }
            let idx = st.next_block_index;
            st.next_block_index += 1;
            st.open_block = Some(OpenBlock::Text(idx));
            events.push(event_str(content_block_start_text(idx))?);
        }
        // 热路径不用 unreachable!：状态异常时记降级并跳过该增量，绝不让响应流 panic
        match st.open_block {
            Some(OpenBlock::Text(idx)) => {
                events.push(event_str(content_block_delta_text(idx, text))?);
            }
            _ => {
                ctx.degrade("stream.text_block", "文本块未打开，跳过该文本增量");
            }
        }
    }

    // 思考增量（同理）
    if let Some(rc) = &delta.reasoning_content {
        if !matches!(st.open_block, Some(OpenBlock::Thinking(_))) {
            if let Some(ev) = close_open_block(st) {
                events.push(event_str(ev)?);
            }
            let idx = st.next_block_index;
            st.next_block_index += 1;
            st.open_block = Some(OpenBlock::Thinking(idx));
            events.push(event_str(content_block_start_thinking(idx))?);
        }
        // 同文本增量：状态异常记降级跳过，不 panic
        match st.open_block {
            Some(OpenBlock::Thinking(idx)) => {
                events.push(event_str(content_block_delta_thinking(idx, rc))?);
            }
            _ => {
                ctx.degrade("stream.thinking_block", "思考块未打开，跳过该思考增量");
            }
        }
    }

    // 工具调用增量（开启前关闭当前打开的其它块；同一工具交错重开时拆分新块并记 degrade）
    for tc in &delta.tool_calls {
        // id/name 仅首个增量携带，入元数据表兜底
        let meta = st.tool_meta.entry(tc.index).or_default();
        if let Some(id) = &tc.id {
            meta.0 = id.clone();
        }
        if let Some(name) = &tc.name {
            meta.1 = name.clone();
        }

        let block_idx = match st.tool_block_of.get(&tc.index).copied() {
            Some(b) if st.open_block == Some(OpenBlock::Tool(b)) => b,
            existed => {
                if let Some(ev) = close_open_block(st) {
                    events.push(event_str(ev)?);
                }
                if existed.is_some() {
                    ctx.degrade(
                        "stream.tool_calls",
                        "并行工具调用增量交错，拆分为多个 tool_use 块",
                    );
                }
                let b = st.next_block_index;
                st.next_block_index += 1;
                st.tool_block_of.insert(tc.index, b);
                st.open_block = Some(OpenBlock::Tool(b));
                // content_block_start 需要 id/name：增量缺省时用元数据兜底
                let (id, name) = st.tool_meta.get(&tc.index).cloned().unwrap_or_default();
                let tc_full = IrToolCallDelta {
                    index: tc.index,
                    id: tc
                        .id
                        .clone()
                        .or_else(|| if id.is_empty() { None } else { Some(id) }),
                    name: tc
                        .name
                        .clone()
                        .or_else(|| if name.is_empty() { None } else { Some(name) }),
                    arguments: tc.arguments.clone(),
                    // Anthropic tool_use 无签名槽位（ThinkingBlock 的 signature 语义不同）
                    signature: None,
                };
                events.push(event_str(content_block_start_tool_use(b, &tc_full))?);
                b
            }
        };
        events.push(event_str(content_block_delta_input_json(block_idx, tc))?);
    }

    // usage 累积（IR usage 为截至该 chunk 的累计值 → 取 max，防多次携带时翻倍）
    if let Some(u) = &chunk.usage {
        st.usage.prompt_tokens = u.prompt_tokens;
        st.usage.completion_tokens = st.usage.completion_tokens.max(u.completion_tokens);
        st.usage.cache_read_tokens = u.cache_read_tokens.or(st.usage.cache_read_tokens);
        st.usage.cache_write_tokens = u.cache_write_tokens.or(st.usage.cache_write_tokens);
    }

    // finish_reason：关闭当前打开的块，再发 message_delta。
    // 本帧无 usage（OpenAI 系 usage 尾帧未至）时延迟到 usage 尾帧或 stream_end，
    // 用最终累计值发出——否则 input/output 恒 0，计费与客户端统计全丢。
    if let Some(fr) = finish_reason {
        if let Some(ev) = close_open_block(st) {
            events.push(event_str(ev)?);
        }
        // failed 无 Anthropic 合法 stop_reason（inbound 侧已记 degrade），stop_reason 置 null
        if fr == "failed" {
            events.push(event_str(message_delta_end_event(st))?);
            st.message_delta_emitted = true;
        } else if chunk.usage.is_some() {
            events.push(event_str(message_delta_event(fr, st))?);
            st.message_delta_emitted = true;
        } else {
            st.pending_finish = Some(fr.to_string());
        }
    } else if st.pending_finish.is_some() && chunk.usage.is_some() && !st.message_delta_emitted {
        // usage 尾帧到达：补发延迟的 message_delta
        let fr = st.pending_finish.take().unwrap_or_default();
        events.push(event_str(message_delta_event(&fr, st))?);
        st.message_delta_emitted = true;
    }

    Ok(events)
}

impl StreamState {
    /// 流传输中断（上游连接错误）：标记 failed。
    pub fn mark_failed(&mut self) {
        if !self.message_delta_emitted {
            self.pending_finish = Some("failed".into());
        }
    }
}

/// 流终止：补全终止序列（此前只发 message_stop，流截断时打开的块与
/// message_delta 缺失，事件序列不完整、下游解析器可能挂起）。
pub fn stream_end(st: &mut StreamState, _ctx: &mut ConvCtx) -> Result<Vec<String>, ConvertError> {
    let mut events: Vec<String> = Vec::new();
    if let Some(ev) = close_open_block(st) {
        events.push(event_str(ev)?);
    }
    if st.message_start_emitted && !st.message_delta_emitted {
        match st.pending_finish.take() {
            // failed 无合法 stop_reason → null（与 chunk 路径 failed 分支一致）
            Some(fr) if fr == "failed" => events.push(event_str(message_delta_end_event(st))?),
            Some(fr) => events.push(event_str(message_delta_event(&fr, st))?),
            None => events.push(event_str(message_delta_end_event(st))?),
        }
        st.message_delta_emitted = true;
    }
    // 从未发出 message_start（上游流立即结束）则不补任何事件：裸 message_stop 本身非法。
    if st.message_start_emitted && !st.message_stop_emitted {
        st.message_stop_emitted = true;
        events.push(event_str(message_stop_event())?);
    }
    Ok(events)
}

#[cfg(test)]
mod stream_usage_tests {
    use super::*;
    use crate::protocol::ir::{IrChunk, IrChunkChoice, IrDelta, IrUsage};

    fn ctx() -> ConvCtx {
        ConvCtx::new()
    }
    fn mk(text: Option<&str>, finish: Option<&str>, usage: Option<(u64, u64)>) -> IrChunk {
        IrChunk {
            id: "msg_1".into(),
            model: "claude-x".into(),
            created: 1,
            choices: vec![IrChunkChoice {
                index: 0,
                delta: IrDelta {
                    content: text.map(String::from),
                    ..Default::default()
                },
                finish_reason: finish.map(String::from),
            }],
            usage: usage.map(|(p, ct)| IrUsage {
                prompt_tokens: p,
                completion_tokens: ct,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    ///   回归：OpenAI 源 include_usage——finish 帧无 usage，
    /// message_delta 必须延迟到 usage 尾帧并携带最终累计值（input+output 非 0）。
    #[test]
    fn message_delta_waits_for_usage_tail() {
        let mut c = ctx();
        let mut st = StreamState::default();
        let mut all: Vec<serde_json::Value> = vec![];
        for ch in [mk(Some("hi"), None, None), mk(None, Some("stop"), None)] {
            for e in chunk_from_ir(&ch, &mut st, &mut c).unwrap() {
                all.push(serde_json::from_str(&e).unwrap());
            }
        }
        // finish 后不应有 message_delta
        assert!(!all.iter().any(|e| e["type"] == "message_delta"));
        for e in chunk_from_ir(&mk(None, None, Some((11, 7))), &mut st, &mut c).unwrap() {
            all.push(serde_json::from_str(&e).unwrap());
        }
        let delta = all.iter().find(|e| e["type"] == "message_delta").unwrap();
        assert_eq!(delta["usage"]["input_tokens"], 11);
        assert_eq!(delta["usage"]["output_tokens"], 7);
        assert_eq!(delta["delta"]["stop_reason"], "end_turn");
    }

    /// 流传输中断 mark_failed → message_delta(stop_reason=null) + message_stop。
    #[test]
    fn stream_fail_end_emits_null_stop_delta() {
        let mut c = ctx();
        let mut st = StreamState::default();
        let ch = IrChunk {
            id: "msg".into(),
            model: "claude".into(),
            created: 1,
            choices: vec![IrChunkChoice {
                index: 0,
                delta: IrDelta {
                    content: Some("hi".into()),
                    ..Default::default()
                },
                finish_reason: None,
            }],
            ..Default::default()
        };
        chunk_from_ir(&ch, &mut st, &mut c).unwrap();
        st.mark_failed();
        let end = stream_end(&mut st, &mut c).unwrap();
        let types: Vec<String> = end
            .iter()
            .map(|e| {
                serde_json::from_str::<serde_json::Value>(e).unwrap()["type"]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect();
        assert!(types.iter().any(|t| t == "message_delta"));
        assert!(types.iter().any(|t| t == "message_stop"));
        let delta = end
            .iter()
            .map(|e| serde_json::from_str::<serde_json::Value>(e).unwrap())
            .find(|v| v["type"] == "message_delta")
            .unwrap();
        assert!(delta["delta"]["stop_reason"].is_null());
    }

    /// 无 usage 尾帧（未开 include_usage）：stream_end 兜底发 message_delta。
    #[test]
    fn message_delta_fallback_at_stream_end() {
        let mut c = ctx();
        let mut st = StreamState::default();
        for e in chunk_from_ir(&mk(Some("hi"), Some("stop"), None), &mut st, &mut c).unwrap() {
            let v: serde_json::Value = serde_json::from_str(&e).unwrap();
            assert_ne!(v["type"], "message_delta");
        }
        let end = stream_end(&mut st, &mut c).unwrap();
        let types: Vec<String> = end
            .iter()
            .map(|e| {
                serde_json::from_str::<serde_json::Value>(e).unwrap()["type"]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect();
        assert!(types.iter().any(|t| t == "message_delta"));
        assert!(types.iter().any(|t| t == "message_stop"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> ConvCtx {
        ConvCtx::new()
    }

    #[test]
    fn text_request_roundtrip() {
        let j = serde_json::json!({
            "model": "claude-3-5-sonnet",
            "max_tokens": 1024,
            "system": "You are helpful.",
            "messages": [
                {"role": "user", "content": "Hello"},
                {"role": "assistant", "content": "Hi there"}
            ],
            "temperature": 0.7,
            "top_p": 0.9,
            "top_k": 40,
            "stop_sequences": ["END"],
            "stream": false,
        });
        let mut c = ctx();
        let req = request_to_ir(&j, &mut c).unwrap();
        assert_eq!(req.model, "claude-3-5-sonnet");
        assert_eq!(req.max_tokens, Some(1024));
        assert_eq!(req.messages[0].role, IrRole::System);
        assert_eq!(
            req.messages[0].content,
            Some(IrContent::Text("You are helpful.".into()))
        );
        assert_eq!(req.messages[1].role, IrRole::User);
        assert_eq!(
            req.messages[1].content,
            Some(IrContent::Text("Hello".into()))
        );
        assert_eq!(
            req.messages[2].content,
            Some(IrContent::Text("Hi there".into()))
        );
        assert_eq!(req.ext.top_k, Some(40));
        assert_eq!(req.stop, Some(vec!["END".to_string()]));

        let back = request_from_ir(&req, &mut c).unwrap();
        let req2 = request_to_ir(&back, &mut c).unwrap();
        assert_eq!(req, req2);
    }

    #[test]
    fn mid_conversation_system_roundtrip() {
        let j = serde_json::json!({
            "model": "claude-opus-5-5",
            "max_tokens": 1024,
            "system": "top",
            "messages": [
                {"role": "user", "content": "hi"},
                {"role": "system", "content": "from now on be terse"},
                {"role": "assistant", "content": "ok"},
                {"role": "user", "content": "go"}
            ]
        });
        let mut c = ctx();
        let req = request_to_ir(&j, &mut c).unwrap();
        assert_eq!(req.messages[0].role, IrRole::System);
        assert_eq!(req.messages[2].role, IrRole::System);
        assert_eq!(
            req.messages[2].content,
            Some(IrContent::Text("from now on be terse".into()))
        );

        let back = request_from_ir(&req, &mut c).unwrap();
        assert_eq!(back["system"], "top");
        let msgs = back["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 4);
        assert_eq!(msgs[1]["role"], "system");
        assert_eq!(msgs[1]["content"], "from now on be terse");

        let req2 = request_to_ir(&back, &mut c).unwrap();
        assert_eq!(req, req2);
    }

    #[test]
    fn responses_instructions_appended_after_input_for_anthropic() {
        let j = serde_json::json!({
            "model": "gpt-6.2",
            "instructions": "be terse",
            "input": "hi"
        });
        let mut c = ctx();
        let req = crate::protocol::responses::request_to_ir(&j, &mut c).unwrap();
        let back = request_from_ir(&req, &mut c).unwrap();
        assert!(back.get("system").is_none());
        let msgs = back["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0]["role"], "user");
        assert_eq!(msgs[1]["role"], "system");
        assert_eq!(msgs[1]["content"], "be terse");
    }

    #[test]
    fn responses_leading_developer_and_instructions_split_for_anthropic() {
        let j = serde_json::json!({
            "model": "gpt-6.2",
            "instructions": "request instruction",
            "input": [
                {"type": "message", "role": "developer", "content": "stable developer prompt"},
                {"type": "message", "role": "user", "content": "hi"}
            ]
        });
        let mut c = ctx();
        let req = crate::protocol::responses::request_to_ir(&j, &mut c).unwrap();
        let back = request_from_ir(&req, &mut c).unwrap();
        assert_eq!(back["system"], "stable developer prompt");
        let msgs = back["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0]["role"], "user");
        assert_eq!(msgs[1]["role"], "system");
        assert_eq!(msgs[1]["content"], "request instruction");
    }

    #[test]
    fn responses_instructions_fall_back_when_last_is_assistant() {
        let j = serde_json::json!({
            "model": "gpt-6.2",
            "instructions": "be terse",
            "input": [
                {"type": "message", "role": "user", "content": "hi"},
                {"type": "message", "role": "assistant", "content": "ok"}
            ]
        });
        let mut c = ctx();
        let req = crate::protocol::responses::request_to_ir(&j, &mut c).unwrap();
        let back = request_from_ir(&req, &mut c).unwrap();
        assert_eq!(back["system"], "be terse");
        let msgs = back["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[1]["role"], "assistant");
        assert!(c
            .degraded_header()
            .unwrap_or_default()
            .contains("instructions"));
    }

    #[test]
    fn mid_system_invalid_placement_falls_back_to_top_level() {
        let j = serde_json::json!({
            "model": "claude-opus-5-5",
            "max_tokens": 100,
            "messages": [
                {"role": "assistant", "content": "hello"},
                {"role": "system", "content": "late instruction"},
                {"role": "user", "content": "hi"}
            ]
        });
        let mut c = ctx();
        let req = request_to_ir(&j, &mut c).unwrap();
        let back = request_from_ir(&req, &mut c).unwrap();
        assert_eq!(back["system"], "late instruction");
        let msgs = back["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0]["role"], "assistant");
        assert!(c
            .degraded_header()
            .unwrap_or_default()
            .contains("message.system"));
    }

    #[test]
    fn responses_mid_developer_becomes_anthropic_system_message() {
        let j = serde_json::json!({
            "model": "gpt-5",
            "instructions": "top",
            "input": [
                {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "hi"}]},
                {"type": "message", "role": "developer", "content": [{"type": "input_text", "text": "be terse"}]},
                {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "ok"}]}
            ]
        });
        let mut c = ctx();
        let req = crate::protocol::responses::request_to_ir(&j, &mut c).unwrap();
        let back = request_from_ir(&req, &mut c).unwrap();
        assert_eq!(back["system"], "top");
        let msgs = back["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[1]["role"], "system");
        assert_eq!(msgs[1]["content"], "be terse");
    }

    #[test]
    fn image_url_and_base64_roundtrip() {
        let j = serde_json::json!({
            "model": "claude-3-5-sonnet",
            "max_tokens": 100,
            "messages": [{
                "role": "user",
                "content": [
                    {"type": "text", "text": "what is this?"},
                    {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AAAABBBB"}},
                    {"type": "image", "source": {"type": "url", "url": "https://example.com/a.png"}}
                ]
            }]
        });
        let mut c = ctx();
        let req = request_to_ir(&j, &mut c).unwrap();
        let content = req.messages[0].content.as_ref().unwrap();
        let parts = match content {
            IrContent::Parts(p) => p,
            other => panic!("应为 Parts: {other:?}"),
        };
        assert_eq!(parts.len(), 3);
        assert_eq!(
            parts[1],
            IrPart::ImageInline {
                media_type: "image/png".into(),
                data: "AAAABBBB".into()
            }
        );
        assert_eq!(
            parts[2],
            IrPart::ImageUrl {
                url: "https://example.com/a.png".into()
            }
        );

        let back = request_from_ir(&req, &mut c).unwrap();
        let req2 = request_to_ir(&back, &mut c).unwrap();
        assert_eq!(req, req2);
    }

    #[test]
    fn tools_definitions_calls_and_results() {
        let j = serde_json::json!({
            "model": "claude-3-5-sonnet",
            "max_tokens": 100,
            "messages": [
                {"role": "user", "content": "weather in bj?"},
                {
                    "role": "assistant",
                    "content": [
                        {"type": "thinking", "thinking": "need tool", "signature": "sig_abc"},
                        {"type": "text", "text": "let me check"},
                        {"type": "tool_use", "id": "toolu_1", "name": "get_weather", "input": {"city": "bj"}}
                    ]
                },
                {
                    "role": "user",
                    "content": [{"type": "tool_result", "tool_use_id": "toolu_1", "content": "sunny"}]
                }
            ],
            "tools": [{
                "name": "get_weather",
                "description": "get weather",
                "input_schema": {"type": "object", "properties": {"city": {"type": "string"}}}
            }],
            "tool_choice": {"type": "auto"}
        });
        let mut c = ctx();
        let req = request_to_ir(&j, &mut c).unwrap();
        assert_eq!(req.tools.len(), 1);
        assert_eq!(req.tools[0].name, "get_weather");
        assert_eq!(
            req.tools[0].parameters["properties"]["city"]["type"],
            "string"
        );
        assert_eq!(req.tool_choice, Some(serde_json::json!("auto")));

        let asst = &req.messages[1];
        assert_eq!(asst.reasoning_content.as_deref(), Some("need tool"));
        assert_eq!(asst.content, Some(IrContent::Text("let me check".into())));
        assert_eq!(asst.tool_calls.len(), 1);
        assert_eq!(asst.tool_calls[0].id, "toolu_1");
        assert_eq!(asst.tool_calls[0].name, "get_weather");
        assert_eq!(asst.tool_calls[0].arguments, "{\"city\":\"bj\"}");

        // tool_result → 独立 Tool 消息
        let tool_msg = req.messages[2].clone();
        assert_eq!(tool_msg.role, IrRole::Tool);
        assert_eq!(tool_msg.tool_call_id.as_deref(), Some("toolu_1"));
        assert_eq!(tool_msg.content, Some(IrContent::Text("sunny".into())));

        let back = request_from_ir(&req, &mut c).unwrap();
        let req2 = request_to_ir(&back, &mut c).unwrap();
        assert_eq!(req, req2);
    }

    #[test]
    fn system_with_cache_control() {
        let j = serde_json::json!({
            "model": "claude-3-5-sonnet",
            "max_tokens": 100,
            "system": [{
                "type": "text",
                "text": "You are a helpful assistant",
                "cache_control": {"type": "ephemeral"}
            }],
            "messages": [{"role": "user", "content": "hi"}]
        });
        let mut c = ctx();
        let req = request_to_ir(&j, &mut c).unwrap();
        assert_eq!(req.messages[0].role, IrRole::System);
        assert_eq!(
            req.messages[0].content,
            Some(IrContent::Text("You are a helpful assistant".into()))
        );
        assert_eq!(
            req.ext.cache_control,
            Some(serde_json::json!({"type": "ephemeral"}))
        );

        let back = request_from_ir(&req, &mut c).unwrap();
        assert!(back["system"].is_array());
        assert_eq!(back["system"][0]["text"], "You are a helpful assistant");
        assert_eq!(back["system"][0]["cache_control"]["type"], "ephemeral");

        let req2 = request_to_ir(&back, &mut c).unwrap();
        assert_eq!(req, req2);
    }

    #[test]
    fn thinking_signature_preserved() {
        let j = serde_json::json!({
            "model": "claude-3-5-sonnet",
            "max_tokens": 100,
            "thinking": {"type": "enabled", "budget_tokens": 1024},
            "messages": [
                {"role": "user", "content": "solve"},
                {
                    "role": "assistant",
                    "content": [
                        {"type": "thinking", "thinking": "let me think", "signature": "sig_xyz"},
                        {"type": "text", "text": "answer"}
                    ]
                }
            ]
        });
        let mut c = ctx();
        let req = request_to_ir(&j, &mut c).unwrap();
        assert_eq!(
            req.ext.thinking,
            Some(serde_json::json!({"type": "enabled", "budget_tokens": 1024}))
        );
        let asst = &req.messages[1];
        assert_eq!(asst.reasoning_content.as_deref(), Some("let me think"));
        assert_eq!(req.ext.extra["thinking_signature"], "sig_xyz");

        // 回写保留 signature 与 thinking 顶层字段
        let back = request_from_ir(&req, &mut c).unwrap();
        assert_eq!(back["thinking"]["type"], "enabled");
        let content = back["messages"][1]["content"].as_array().unwrap();
        assert_eq!(content[0]["type"], "thinking");
        assert_eq!(content[0]["thinking"], "let me think");
        assert_eq!(content[0]["signature"], "sig_xyz");

        let req2 = request_to_ir(&back, &mut c).unwrap();
        assert_eq!(req, req2);
    }

    #[test]
    fn max_tokens_default_fill_and_degrade() {
        let req = IrRequest {
            model: "m".into(),
            messages: vec![IrMessage {
                role: IrRole::User,
                content: Some(IrContent::Text("hi".into())),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut c = ctx();
        let back = request_from_ir(&req, &mut c).unwrap();
        assert_eq!(back["max_tokens"], 65536);
        assert!(c.degraded.iter().any(|d| d.field == "max_tokens"));
    }

    #[test]
    fn degrade_on_unmappable_fields() {
        let req = IrRequest {
            model: "m".into(),
            response_format: Some(serde_json::json!({"type": "json"})),
            seed: Some(42),
            n: Some(1),
            ext: IrExt {
                web_search: Some(serde_json::json!({"a": 1})),
                service_tier: Some("scale".into()),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut c = ctx();
        request_from_ir(&req, &mut c).unwrap();
        let fields: Vec<&str> = c.degraded.iter().map(|d| d.field.as_str()).collect();
        assert!(fields.contains(&"response_format"));
        assert!(fields.contains(&"seed"));
        assert!(fields.contains(&"n"));
        assert!(fields.contains(&"ext.web_search"));
        assert!(fields.contains(&"ext.service_tier"));
    }

    #[test]
    fn response_roundtrip_with_usage_cache() {
        let j = serde_json::json!({
            "id": "msg_1",
            "type": "message",
            "role": "assistant",
            "content": [
                {"type": "text", "text": "hi there"},
                {"type": "tool_use", "id": "toolu_2", "name": "get_weather", "input": {"city": "bj"}}
            ],
            "model": "claude-3-5-sonnet",
            "stop_reason": "tool_use",
            "usage": {
                "input_tokens": 10,
                "output_tokens": 5,
                "cache_read_input_tokens": 3,
                "cache_creation_input_tokens": 2
            }
        });
        let mut c = ctx();
        let resp = response_to_ir(&j, &mut c).unwrap();
        assert_eq!(resp.id, "msg_1");
        assert_eq!(resp.model, "claude-3-5-sonnet");
        let msg = &resp.choices[0].message;
        assert_eq!(msg.content, Some(IrContent::Text("hi there".into())));
        assert_eq!(msg.tool_calls[0].id, "toolu_2");
        assert_eq!(msg.tool_calls[0].arguments, "{\"city\":\"bj\"}");
        assert_eq!(resp.choices[0].finish_reason.as_deref(), Some("tool_calls"));
        assert_eq!(resp.extra["anthropic_stop_reason"], "tool_use");

        let u = resp.usage.as_ref().unwrap();
        assert_eq!(u.prompt_tokens, 10);
        assert_eq!(u.completion_tokens, 5);
        assert_eq!(u.cache_read_tokens, Some(3));
        assert_eq!(u.cache_write_tokens, Some(2));

        let back = response_from_ir(&resp, &mut c).unwrap();
        assert_eq!(back["stop_reason"], "tool_use");
        let uj = &back["usage"];
        assert_eq!(uj["input_tokens"], 10);
        assert_eq!(uj["output_tokens"], 5);
        assert_eq!(uj["cache_read_input_tokens"], 3);
        assert_eq!(uj["cache_creation_input_tokens"], 2);

        let resp2 = response_to_ir(&back, &mut c).unwrap();
        assert_eq!(resp, resp2);
    }

    ///  计价修复：Anthropic input_tokens 本身不含缓存命中，与 IR 口径一致。
    /// 入站不扣减；出站 IR prompt_tokens 直接写 input_tokens（不加回 cache_read）。
    #[test]
    fn usage_cached_tokens_not_double_counted() {
        let mut c = ctx();
        // 入站：input=6（不含缓存）、cache_read=9 → IR prompt=6 原样保留
        let j = serde_json::json!({
            "id": "msg_1", "type": "message", "role": "assistant",
            "content": [{"type": "text", "text": "hi"}],
            "model": "claude-3-5-sonnet", "stop_reason": "end_turn",
            "usage": {"input_tokens": 6, "output_tokens": 2, "cache_read_input_tokens": 9}
        });
        let resp = response_to_ir(&j, &mut c).unwrap();
        let u = resp.usage.as_ref().unwrap();
        assert_eq!(u.prompt_tokens, 6);
        assert_eq!(u.cache_read_tokens, Some(9));

        // 出站：IR(prompt=5, cache_read=3) → Anthropic input_tokens=5（不加回）
        let u2 = IrUsage {
            prompt_tokens: 5,
            completion_tokens: 2,
            cache_read_tokens: Some(3),
            ..Default::default()
        };
        let out = usage_to_anthropic(&u2, &mut c);
        assert_eq!(out["input_tokens"], 5);
        assert_eq!(out["cache_read_input_tokens"], 3);
    }

    #[test]
    fn streaming_tool_call_aggregation() {
        let mut c = ctx();

        // 构造 IR chunk 序列（角色 → 文本 → 工具增量 → 结束 + usage）
        let chunks = vec![
            IrChunk {
                id: "msg_s1".into(),
                model: "claude-3-5-sonnet".into(),
                usage: Some(IrUsage {
                    prompt_tokens: 10,
                    cache_read_tokens: Some(5),
                    ..Default::default()
                }),
                choices: vec![IrChunkChoice {
                    index: 0,
                    delta: IrDelta {
                        role: Some(IrRole::Assistant),
                        ..Default::default()
                    },
                    finish_reason: None,
                }],
                ..Default::default()
            },
            IrChunk {
                id: "msg_s1".into(),
                model: "claude-3-5-sonnet".into(),
                choices: vec![IrChunkChoice {
                    index: 0,
                    delta: IrDelta {
                        content: Some("Hello".into()),
                        ..Default::default()
                    },
                    finish_reason: None,
                }],
                ..Default::default()
            },
            IrChunk {
                id: "msg_s1".into(),
                model: "claude-3-5-sonnet".into(),
                choices: vec![IrChunkChoice {
                    index: 0,
                    delta: IrDelta {
                        tool_calls: vec![IrToolCallDelta {
                            index: 0,
                            id: Some("toolu_s1".into()),
                            name: Some("get_weather".into()),
                            arguments: Some("{\"city\":".into()),
                            signature: None,
                        }],
                        ..Default::default()
                    },
                    finish_reason: None,
                }],
                ..Default::default()
            },
            IrChunk {
                id: "msg_s1".into(),
                model: "claude-3-5-sonnet".into(),
                choices: vec![IrChunkChoice {
                    index: 0,
                    delta: IrDelta {
                        tool_calls: vec![IrToolCallDelta {
                            index: 0,
                            arguments: Some("\"bj\"}".into()),
                            ..Default::default()
                        }],
                        ..Default::default()
                    },
                    finish_reason: None,
                }],
                ..Default::default()
            },
            IrChunk {
                id: "msg_s1".into(),
                model: "claude-3-5-sonnet".into(),
                choices: vec![IrChunkChoice {
                    index: 0,
                    delta: IrDelta {
                        content: Some(" world".into()),
                        ..Default::default()
                    },
                    finish_reason: None,
                }],
                ..Default::default()
            },
            IrChunk {
                id: "msg_s1".into(),
                model: "claude-3-5-sonnet".into(),
                usage: Some(IrUsage {
                    completion_tokens: 3,
                    ..Default::default()
                }),
                choices: vec![IrChunkChoice {
                    index: 0,
                    delta: IrDelta::default(),
                    finish_reason: Some("tool_calls".into()),
                }],
                ..Default::default()
            },
        ];

        // 出站：IR chunk → Anthropic 事件
        let mut st = StreamState::default();
        let mut events: Vec<String> = Vec::new();
        for ch in &chunks {
            let evs = chunk_from_ir(ch, &mut st, &mut c).unwrap();
            events.extend(evs);
        }
        // 流终止事件（message_stop）
        events.extend(stream_end(&mut st, &mut c).unwrap());

        // 入站：Anthropic 事件 → IR chunk（新状态机）
        let mut st2 = StreamState::default();
        let mut out_chunks: Vec<IrChunk> = Vec::new();
        for ev in &events {
            if let Some(ch) = chunk_to_ir(ev, &mut st2, &mut c).unwrap() {
                out_chunks.push(ch);
            }
        }

        // 聚合工具调用增量验证
        let mut agg = ToolCallAggregator::new();
        for ch in &out_chunks {
            for choice in &ch.choices {
                agg.feed_all(&choice.delta.tool_calls);
            }
        }
        let calls = agg.finish();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].id, "toolu_s1");
        assert_eq!(calls[0].name, "get_weather");
        assert_eq!(calls[0].arguments, "{\"city\":\"bj\"}");

        // 文本增量聚合
        let mut text = String::new();
        for ch in &out_chunks {
            for choice in &ch.choices {
                if let Some(t) = &choice.delta.content {
                    text.push_str(t);
                }
            }
        }
        assert_eq!(text, "Hello world");

        // 首 chunk 仅含 role=Assistant delta
        assert_eq!(out_chunks[0].choices[0].delta.role, Some(IrRole::Assistant));
        // 末 chunk 携带归一化 finish_reason 与 usage
        let last = out_chunks.last().unwrap();
        assert_eq!(last.choices[0].finish_reason.as_deref(), Some("tool_calls"));
        let u = last.usage.as_ref().unwrap();
        assert_eq!(u.prompt_tokens, 10);
        assert_eq!(u.completion_tokens, 3);
        assert_eq!(u.cache_read_tokens, Some(5));
    }

    #[test]
    fn streaming_thinking_delta() {
        let mut c = ctx();
        let mut st = StreamState::default();

        // 角色 + 思考增量 + finish
        let chunks = vec![
            IrChunk {
                id: "msg_t".into(),
                model: "m".into(),
                choices: vec![IrChunkChoice {
                    index: 0,
                    delta: IrDelta {
                        role: Some(IrRole::Assistant),
                        ..Default::default()
                    },
                    finish_reason: None,
                }],
                ..Default::default()
            },
            IrChunk {
                id: "msg_t".into(),
                model: "m".into(),
                choices: vec![IrChunkChoice {
                    index: 0,
                    delta: IrDelta {
                        reasoning_content: Some("thinking...".into()),
                        ..Default::default()
                    },
                    finish_reason: None,
                }],
                ..Default::default()
            },
            IrChunk {
                id: "msg_t".into(),
                model: "m".into(),
                choices: vec![IrChunkChoice {
                    index: 0,
                    delta: IrDelta::default(),
                    finish_reason: Some("stop".into()),
                }],
                ..Default::default()
            },
        ];

        let mut events: Vec<String> = Vec::new();
        for ch in &chunks {
            events.extend(chunk_from_ir(ch, &mut st, &mut c).unwrap());
        }
        events.extend(stream_end(&mut st, &mut c).unwrap());

        let mut st2 = StreamState::default();
        let mut reasoning = String::new();
        for ev in &events {
            if let Some(ch) = chunk_to_ir(ev, &mut st2, &mut c).unwrap() {
                for choice in &ch.choices {
                    if let Some(r) = &choice.delta.reasoning_content {
                        reasoning.push_str(r);
                    }
                }
            }
        }
        assert_eq!(reasoning, "thinking...");
    }

    #[test]
    fn stream_end_idempotent() {
        let mut c = ctx();
        // 从未发出 message_start（上游流立即结束）：不补任何事件（裸 message_stop 非法）
        let mut st = StreamState::default();
        assert!(stream_end(&mut st, &mut c).unwrap().is_empty());

        // 截断流（message_start + 文本块，无 finish）：补全 stop/delta/stop 终止序列
        let mut st = StreamState::default();
        let ch = IrChunk {
            id: "msg_t".into(),
            model: "claude".into(),
            choices: vec![IrChunkChoice {
                index: 0,
                delta: IrDelta {
                    content: Some("hi".into()),
                    ..Default::default()
                },
                finish_reason: None,
            }],
            ..Default::default()
        };
        chunk_from_ir(&ch, &mut st, &mut c).unwrap();
        let e1 = stream_end(&mut st, &mut c).unwrap();
        let types: Vec<String> = e1
            .iter()
            .map(|e| {
                serde_json::from_str::<Value>(e).unwrap()["type"]
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect();
        assert_eq!(
            types,
            vec!["content_block_stop", "message_delta", "message_stop"]
        );
        // 第二次调用不再产出
        assert!(stream_end(&mut st, &mut c).unwrap().is_empty());
    }

    ///   回归：text→tool→text 交错序列中，任何 content_block_start 前
    /// 前一个块必须已 stop（任一时刻至多一个块打开）。
    #[test]
    fn stream_blocks_never_overlap() {
        let mut c = ctx();
        let mut st = StreamState::default();
        let mk = |delta: IrDelta, finish: Option<&str>| IrChunk {
            id: "msg_seq".into(),
            model: "claude".into(),
            choices: vec![IrChunkChoice {
                index: 0,
                delta,
                finish_reason: finish.map(String::from),
            }],
            ..Default::default()
        };
        let chunks = vec![
            mk(
                IrDelta {
                    content: Some("A".into()),
                    ..Default::default()
                },
                None,
            ),
            mk(
                IrDelta {
                    tool_calls: vec![IrToolCallDelta {
                        index: 0,
                        id: Some("toolu_1".into()),
                        name: Some("f".into()),
                        arguments: Some("{".into()),
                        signature: None,
                    }],
                    ..Default::default()
                },
                None,
            ),
            mk(
                IrDelta {
                    content: Some("B".into()),
                    ..Default::default()
                },
                None,
            ),
            mk(
                IrDelta {
                    tool_calls: vec![IrToolCallDelta {
                        index: 0,
                        arguments: Some("}".into()),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                Some("tool_calls"),
            ),
        ];
        let mut events: Vec<Value> = Vec::new();
        for ch in &chunks {
            for e in chunk_from_ir(ch, &mut st, &mut c).unwrap() {
                events.push(serde_json::from_str(&e).unwrap());
            }
        }
        events.extend(
            stream_end(&mut st, &mut c)
                .unwrap()
                .iter()
                .map(|e| serde_json::from_str(e).unwrap()),
        );

        // 校验块时序：start 时不得有打开的块；stop 必须关闭当前打开的块
        let mut open: Option<u64> = None;
        for e in &events {
            match e["type"].as_str().unwrap_or_default() {
                "content_block_start" => {
                    assert!(open.is_none(), "块 {:?} 未关闭即开启新块", open);
                    open = e["index"].as_u64();
                }
                "content_block_stop" => {
                    assert_eq!(open, e["index"].as_u64(), "stop 与当前打开块不一致");
                    open = None;
                }
                "message_delta" => assert!(open.is_none(), "message_delta 前块未关闭"),
                _ => {}
            }
        }
        // 工具调用拆分为新块后仍保留 id/name（元数据兜底）
        let tool_starts: Vec<&Value> = events
            .iter()
            .filter(|e| {
                e["type"] == "content_block_start" && e["content_block"]["type"] == "tool_use"
            })
            .collect();
        assert_eq!(tool_starts.len(), 2);
        for ts in tool_starts {
            assert_eq!(ts["content_block"]["id"], "toolu_1");
            assert_eq!(ts["content_block"]["name"], "f");
        }
    }
}

#[cfg(test)]
mod modern_field_tests {
    use super::*;
    use crate::protocol::chat;
    use serde_json::json;

    #[test]
    fn output_config_effort_roundtrip() {
        let mut ctx = ConvCtx::new();
        let v = json!({
            "model": "claude-opus-5-5",
            "max_tokens": 1024,
            "messages": [{"role": "user", "content": "hi"}],
            "thinking": {"type": "adaptive"},
            "output_config": {"effort": "medium"},
        });
        let req = request_to_ir(&v, &mut ctx).unwrap();
        assert_eq!(req.ext.effort.as_deref(), Some("medium"));
        assert_eq!(req.ext.thinking, Some(json!({"type": "adaptive"})));
        let back = request_from_ir(&req, &mut ctx).unwrap();
        assert_eq!(back["output_config"]["effort"], json!("medium"));
        assert_eq!(back["thinking"]["type"], json!("adaptive"));
    }

    #[test]
    fn chat_effort_converts_to_anthropic_output_config() {
        let mut ctx = ConvCtx::new();
        let v = json!({
            "model": "m",
            "messages": [{"role": "user", "content": "hi"}],
            "reasoning_effort": "high",
        });
        let ir = chat::request_to_ir(&v, &mut ctx).unwrap();
        let out = request_from_ir(&ir, &mut ctx).unwrap();
        // 值原样搬运，字段名换成本协议形状
        assert_eq!(out["output_config"]["effort"], json!("high"));
        assert!(out.get("reasoning_effort").is_none());
    }
}

#[cfg(test)]
mod thinking_shape_tests {
    use super::*;
    use crate::protocol::gemini;
    use serde_json::json;

    #[test]
    fn gemini_thinking_config_not_sent_to_anthropic() {
        let mut ctx = ConvCtx::new();
        let v = json!({
            "contents": [{"role": "user", "parts": [{"text": "hi"}]}],
            "generationConfig": {"thinkingConfig": {"thinkingLevel": "high"}},
        });
        let ir = gemini::request_to_ir(&v, &mut ctx).unwrap();
        let out = request_from_ir(&ir, &mut ctx).unwrap();
        // thinkingConfig 不是 Anthropic thinking 形状：丢弃并记降级
        assert!(out.get("thinking").is_none());
        // 思考强度仍然按协议字段名搬运
        assert_eq!(out["output_config"]["effort"], json!("high"));
        assert!(ctx
            .degraded_header()
            .unwrap_or_default()
            .contains("ext.thinking"));
    }

    #[test]
    fn anthropic_thinking_variants_pass_through() {
        for t in [
            json!({"type": "enabled", "budget_tokens": 2048}),
            json!({"type": "adaptive"}),
            json!({"type": "disabled"}),
        ] {
            let mut ctx = ConvCtx::new();
            let v = json!({
                "model": "m",
                "max_tokens": 16,
                "messages": [{"role": "user", "content": "hi"}],
                "thinking": t,
            });
            let ir = request_to_ir(&v, &mut ctx).unwrap();
            let out = request_from_ir(&ir, &mut ctx).unwrap();
            assert_eq!(out["thinking"], t);
        }
    }
}

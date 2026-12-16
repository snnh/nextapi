#![allow(clippy::field_reassign_with_default)]

//! Gemini generateContent 适配器（/v1beta/models/{model}:generateContent）。
//!
//! 要点：
//! - 模型在 URL 路径而非请求体（本适配器只处理 body；model 字段留空由上层从路径提取/注入）；
//! - 系统提示 → `systemInstruction`；图片 → parts.inline_data（base64 内联）；
//!   URL 图片需降级或交由上层受控下载（media_download 开关， 接线）；
//! - 工具 → tools[functionDeclarations]；工具调用 parts.functionCall / functionResponse；
//! - usage → usageMetadata；流式为 data: 增量块（与 generateContent 响应同构）。
//!
//! 依赖 IR 枢轴（N→1→N），无法映射能力记 `ctx.degrade`。

use std::collections::{HashMap, HashSet, VecDeque};

use serde_json::{Map, Value};

use super::ir::*;
use super::{ConvCtx, ConvertError};

/// 被本适配器识别并映射到 IR 的顶层请求字段；其余进 `extra`。
const KNOWN_REQUEST_FIELDS: [&str; 5] = [
    "systemInstruction",
    "contents",
    "generationConfig",
    "tools",
    "safetySettings",
];

fn json_object() -> Value {
    Value::Object(Map::new())
}

/// 解析 Gemini 角色为 IR 角色；未知角色记降级按 user 容错。
fn parse_role(role: Option<&str>, ctx: &mut ConvCtx) -> IrRole {
    match role {
        Some("user") => IrRole::User,
        Some("model") => IrRole::Assistant,
        Some("system") => IrRole::System,
        Some("assistant") => IrRole::Assistant,
        Some(other) => {
            ctx.degrade("content.role", format!("未知角色按 user 处理: {other}"));
            IrRole::User
        }
        _ => IrRole::User,
    }
}

/// IR 角色 → Gemini 角色字符串。
fn role_to_str(r: IrRole) -> &'static str {
    match r {
        IrRole::Assistant => "model",
        // tool 结果在 Gemini 中以 user role + functionResponse part 承载；system 已剥离到 systemInstruction
        IrRole::User | IrRole::Tool | IrRole::System => "user",
    }
}

/// 解析 `generationConfig` → 各 IR 字段。
fn parse_generation_config(gc: &Value, req: &mut IrRequest, ctx: &mut ConvCtx) {
    if !gc.is_object() {
        ctx.degrade("generationConfig", "generationConfig 非对象，忽略");
        return;
    }
    if let Some(mt) = gc["maxOutputTokens"].as_u64() {
        req.max_tokens = Some(mt);
    }
    req.temperature = gc["temperature"].as_f64();
    req.top_p = gc["topP"].as_f64();
    if let Some(k) = gc["topK"].as_u64() {
        match u32::try_from(k) {
            Ok(k32) => req.ext.top_k = Some(k32),
            Err(_) => ctx.degrade("generationConfig.topK", "topK 超出 u32 范围，丢弃"),
        }
    }
    if let Some(seqs) = gc.get("stopSequences") {
        if let Some(arr) = seqs.as_array() {
            req.stop = Some(
                arr.iter()
                    .filter_map(|s| s.as_str().map(String::from))
                    .collect(),
            );
        } else {
            ctx.degrade(
                "generationConfig.stopSequences",
                "stopSequences 非数组，忽略",
            );
        }
    }
    // candidateCount → n；seed → seed（此前整体消费却静默丢弃）
    if let Some(cc) = gc["candidateCount"].as_u64() {
        match u32::try_from(cc) {
            Ok(n) => req.n = Some(n),
            Err(_) => ctx.degrade("generationConfig.candidateCount", "超出 u32 范围，丢弃"),
        }
    }
    if let Some(s) = gc["seed"].as_i64() {
        req.seed = Some(s);
    }
    // thinkingConfig 原样保留到 ext.thinking（同协议回写保真），
    // 其中 thinkingLevel 同时提取为 ext.effort 供跨协议按目标字段名回写。
    if let Some(tc) = gc.get("thinkingConfig") {
        req.ext.thinking = Some(tc.clone());
        req.ext.effort = tc["thinkingLevel"].as_str().map(String::from);
    }
    // 其余已知但无 IR 槽位的 generationConfig 字段记降级（此前静默丢弃）
    for k in [
        "presencePenalty",
        "frequencyPenalty",
        "responseLogprobs",
        "logprobs",
        "topLogprobs",
        "mediaResolution",
    ] {
        if gc.get(k).is_some() {
            ctx.degrade(
                format!("generationConfig.{k}"),
                format!("generationConfig.{k} 无 IR 槽位，丢弃"),
            );
        }
    }
    // responseMimeType/responseSchema → response_format
    // （json_schema 需 {name, schema} 包装，此前裸 schema 直接塞入，
    // 转 OpenAI 后形状非法）
    let mime = gc["responseMimeType"].as_str();
    let schema = gc.get("responseSchema");
    if mime == Some("application/json") {
        if let Some(s) = schema {
            req.response_format = Some(serde_json::json!({
                "type": "json_schema",
                "json_schema": { "name": "response", "schema": s }
            }));
        } else {
            req.response_format = Some(serde_json::json!({"type": "json_object"}));
        }
    }
}

/// 解析工具定义为 IR。Gemini `tools[].functionDeclarations[]`。
fn parse_tools(v: &Value, ctx: &mut ConvCtx) -> Result<Vec<IrTool>, ConvertError> {
    let arr = v
        .as_array()
        .ok_or_else(|| ConvertError::Parse("tools 不是数组".into()))?;
    let mut out = Vec::new();
    for t in arr {
        if let Some(fds) = t.get("functionDeclarations").and_then(|f| f.as_array()) {
            for f in fds {
                out.push(IrTool {
                    name: f["name"].as_str().unwrap_or_default().to_string(),
                    description: f["description"].as_str().map(String::from),
                    parameters: f.get("parameters").cloned().unwrap_or_else(json_object),
                });
            }
        } else {
            ctx.degrade(
                "tools",
                format!(
                    "非 functionDeclarations 工具，丢弃: {}",
                    t["type"].as_str().unwrap_or_default()
                ),
            );
        }
    }
    Ok(out)
}

/// 收集 systemInstruction.parts[].text 并合并为一段字符串。
fn collect_system_text(parts: &Value, ctx: &mut ConvCtx) -> String {
    let mut out = String::new();
    if let Some(arr) = parts.as_array() {
        for p in arr {
            if let Some(t) = p["text"].as_str() {
                out.push_str(t);
            } else {
                ctx.degrade("systemInstruction.part", "非 text part，忽略");
            }
        }
    } else if let Some(t) = parts["text"].as_str() {
        out.push_str(t);
    }
    out
}

/// 解析单条 Gemini `content`（role + parts）→ 可能产出多条 IR 消息（text/media 主消息 + functionResponse 的 Tool 消息）。
/// `call_ids` 为请求级 functionCall 合成 id 登记表（跨 content 配对 functionResponse）。
fn parse_content(
    c: &Value,
    ctx: &mut ConvCtx,
    messages: &mut Vec<IrMessage>,
    call_ids: &mut HashMap<String, VecDeque<String>>,
    fc_seq: &mut u32,
) -> Result<(), ConvertError> {
    if !c.is_object() {
        return Err(ConvertError::Parse("content 不是对象".into()));
    }
    let role = parse_role(c["role"].as_str(), ctx);

    let mut text_parts: Vec<String> = Vec::new();
    let mut media_parts: Vec<IrPart> = Vec::new();
    let mut tool_calls: Vec<IrToolCall> = Vec::new();
    let mut function_responses: Vec<(String, String)> = Vec::new();
    let mut reasoning: Option<String> = None;

    if let Some(ps) = c.get("parts").and_then(|p| p.as_array()) {
        for p in ps {
            if !p.is_object() {
                ctx.degrade("content.part", "part 非对象，丢弃");
                continue;
            }
            if let Some(t) = p["text"].as_str() {
                if p["thought"].as_bool().unwrap_or(false) {
                    reasoning = Some(t.to_string());
                } else {
                    text_parts.push(t.to_string());
                }
            } else if let Some(id) = p.get("inlineData") {
                let mime = id["mimeType"].as_str().unwrap_or_default();
                // IR 仅有图片内联槽位；audio/* 等非图片类型记降级并丢弃
                // （此前不区分 mimeType 一律按图片，跨协议语义错误）
                if !mime.is_empty() && !mime.starts_with("image/") {
                    ctx.degrade(
                        "content.part.inlineData",
                        format!("非图片 inlineData（{mime}）无 IR 槽位，丢弃"),
                    );
                    continue;
                }
                media_parts.push(IrPart::ImageInline {
                    media_type: mime.to_string(),
                    data: id["data"].as_str().unwrap_or_default().to_string(),
                });
            } else if let Some(fd) = p.get("fileData") {
                if fd.get("mimeType").is_some() {
                    ctx.degrade(
                        "content.part.fileData.mimeType",
                        "fileData 的 mimeType 无 IR 槽位，丢弃",
                    );
                }
                let uri = fd["fileUri"].as_str().unwrap_or_default();
                media_parts.push(IrPart::File {
                    name: fd["displayName"].as_str().unwrap_or_default().to_string(),
                    url: if uri.is_empty() {
                        None
                    } else {
                        Some(uri.to_string())
                    },
                    data: fd["data"].as_str().map(String::from),
                });
            } else if let Some(fc) = p.get("functionCall") {
                let name = fc["name"].as_str().unwrap_or_default().to_string();
                let arguments = args_to_string(&fc["args"]);
                let id = format!("{name}_{}", *fc_seq);
                *fc_seq += 1;
                call_ids
                    .entry(name.clone())
                    .or_default()
                    .push_back(id.clone());
                tool_calls.push(IrToolCall {
                    id,
                    name,
                    arguments,
                    // Gemini 3+ 要求工具调用签名在后续请求中原样回传，否则多轮工具循环 400
                    signature: p["thoughtSignature"].as_str().map(String::from),
                });
            } else if let Some(fr) = p.get("functionResponse") {
                let name = fr["name"].as_str().unwrap_or_default().to_string();
                let response = args_to_string(&fr["response"]);
                function_responses.push((name, response));
            } else {
                ctx.degrade("content.part", "未知 part 结构，丢弃");
            }
        }
    }

    // 主消息：text/media + reasoning + tool_calls
    let mut content_parts: Vec<IrPart> = Vec::new();
    for t in &text_parts {
        content_parts.push(IrPart::Text { text: t.clone() });
    }
    content_parts.extend(media_parts);

    let content = if content_parts.len() == 1 {
        match &content_parts[0] {
            IrPart::Text { text } => Some(IrContent::Text(text.clone())),
            _ => Some(IrContent::Parts(content_parts)),
        }
    } else if !content_parts.is_empty() {
        Some(IrContent::Parts(content_parts))
    } else {
        None
    };

    let msg = IrMessage {
        role,
        content,
        tool_calls,
        reasoning_content: reasoning,
        ..Default::default()
    };
    let has_content =
        msg.content.is_some() || !msg.tool_calls.is_empty() || msg.reasoning_content.is_some();
    if has_content {
        messages.push(msg);
    }

    // functionResponse → 独立 Tool 消息（role=Tool，content=Text(response JSON 串)）。
    // tool_call_id 与对应 functionCall 的合成 id 配对（按 name + 出现顺序出队）；
    // 无配对记录时回退为 name 并记 degrade（此前恒填 name，跨协议桥接断裂）。
    for (name, response) in function_responses {
        let paired = call_ids.get_mut(&name).and_then(|q| q.pop_front());
        if paired.is_none() {
            ctx.degrade(
                "functionResponse.id",
                format!("functionResponse 无配对的 functionCall，tool_call_id 回退为 name: {name}"),
            );
        }
        messages.push(IrMessage {
            role: IrRole::Tool,
            content: Some(IrContent::Text(response)),
            name: Some(name.clone()),
            tool_call_id: Some(paired.unwrap_or(name)),
            ..Default::default()
        });
    }

    Ok(())
}

/// 构造 Gemini functionCall part；`signature` 为 Gemini 3+ 的 thoughtSignature
/// （调用方下一轮必须原样回传，否则多轮工具循环报错）。
fn function_call_part(name: &str, args: Value, signature: Option<&String>) -> Value {
    let mut part = serde_json::json!({"functionCall": {"name": name, "args": args}});
    if let Some(sig) = signature {
        part["thoughtSignature"] = Value::String(sig.clone());
    }
    part
}

/// 将 Gemini args/response 值序列化为 JSON 字符串（对象/数字/布尔均可；null → 空串）。
fn args_to_string(v: &Value) -> String {
    if v.is_null() {
        String::new()
    } else {
        serde_json::to_string(v).unwrap_or_default()
    }
}

/// 将 IR arguments JSON 字符串解析回 Gemini 字面量（对象）。非法则原样字符串。
fn args_string_to_value(args: &str, field: &str, ctx: &mut ConvCtx) -> Value {
    if args.trim().is_empty() {
        return json_object();
    }
    match serde_json::from_str::<Value>(args) {
        Ok(v) => v,
        Err(_) => {
            ctx.degrade(field, "arguments 非合法 JSON，按字符串携带");
            Value::String(args.to_string())
        }
    }
}

// ---------------------------------------------------------------------------
// 请求：Gemini JSON → IR
// ---------------------------------------------------------------------------

/// 请求 JSON → IR。model 留空（在 URL 路径，由上层注入）。
pub fn request_to_ir(v: &Value, ctx: &mut ConvCtx) -> Result<IrRequest, ConvertError> {
    let obj = v
        .as_object()
        .ok_or_else(|| ConvertError::Parse("请求体不是对象".into()))?;
    let mut req = IrRequest::default();
    // 注意：model 不在 body（URL 路径），留空字符串由上层注入
    req.model = String::new();

    // systemInstruction → system 消息
    if let Some(si) = v.get("systemInstruction") {
        let text = si
            .get("parts")
            .map(|p| collect_system_text(p, ctx))
            .unwrap_or_else(|| si["text"].as_str().unwrap_or_default().to_string());
        if !text.is_empty() {
            req.messages.push(IrMessage {
                role: IrRole::System,
                content: Some(IrContent::Text(text)),
                ..Default::default()
            });
        }
    }

    // contents → messages
    if let Some(contents) = v.get("contents") {
        let arr = contents
            .as_array()
            .ok_or_else(|| ConvertError::Parse("contents 不是数组".into()))?;
        // functionCall 合成 id 登记表（name → 未配对的调用 id 队列）：Gemini 的
        // functionResponse 只带 name 不带调用 id，跨协议桥接（OpenAI/Anthropic 要求
        // tool_call_id 与调用 id 一致）时按 name+出现顺序配对（此前
        // tool_call_id 直接填 name，与调用侧 `{name}_{seq}` 不匹配，工具链断裂）。
        let mut call_ids: HashMap<String, VecDeque<String>> = HashMap::new();
        let mut fc_seq: u32 = 0;
        for c in arr {
            parse_content(c, ctx, &mut req.messages, &mut call_ids, &mut fc_seq)?;
        }
    }

    // generationConfig
    if let Some(gc) = v.get("generationConfig") {
        parse_generation_config(gc, &mut req, ctx);
    }

    // tools
    if let Some(tools) = v.get("tools") {
        req.tools = parse_tools(tools, ctx)?;
    }

    // safetySettings → extra
    if let Some(ss) = v.get("safetySettings") {
        req.extra.insert("safetySettings".into(), ss.clone());
    }

    // 未知请求字段 → extra
    for (k, val) in obj {
        if !KNOWN_REQUEST_FIELDS.contains(&k.as_str()) {
            req.extra.insert(k.clone(), val.clone());
        }
    }
    req.extra_proto = Some(Protocol::Gemini);

    Ok(req)
}

// ---------------------------------------------------------------------------
// 请求：IR → Gemini JSON
// ---------------------------------------------------------------------------

fn tool_to_json(t: &IrTool) -> Value {
    let mut f = Map::new();
    f.insert("name".into(), Value::String(t.name.clone()));
    if let Some(d) = &t.description {
        f.insert("description".into(), Value::String(d.clone()));
    }
    f.insert("parameters".into(), t.parameters.clone());
    Value::Object(f)
}

/// IR part → Gemini part。
fn part_to_json(p: &IrPart, ctx: &mut ConvCtx) -> Option<Value> {
    match p {
        IrPart::Text { text } => Some(serde_json::json!({"text": text})),
        IrPart::ImageInline { media_type, data } => {
            Some(serde_json::json!({"inlineData": {"mimeType": media_type, "data": data}}))
        }
        // Gemini 需求内联字节；URL 图片无法直接内联 → 以 fileData(fileUri) 携带并降级记录 URL 风险
        IrPart::ImageUrl { url } => {
            ctx.degrade("image_url", "Gemini 需内联数据，URL 图片需上层受控下载");
            Some(serde_json::json!({"fileData": {"fileUri": url}}))
        }
        IrPart::File { name, url, data } => {
            let mut fd = Map::new();
            if let Some(u) = url {
                fd.insert("fileUri".into(), Value::String(u.clone()));
            }
            if let Some(d) = data {
                fd.insert("data".into(), Value::String(d.clone()));
            }
            if !name.is_empty() {
                fd.insert("displayName".into(), Value::String(name.clone()));
            }
            Some(serde_json::json!({"fileData": Value::Object(fd)}))
        }
        IrPart::InputAudio { .. } => {
            ctx.degrade("input_audio", "Gemini 不支持音频");
            None
        }
    }
}

/// converts job message → Gemini content（system 已在 `systemInstruction`，这里只处理 contents）。
fn message_to_content(m: &IrMessage, ctx: &mut ConvCtx) -> Option<Value> {
    if m.role == IrRole::System {
        return None;
    }

    let mut parts: Vec<Value> = Vec::new();

    if m.role == IrRole::Tool {
        // 工具结果 → user role 的 functionResponse part
        let name = m
            .name
            .clone()
            .or_else(|| m.tool_call_id.clone())
            .unwrap_or_default();
        if m.name.is_none() {
            ctx.degrade(
                "tool_response_name",
                "Gemini functionResponse 需函数名，使用 tool_call_id 代替",
            );
        }
        let response = response_content_to_value(m.content.as_ref(), ctx);
        parts.push(serde_json::json!({"functionResponse": {"name": name, "response": response}}));
    } else {
        // 常规 content
        if let Some(content) = &m.content {
            match content {
                IrContent::Text(s) => {
                    if !s.is_empty() {
                        parts.push(serde_json::json!({"text": s}));
                    }
                }
                IrContent::Parts(ps) => {
                    for p in ps {
                        if let Some(pv) = part_to_json(p, ctx) {
                            parts.push(pv);
                        }
                    }
                }
            }
        }
        // 思考 → thought part
        if let Some(rc) = &m.reasoning_content {
            parts.push(serde_json::json!({"text": rc, "thought": true}));
        }
        // 工具调用 → functionCall parts
        for tc in &m.tool_calls {
            let args = args_string_to_value(&tc.arguments, "tool_call.arguments", ctx);
            parts.push(function_call_part(&tc.name, args, tc.signature.as_ref()));
        }
    }

    if parts.is_empty() {
        // 空 content 无业务内容 → 丢弃（避免 Gemini 空 parts 报错）
        return None;
    }
    Some(serde_json::json!({"role": role_to_str(m.role), "parts": parts}))
}

/// Tool 消息 content（JSON 字符串）→ Gemini functionResponse.response 字面量。
fn response_content_to_value(content: Option<&IrContent>, ctx: &mut ConvCtx) -> Value {
    let s = match content {
        Some(IrContent::Text(s)) => s.clone(),
        Some(inner) => {
            ctx.degrade(
                "tool_response_content",
                "functionResponse 内容非纯文本，序列化处理",
            );
            serde_json::to_string(inner).unwrap_or_default()
        }
        None => String::new(),
    };
    if s.trim().is_empty() {
        return Value::Null;
    }
    match serde_json::from_str::<Value>(&s) {
        Ok(v) => v,
        Err(_) => {
            ctx.degrade(
                "tool_response_json",
                "functionResponse 内容非合法 JSON，按字符串携带",
            );
            Value::String(s)
        }
    }
}

/// 把 IR 系统消息转成 systemInstruction.parts 文本数组。
fn system_msg_to_instruction_parts(m: &IrMessage, ctx: &mut ConvCtx) -> Vec<Value> {
    let mut parts = Vec::new();
    match &m.content {
        Some(IrContent::Text(s)) => {
            if !s.is_empty() {
                parts.push(serde_json::json!({"text": s}));
            }
        }
        Some(IrContent::Parts(ps)) => {
            for p in ps {
                if let IrPart::Text { text } = p {
                    if !text.is_empty() {
                        parts.push(serde_json::json!({"text": text}));
                    }
                } else {
                    ctx.degrade("systemInstruction.part", "系统提示含非文本 part，忽略");
                }
            }
        }
        None => {}
    }
    parts
}

/// Gemini 3.6 起的严格参数规则：禁止末轮 model 预填（400），
/// 且 `temperature/top_p/top_k`/`candidateCount` 已弃用（先被忽略、后续版本报错）。
///
/// 只影响新代模型：旧模型仍支持预填与采样参数。
fn gemini_strict_params(model: &str) -> bool {
    let m = model.strip_prefix("models/").unwrap_or(model);
    let Some(rest) = m.strip_prefix("gemini-") else {
        return false;
    };
    let mut it = rest.split('.');
    let major = it
        .next()
        .and_then(|s| s.split('-').next())
        .and_then(|s| s.parse::<u32>().ok());
    let minor = it
        .next()
        .and_then(|s| s.split('-').next())
        .and_then(|s| s.parse::<u32>().ok());
    match (major, minor) {
        (Some(4), _) => true,
        (Some(3), Some(n)) => n >= 6,
        _ => false,
    }
}

/// 丢弃末尾的 model 轮（仅当它确实带内容），返回是否发生丢弃。
fn drop_trailing_model_turn(contents: &mut Vec<Value>) -> bool {
    let Some(last) = contents.last() else {
        return false;
    };
    if last["role"].as_str() != Some("model") {
        return false;
    }
    let has_parts = last["parts"].as_array().is_some_and(|p| !p.is_empty());
    if has_parts {
        contents.pop();
        return true;
    }
    false
}

/// IR → 请求 JSON。model 不写入 body（在 URL 路径中）。
pub fn request_from_ir(req: &IrRequest, ctx: &mut ConvCtx) -> Result<Value, ConvertError> {
    let mut body = super::request_body_extras(req, Protocol::Gemini, ctx);
    // Gemni 无对应字段 → 降级
    if req.tool_choice.is_some() {
        ctx.degrade("tool_choice", "Gemini 无 tool_choice 字段，忽略");
    }
    if req.seed.is_some() {
        ctx.degrade("seed", "Gemini 无 seed 字段，忽略");
    }
    if req.n.is_some() {
        ctx.degrade("n", "Gemini 无 n 字段，忽略");
    }
    if req.user.is_some() {
        ctx.degrade("user", "Gemini 无 user 字段，忽略");
    }
    if req.stream {
        ctx.degrade(
            "stream",
            "Gemini 流式经独立端点（streamGenerateContent），body 不含 stream",
        );
    }
    if req.ext.verbosity.is_some() {
        ctx.degrade("ext.verbosity", "Gemini 无 verbosity 字段");
    }
    if !req.ext.extra.is_empty() {
        for k in req.ext.extra.keys() {
            ctx.degrade(k.clone(), "Gemini 无对应字段");
        }
    }

    body.remove("model");

    // system 消息 → systemInstruction。Gemini 只有顶层 systemInstruction，
    // 会话中的 system 消息只能合并到最前，记录降级（位置/缓存语义会变化）。
    let mut seen_non_system = false;
    let mut mid_system = 0usize;
    for m in &req.messages {
        if m.role == IrRole::System {
            if seen_non_system {
                mid_system += 1;
            }
        } else {
            seen_non_system = true;
        }
    }
    if mid_system > 0 {
        ctx.degrade(
            "message.system",
            format!("{mid_system} 条消息级 system 无 Gemini 对应能力，合并到 systemInstruction"),
        );
    }
    let system_msgs: Vec<&IrMessage> = req
        .messages
        .iter()
        .filter(|m| m.role == IrRole::System)
        .collect();
    let instructions = req.instructions.as_deref().filter(|s| !s.trim().is_empty());
    if !system_msgs.is_empty() || instructions.is_some() {
        let mut parts: Vec<Value> = Vec::new();
        for m in &system_msgs {
            parts.extend(system_msg_to_instruction_parts(m, ctx));
        }
        if let Some(instr) = instructions {
            // Gemini 只有顶层 systemInstruction，无法表达“input 之后追加”；
            // 合并到 system 末尾，保证系统优先级不丢，同时记录位置降级。
            ctx.degrade(
                "instructions",
                "Gemini 无追加式 instructions，已合并到 systemInstruction",
            );
            parts.push(serde_json::json!({"text": instr}));
        }
        if !parts.is_empty() {
            body.insert(
                "systemInstruction".into(),
                serde_json::json!({"parts": parts}),
            );
        }
    }

    // 其余消息 → contents
    let mut contents = Vec::new();
    for m in req.messages.iter().filter(|m| m.role != IrRole::System) {
        if let Some(c) = message_to_content(m, ctx) {
            contents.push(c);
        }
    }
    // 新代 Gemini 禁止末轮 model 预填：保留必然 400，改为丢弃并记降级
    if gemini_strict_params(&req.model) && drop_trailing_model_turn(&mut contents) {
        ctx.degrade(
            "messages.assistant_prefill",
            "Gemini 3.6+ 不接受末轮 model 预填，已丢弃该轮",
        );
    }
    if !contents.is_empty() {
        body.insert("contents".into(), Value::Array(contents));
    }

    // generationConfig
    let mut gc = Map::new();
    if let Some(mt) = req.max_tokens {
        gc.insert("maxOutputTokens".into(), Value::from(mt));
    }
    // Gemini 3.6+ 已弃用采样参数（当前被忽略，后续版本报错）：新代模型不写入并记降级
    let strict = gemini_strict_params(&req.model);
    if strict && (req.temperature.is_some() || req.top_p.is_some() || req.ext.top_k.is_some()) {
        ctx.degrade(
            "generationConfig.sampling",
            "Gemini 3.6+ 已弃用 temperature/top_p/top_k，未下发",
        );
    }
    if let Some(t) = req.temperature.filter(|_| !strict) {
        gc.insert(
            "temperature".into(),
            serde_json::Number::from_f64(t)
                .map(Value::Number)
                .unwrap_or(Value::Null),
        );
    }
    if let Some(tp) = req.top_p.filter(|_| !strict) {
        gc.insert(
            "topP".into(),
            serde_json::Number::from_f64(tp)
                .map(Value::Number)
                .unwrap_or(Value::Null),
        );
    }
    if let Some(k) = req.ext.top_k.filter(|_| !strict) {
        gc.insert("topK".into(), Value::from(k));
    }
    if let Some(stop) = &req.stop {
        gc.insert(
            "stopSequences".into(),
            Value::Array(stop.iter().map(|s| Value::String(s.clone())).collect()),
        );
    }
    // 思考配置：Gemini 形状的 ext.thinking 原样回写；effort 落到 thinkingLevel。
    let mut thinking_cfg = Map::new();
    if let Some(t) = &req.ext.thinking {
        let is_gemini_shape = t.as_object().is_some_and(|o| {
            o.contains_key("thinkingLevel")
                || o.contains_key("thinkingBudget")
                || o.contains_key("includeThoughts")
        });
        match (is_gemini_shape, t) {
            (true, Value::Object(o)) => {
                for (k, v) in o {
                    thinking_cfg.insert(k.clone(), v.clone());
                }
            }
            _ => ctx.degrade("ext.thinking", "非 Gemini thinkingConfig 形状，丢弃"),
        }
    }
    if let Some(e) = &req.ext.effort {
        thinking_cfg.insert("thinkingLevel".into(), Value::String(e.clone()));
    }
    if !thinking_cfg.is_empty() {
        gc.insert("thinkingConfig".into(), Value::Object(thinking_cfg));
    }
    if let Some(rf) = &req.response_format {
        match rf["type"].as_str() {
            Some("json_object") => {
                gc.insert(
                    "responseMimeType".into(),
                    Value::String("application/json".into()),
                );
            }
            Some("json_schema") => {
                gc.insert(
                    "responseMimeType".into(),
                    Value::String("application/json".into()),
                );
                // Gemini 需要裸 schema：解包 OpenAI 的 {name, schema} 包装；
                // 无内层 schema（如直接裸传）则原样使用
                if let Some(s) = rf.get("json_schema") {
                    let bare = s.get("schema").cloned().unwrap_or_else(|| s.clone());
                    gc.insert("responseSchema".into(), bare);
                }
            }
            _ => {}
        }
    }
    if !gc.is_empty() {
        body.insert("generationConfig".into(), Value::Object(gc));
    }

    // tools
    if !req.tools.is_empty() {
        let fds: Vec<Value> = req.tools.iter().map(tool_to_json).collect();
        body.insert(
            "tools".into(),
            serde_json::json!([{"functionDeclarations": fds}]),
        );
    }

    Ok(Value::Object(body))
}

// ---------------------------------------------------------------------------
// 非流式响应：Gemini JSON → IR
// ---------------------------------------------------------------------------

fn parse_usage_metadata(u: &Value) -> IrUsage {
    let mut usage = IrUsage::default();
    // 口径归一：Gemini candidatesTokenCount 不含 thoughtsTokenCount，
    // 而 OpenAI completion_tokens / Anthropic output_tokens 均含思考 token；
    // 计价与统计按 completion 计量，故 completion = candidates + thoughts，
    // 思考量同时入标准槽位 reasoning_tokens（供跨协议转出）。
    let candidates = u["candidatesTokenCount"].as_u64().unwrap_or(0);
    let thoughts = u["thoughtsTokenCount"].as_u64().unwrap_or(0);
    usage.completion_tokens = candidates.saturating_add(thoughts);
    usage.cache_read_tokens = u["cachedContentTokenCount"].as_u64();
    usage.total_tokens = u["totalTokenCount"].as_u64();
    // 口径归一（计价修复）：Gemini promptTokenCount「含」缓存命中 token
    // （cachedContentTokenCount 是其子集），IR 统一为「未命中缓存的输入 token」
    // → 扣减 cached；saturating_sub：cached 缺失按 0 不扣，cached > prompt 钳 0。
    usage.prompt_tokens = u["promptTokenCount"]
        .as_u64()
        .unwrap_or(0)
        .saturating_sub(usage.cache_read_tokens.unwrap_or(0));
    if thoughts > 0 {
        usage
            .extra
            .insert("thoughtsTokenCount".into(), Value::from(thoughts));
        usage
            .extra
            .insert("reasoning_tokens".into(), Value::from(thoughts));
    }
    // 其余未知字段原样保留
    if let Some(o) = u.as_object() {
        for (k, val) in o {
            if !matches!(
                k.as_str(),
                "promptTokenCount"
                    | "candidatesTokenCount"
                    | "cachedContentTokenCount"
                    | "totalTokenCount"
                    | "thoughtsTokenCount"
            ) {
                usage.extra.entry(k.clone()).or_insert_with(|| val.clone());
            }
        }
    }
    usage
}

/// 解析响应 candidate 的 content → IR 消息（role=assistant）。
fn parse_response_content(content: &Value, ctx: &mut ConvCtx) -> IrMessage {
    let mut msg = IrMessage::default();
    msg.role = IrRole::Assistant;
    let mut text_parts = Vec::new();
    let mut media_parts = Vec::new();
    let mut tool_calls = Vec::new();
    let mut reasoning = None;
    let mut fc_seq = 0u32;

    if let Some(ps) = content.get("parts").and_then(|p| p.as_array()) {
        for p in ps {
            if let Some(t) = p["text"].as_str() {
                if p["thought"].as_bool().unwrap_or(false) {
                    reasoning = Some(t.to_string());
                } else {
                    text_parts.push(t.to_string());
                }
            } else if let Some(id) = p.get("inlineData") {
                let mime = id["mimeType"].as_str().unwrap_or_default();
                if !mime.is_empty() && !mime.starts_with("image/") {
                    ctx.degrade(
                        "response.content.inlineData",
                        format!("非图片 inlineData（{mime}）无 IR 槽位，丢弃"),
                    );
                    continue;
                }
                media_parts.push(IrPart::ImageInline {
                    media_type: mime.to_string(),
                    data: id["data"].as_str().unwrap_or_default().to_string(),
                });
            } else if let Some(fc) = p.get("functionCall") {
                let name = fc["name"].as_str().unwrap_or_default().to_string();
                let arguments = args_to_string(&fc["args"]);
                let id = format!("{name}_{fc_seq}");
                fc_seq += 1;
                tool_calls.push(IrToolCall {
                    id,
                    name,
                    arguments,
                    signature: p["thoughtSignature"].as_str().map(String::from),
                });
            } else {
                ctx.degrade("response.content.part", "未知响应 part 结构，丢弃");
            }
        }
    }

    let mut content_parts: Vec<IrPart> = Vec::new();
    for t in text_parts {
        content_parts.push(IrPart::Text { text: t });
    }
    content_parts.extend(media_parts);

    msg.content = if content_parts.len() == 1 {
        match &content_parts[0] {
            IrPart::Text { text } => Some(IrContent::Text(text.clone())),
            _ => Some(IrContent::Parts(content_parts)),
        }
    } else if !content_parts.is_empty() {
        Some(IrContent::Parts(content_parts))
    } else {
        None
    };
    msg.tool_calls = tool_calls;
    msg.reasoning_content = reasoning;
    msg
}

/// 非流式响应 JSON → IR。finishReason 归一化，原始值进 extra["gemini_finish_reason"]。
pub fn response_to_ir(v: &Value, ctx: &mut ConvCtx) -> Result<IrResponse, ConvertError> {
    let obj = v
        .as_object()
        .ok_or_else(|| ConvertError::Parse("响应体不是对象".into()))?;
    let mut resp = IrResponse::default();
    resp.model = String::new();

    if let Some(candidates) = v.get("candidates") {
        let arr = candidates
            .as_array()
            .ok_or_else(|| ConvertError::Parse("candidates 不是数组".into()))?;
        for (i, c) in arr.iter().enumerate() {
            let mut ch = IrChoice::default();
            ch.index = c["index"]
                .as_u64()
                .and_then(|x| u32::try_from(x).ok())
                .unwrap_or(i as u32);
            // 候选无 content 时容错（保留空 assistant 消息）；
            // role 恒为 Assistant（此前缺 content 时保持 IrMessage::default()
            // 的 User 角色，SAFETY 拦截等场景转出后语义错误）。
            ch.message.role = IrRole::Assistant;
            if let Some(content) = c.get("content") {
                ch.message = parse_response_content(content, ctx);
            }
            if let Some(fr) = c["finishReason"].as_str() {
                ch.finish_reason = Some(normalize_finish_reason(fr));
                // 原始值进响应级 extra
                if i == 0 {
                    resp.extra
                        .insert("gemini_finish_reason".into(), Value::String(fr.to_string()));
                }
            }
            resp.choices.push(ch);
        }
    }

    if let Some(u) = v.get("usageMetadata") {
        resp.usage = Some(parse_usage_metadata(u));
    }

    // 其他顶层字段 → extra
    for (k, val) in obj {
        if !matches!(k.as_str(), "candidates" | "usageMetadata") {
            resp.extra.insert(k.clone(), val.clone());
        }
    }

    Ok(resp)
}

// ---------------------------------------------------------------------------
// 非流式响应：IR → Gemini JSON
// ---------------------------------------------------------------------------

/// finish_reason 反归一化为 Gemini 词汇。
/// Gemini 无 tool finish → 用 "STOP"（工具调用链以 STOP 终止，注释见下）。
fn reverse_finish_reason(fr: &str) -> String {
    match fr {
        "stop" => "STOP".to_string(),
        "length" => "MAX_TOKENS".to_string(),
        // Gemini 无 tool_calls finish 原因，统一以 STOP 标记内容结束
        "tool_calls" => "STOP".to_string(),
        "content_filter" => "SAFETY".to_string(),
        other => other.to_ascii_uppercase(),
    }
}

fn usage_metadata_to_json(u: &IrUsage, ctx: &mut ConvCtx) -> Value {
    let mut out = u.extra.clone();
    // reasoning_tokens 是 IR 标准槽位（口径归一）：回写为 thoughtsTokenCount，
    // candidatesTokenCount 需扣减（completion = candidates + thoughts），防双计。
    let reasoning = u.extra.get("reasoning_tokens").and_then(|v| v.as_u64());
    out.remove("reasoning_tokens");
    for k in [
        "completion_tokens_details",
        "prompt_tokens_details",
        "input_tokens_details",
        "output_tokens_details",
    ] {
        out.remove(k);
    }
    // 口径归一（计价修复）：IR prompt_tokens 为「未缓存输入」，而 Gemini
    // promptTokenCount 语义为「含缓存命中」的全量输入 → 出站把 cache_read 加回，
    // 保持上游/客户端看到的协议语义不变。
    let prompt_out = u
        .prompt_tokens
        .saturating_add(u.cache_read_tokens.unwrap_or(0));
    out.insert("promptTokenCount".into(), Value::from(prompt_out));
    out.insert(
        "candidatesTokenCount".into(),
        Value::from(u.completion_tokens.saturating_sub(reasoning.unwrap_or(0))),
    );
    if let Some(t) = reasoning {
        out.insert("thoughtsTokenCount".into(), Value::from(t));
    }
    if let Some(t) = u.total_tokens {
        out.insert("totalTokenCount".into(), Value::from(t));
    }
    if let Some(c) = u.cache_read_tokens {
        out.insert("cachedContentTokenCount".into(), Value::from(c));
    }
    if u.cache_write_tokens.is_some() {
        ctx.degrade(
            "usage.cache_write_tokens",
            "Gemini 无 cache_write_tokens 对应字段",
        );
    }
    Value::Object(out)
}

/// 从 IR message 提取 candidate 的 content parts。
fn message_to_response_parts(m: &IrMessage, ctx: &mut ConvCtx) -> Vec<Value> {
    let mut parts: Vec<Value> = Vec::new();
    // 思考 → thought part
    if let Some(rc) = &m.reasoning_content {
        parts.push(serde_json::json!({"text": rc, "thought": true}));
    }
    if let Some(content) = &m.content {
        match content {
            IrContent::Text(s) => {
                if !s.is_empty() {
                    parts.push(serde_json::json!({"text": s}));
                }
            }
            IrContent::Parts(ps) => {
                for p in ps {
                    if let Some(pv) = part_to_json(p, ctx) {
                        parts.push(pv);
                    }
                }
            }
        }
    }
    for tc in &m.tool_calls {
        let args = args_string_to_value(&tc.arguments, "tool_call.arguments", ctx);
        parts.push(function_call_part(&tc.name, args, tc.signature.as_ref()));
    }
    parts
}

/// IR → 非流式响应 JSON（candidates[0].content、finishReason、usageMetadata）。
pub fn response_from_ir(resp: &IrResponse, ctx: &mut ConvCtx) -> Result<Value, ConvertError> {
    let mut body = resp.extra.clone();
    // 内部标记不写回响应
    body.remove("gemini_finish_reason");

    let mut candidates: Vec<Value> = Vec::new();
    for ch in &resp.choices {
        let msg = &ch.message;
        let parts = message_to_response_parts(msg, ctx);
        let mut content = Map::new();
        content.insert("role".into(), Value::String("model".into()));
        content.insert("parts".into(), Value::Array(parts));
        let mut cand = Map::new();
        cand.insert("content".into(), Value::Object(content));
        cand.insert("index".into(), Value::from(ch.index));
        if let Some(fr) = &ch.finish_reason {
            cand.insert(
                "finishReason".into(),
                Value::String(reverse_finish_reason(fr)),
            );
        }
        candidates.push(Value::Object(cand));
    }
    body.insert("candidates".into(), Value::Array(candidates));

    if let Some(u) = &resp.usage {
        body.insert("usageMetadata".into(), usage_metadata_to_json(u, ctx));
    }

    Ok(Value::Object(body))
}

// ---------------------------------------------------------------------------
// 流式 chunk
// ---------------------------------------------------------------------------

/// Gemini 流式状态。
/// 入站（chunk_to_ir）：分配工具调用序号；出站（chunk_from_ir）：聚合工具增量并在参数成合法 JSON 后才发。
#[derive(Debug, Default)]
pub struct StreamState {
    // 入站
    pub next_tool_index: u32,
    pub role_sent: bool,
    /// 入站多候选降级只记一次（ConvCtx 按帧新建，否则每帧刷 warn）
    pub multi_candidate_noted: bool,
    // 出站：工具调用聚合与发出跟踪
    pub tool_names: HashMap<u32, String>,
    pub tool_args: HashMap<u32, String>,
    /// 出站：IR 工具序号 → 供应商签名（thoughtSignature），随 functionCall 一起发出
    pub tool_signatures: HashMap<u32, String>,
    pub emitted_tools: HashSet<u32>,
}

fn delta_is_empty(d: &IrDelta) -> bool {
    d.role.is_none()
        && d.content.is_none()
        && d.reasoning_content.is_none()
        && d.tool_calls.is_empty()
}

/// SSE data 载荷 → IR chunk；无业务内容（空帧/无增量）返回 Ok(None)。
/// Gemini 流式 data 为完整 generateContent 响应 JSON（增量式）。
pub fn chunk_to_ir(
    data: &str,
    st: &mut StreamState,
    ctx: &mut ConvCtx,
) -> Result<Option<IrChunk>, ConvertError> {
    let v: Value = serde_json::from_str(data).map_err(|e| ConvertError::Parse(e.to_string()))?;
    let obj = v
        .as_object()
        .ok_or_else(|| ConvertError::Parse("chunk 不是对象".into()))?;
    let mut chunk = IrChunk::default();

    // 流内 error 帧（Gemini 兼容实现失败时在 SSE 里发 `{"error":{...}}`）：
    // 此前因无 candidates/usage/内容被 `Ok(None)` 丢弃，下游把失败当成功。
    // 现记录降级并产出 finish=failed 终止 chunk，与 stream_fail_end 的 Gemini 分支衔接。
    if let Some(err) = v.get("error").filter(|e| !e.is_null()) {
        let msg = err["message"].as_str().unwrap_or("未知错误");
        ctx.degrade("stream.error", format!("Gemini 流错误帧: {msg}"));
        chunk.choices.push(IrChunkChoice {
            index: 0,
            delta: IrDelta::default(),
            finish_reason: Some("failed".into()),
        });
        return Ok(Some(chunk));
    }

    let mut delta = IrDelta::default();
    let mut finish_reason: Option<String> = None;

    if let Some(arr) = v.get("candidates").and_then(|c| c.as_array()) {
        // 流式多候选（candidateCount>1）只取首个，其余增量丢弃（记一次降级）
        if arr.len() > 1 && !st.multi_candidate_noted {
            st.multi_candidate_noted = true;
            ctx.degrade("stream.candidates", "流式多候选仅取首个，其余候选增量丢弃");
        }
        if let Some(c) = arr.first() {
            // content + parts
            if let Some(content) = c.get("content") {
                if let Some(parts) = content.get("parts").and_then(|p| p.as_array()) {
                    for p in parts {
                        if let Some(t) = p["text"].as_str() {
                            if p["thought"].as_bool().unwrap_or(false) {
                                // 思考增量：同一 chunk 多 thought part 累加（此前覆盖丢增量）
                                match &mut delta.reasoning_content {
                                    Some(existing) => existing.push_str(t),
                                    None => delta.reasoning_content = Some(t.to_string()),
                                }
                            } else {
                                // 文本增量：同一 chunk 多 text part 拼接
                                match &mut delta.content {
                                    Some(existing) => existing.push_str(t),
                                    None => delta.content = Some(t.to_string()),
                                }
                            }
                        } else if let Some(fc) = p.get("functionCall") {
                            let name = fc["name"].as_str().unwrap_or_default().to_string();
                            let arguments = args_to_string(&fc["args"]);
                            let idx = st.next_tool_index;
                            st.next_tool_index += 1;
                            delta.tool_calls.push(IrToolCallDelta {
                                index: idx,
                                id: Some(format!("{name}_{idx}")),
                                name: Some(name),
                                arguments: Some(arguments),
                                signature: p["thoughtSignature"].as_str().map(String::from),
                            });
                        } else {
                            ctx.degrade("stream.content.part", "未知流式 part 结构，丢弃");
                        }
                    }
                }
                // 首帧带角色
                if !st.role_sent {
                    st.role_sent = true;
                    if delta.role.is_none() {
                        delta.role = Some(IrRole::Assistant);
                    }
                }
            }
            if let Some(fr) = c["finishReason"].as_str() {
                finish_reason = Some(normalize_finish_reason(fr));
                chunk
                    .extra
                    .insert("gemini_finish_reason".into(), Value::String(fr.to_string()));
            }
        }
    }

    if let Some(u) = v.get("usageMetadata") {
        chunk.usage = Some(parse_usage_metadata(u));
    }

    // 无业务内容 → 跳过
    if finish_reason.is_none() && chunk.usage.is_none() && delta_is_empty(&delta) {
        return Ok(None);
    }

    let choice = IrChunkChoice {
        index: 0,
        delta,
        finish_reason,
    };
    chunk.choices.push(choice);

    // 其他顶层字段 → extra
    for (k, val) in obj {
        if !matches!(k.as_str(), "candidates" | "usageMetadata") {
            chunk.extra.insert(k.clone(), val.clone());
        }
    }

    Ok(Some(chunk))
}

/// 强制冲刷 st 中未完成的工具聚合为 functionCall part。
fn flush_unfinished_tools(st: &mut StreamState, parts: &mut Vec<Value>) {
    let idxs: Vec<u32> = st.tool_args.keys().copied().collect();
    for i in idxs {
        if st.emitted_tools.contains(&i) {
            continue;
        }
        if let Some(name) = st.tool_names.get(&i) {
            let args_val = st
                .tool_args
                .get(&i)
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .unwrap_or_else(json_object);
            let sig = st.tool_signatures.get(&i);
            parts.push(function_call_part(name, args_val, sig));
            st.emitted_tools.insert(i);
        }
    }
}

/// IR chunk → Gemini 流式响应 JSON 字符串（单条）。
pub fn chunk_from_ir(
    chunk: &IrChunk,
    st: &mut StreamState,
    ctx: &mut ConvCtx,
) -> Result<Vec<String>, ConvertError> {
    let mut delta = IrDelta::default();
    let mut finish_reason: Option<String> = None;
    if let Some(c) = chunk.choices.first() {
        delta = c.delta.clone();
        finish_reason = c.finish_reason.clone();
    }
    let usage = chunk.usage.clone();

    // 上游流内失败（Anthropic/Responses 的 error 事件转成 IR finish=failed）：
    // Gemini 无失败终止语义（此前发 finishReason=FAILED，客户端当作正常结束），
    // 改为下发与 stream_fail_end 的 Gemini 分支同形的 error 帧；usage 一并挂上保留计费。
    if finish_reason.as_deref() == Some("failed") {
        let mut body = Map::new();
        body.insert(
            "error".into(),
            serde_json::json!({
                "code": 500, "message": "上游响应失败", "status": "INTERNAL"
            }),
        );
        if let Some(u) = &usage {
            body.insert("usageMetadata".into(), usage_metadata_to_json(u, ctx));
        }
        let s = serde_json::to_string(&Value::Object(body))
            .map_err(|e| ConvertError::Parse(e.to_string()))?;
        return Ok(vec![s]);
    }

    let mut parts: Vec<Value> = Vec::new();

    // 文本增量 → text part
    if let Some(text) = &delta.content {
        parts.push(serde_json::json!({"text": text}));
    }
    // 思考增量 → thought part
    if let Some(rc) = &delta.reasoning_content {
        parts.push(serde_json::json!({"text": rc, "thought": true}));
    }

    // 工具增量：累积，参数成合法 JSON 后才发 functionCall part
    for tc in &delta.tool_calls {
        let i = tc.index;
        if let Some(name) = &tc.name {
            st.tool_names.insert(i, name.clone());
        }
        if let Some(a) = &tc.arguments {
            st.tool_args.entry(i).or_default().push_str(a);
        }
        if let Some(sig) = &tc.signature {
            st.tool_signatures.insert(i, sig.clone());
        }
        if !st.emitted_tools.contains(&i) {
            if let (Some(name), Some(args_str)) = (st.tool_names.get(&i), st.tool_args.get(&i)) {
                // 仅在参数串看起来闭合时才尝试解析，避免每帧全量解析退化为 O(n²)。
                let trimmed = args_str.trim_end();
                if trimmed.ends_with('}') || trimmed.ends_with(']') {
                    if let Ok(args_val) = serde_json::from_str::<Value>(args_str) {
                        let sig = st.tool_signatures.get(&i);
                        parts.push(function_call_part(name, args_val, sig));
                        st.emitted_tools.insert(i);
                    }
                }
            }
        }
    }

    // finish_reason → 强制冲刷未完成的聚合
    if finish_reason.is_some() {
        flush_unfinished_tools(st, &mut parts);
    }

    let mut content = Map::new();
    content.insert("role".into(), Value::String("model".into()));
    content.insert("parts".into(), Value::Array(parts));

    let mut cand = Map::new();
    cand.insert("content".into(), Value::Object(content));
    cand.insert("index".into(), Value::from(0));
    if let Some(fr) = &finish_reason {
        cand.insert(
            "finishReason".into(),
            Value::String(reverse_finish_reason(fr)),
        );
    }

    let mut body = Map::new();
    body.insert(
        "candidates".into(),
        serde_json::json!([Value::Object(cand)]),
    );
    if let Some(u) = &usage {
        body.insert("usageMetadata".into(), usage_metadata_to_json(u, ctx));
    }
    // 其他 chunk 顶层字段（过滤内部标记）
    for (k, val) in &chunk.extra {
        if k != "gemini_finish_reason" {
            body.entry(k.clone()).or_insert_with(|| val.clone());
        }
    }

    let s = serde_json::to_string(&Value::Object(body))
        .map_err(|e| ConvertError::Parse(e.to_string()))?;
    Ok(vec![s])
}

/// Gemini 流无显式终止事件 → 返回空 vec，但先冲刷 st 中未完成工具调用（作为最后帧发出）。
pub fn stream_end(st: &mut StreamState, _ctx: &mut ConvCtx) -> Result<Vec<String>, ConvertError> {
    let mut parts: Vec<Value> = Vec::new();
    flush_unfinished_tools(st, &mut parts);
    if parts.is_empty() {
        return Ok(vec![]);
    }
    let mut content = Map::new();
    content.insert("role".into(), Value::String("model".into()));
    content.insert("parts".into(), Value::Array(parts));
    let mut cand = Map::new();
    cand.insert("content".into(), Value::Object(content));
    cand.insert("index".into(), Value::from(0));
    let body = serde_json::json!({"candidates": [Value::Object(cand)]});
    let s = serde_json::to_string(&body).map_err(|e| ConvertError::Parse(e.to_string()))?;
    Ok(vec![s])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> ConvCtx {
        ConvCtx::new()
    }

    #[test]
    fn responses_instructions_merge_into_system_instruction() {
        let j = serde_json::json!({
            "model": "gpt-6.2",
            "instructions": "be terse",
            "input": "hi"
        });
        let mut c = ctx();
        let req = crate::protocol::responses::request_to_ir(&j, &mut c).unwrap();
        let out = request_from_ir(&req, &mut c).unwrap();
        assert_eq!(out["systemInstruction"]["parts"][0]["text"], "be terse");
        assert!(c
            .degraded_header()
            .unwrap_or_default()
            .contains("instructions"));
    }

    #[test]
    fn mid_system_message_degrades_to_system_instruction() {
        let j = serde_json::json!({
            "model": "claude-opus-5-5",
            "max_tokens": 100,
            "system": "top",
            "messages": [
                {"role": "user", "content": "hi"},
                {"role": "system", "content": "be terse"},
                {"role": "assistant", "content": "ok"}
            ]
        });
        let mut c = ctx();
        let req = crate::protocol::anthropic::request_to_ir(&j, &mut c).unwrap();
        let out = request_from_ir(&req, &mut c).unwrap();
        assert_eq!(out["systemInstruction"]["parts"][0]["text"], "top");
        assert!(c
            .degraded_header()
            .unwrap_or_default()
            .contains("message.system"));
    }

    // ---------- 文本对话 ----------
    #[test]
    fn text_request_roundtrip() {
        let j = serde_json::json!({
            "systemInstruction": {"parts": [{"text": "You are helpful."}]},
            "contents": [
                {"role": "user", "parts": [{"text": "Hello"}]},
                {"role": "model", "parts": [{"text": "Hi there"}]}
            ],
            "generationConfig": {"maxOutputTokens": 100, "temperature": 0.7, "topP": 0.9}
        });
        let mut c = ctx();
        let req = request_to_ir(&j, &mut c).unwrap();
        assert_eq!(req.model, "", "model 留空由上层注入");
        assert_eq!(req.messages.len(), 3);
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
        assert_eq!(req.messages[2].role, IrRole::Assistant);
        assert_eq!(
            req.messages[2].content,
            Some(IrContent::Text("Hi there".into()))
        );
        assert_eq!(req.max_tokens, Some(100));
        assert_eq!(req.temperature, Some(0.7));
        assert_eq!(req.top_p, Some(0.9));

        let back = request_from_ir(&req, &mut c).unwrap();
        assert!(back.get("model").is_none(), "model 不写入 body");
        assert_eq!(
            back["systemInstruction"]["parts"][0]["text"],
            "You are helpful."
        );
        assert_eq!(back["contents"][0]["role"], "user");
        assert_eq!(back["contents"][0]["parts"][0]["text"], "Hello");
        assert_eq!(back["contents"][1]["role"], "model");
        assert_eq!(back["contents"][1]["parts"][0]["text"], "Hi there");
        assert_eq!(back["generationConfig"]["maxOutputTokens"], 100);
        assert_eq!(back["generationConfig"]["temperature"], 0.7);
        assert_eq!(back["generationConfig"]["topP"], 0.9);
    }

    // ---------- inline_data 图片 ----------
    #[test]
    fn inline_data_image_roundtrip() {
        let j = serde_json::json!({
            "contents": [{
                "role": "user",
                "parts": [
                    {"text": "what is this?"},
                    {"inlineData": {"mimeType": "image/png", "data": "AAAABBBB"}}
                ]
            }]
        });
        let mut c = ctx();
        let req = request_to_ir(&j, &mut c).unwrap();
        let parts = match &req.messages[0].content {
            Some(IrContent::Parts(p)) => p,
            other => panic!("应为 Parts: {other:?}"),
        };
        assert_eq!(parts.len(), 2);
        assert_eq!(
            parts[1],
            IrPart::ImageInline {
                media_type: "image/png".into(),
                data: "AAAABBBB".into()
            }
        );

        let back = request_from_ir(&req, &mut c).unwrap();
        assert_eq!(
            back["contents"][0]["parts"][1]["inlineData"]["mimeType"],
            "image/png"
        );
        assert_eq!(
            back["contents"][0]["parts"][1]["inlineData"]["data"],
            "AAAABBBB"
        );
    }

    // ---------- functionDeclarations + functionCall + functionResponse ----------
    #[test]
    fn tools_definitions_calls_and_results() {
        let j = serde_json::json!({
            "contents": [
                {"role": "user", "parts": [{"text": "weather in bj?"}]},
                {"role": "model", "parts": [{"functionCall": {"name": "get_weather", "args": {"city": "bj"}}}]},
                {"role": "user", "parts": [{"functionResponse": {"name": "get_weather", "response": {"temperature": 25}}}]}
            ],
            "tools": [{
                "functionDeclarations": [{
                    "name": "get_weather",
                    "description": "get weather",
                    "parameters": {"type": "object", "properties": {"city": {"type": "string"}}}
                }]
            }]
        });
        let mut c = ctx();
        let req = request_to_ir(&j, &mut c).unwrap();

        assert_eq!(req.tools.len(), 1);
        assert_eq!(req.tools[0].name, "get_weather");
        assert_eq!(req.tools[0].parameters["type"], "object");

        // functionCall → assistant tool_calls
        assert_eq!(req.messages[1].role, IrRole::Assistant);
        assert_eq!(req.messages[1].tool_calls.len(), 1);
        assert_eq!(req.messages[1].tool_calls[0].name, "get_weather");
        assert_eq!(req.messages[1].tool_calls[0].arguments, "{\"city\":\"bj\"}");
        assert_eq!(req.messages[1].tool_calls[0].id, "get_weather_0");

        // functionResponse → Tool 消息（tool_call_id 与 functionCall 合成 id 配对）
        assert_eq!(req.messages[2].role, IrRole::Tool);
        assert_eq!(
            req.messages[2].tool_call_id.as_deref(),
            Some("get_weather_0")
        );
        assert_eq!(
            req.messages[2].content,
            Some(IrContent::Text("{\"temperature\":25}".into()))
        );

        // IR → Gemini
        let back = request_from_ir(&req, &mut c).unwrap();
        assert_eq!(
            back["tools"][0]["functionDeclarations"][0]["name"],
            "get_weather"
        );
        assert_eq!(back["contents"][0]["parts"][0]["text"], "weather in bj?");
        assert_eq!(back["contents"][1]["role"], "model");
        assert_eq!(
            back["contents"][1]["parts"][0]["functionCall"]["name"],
            "get_weather"
        );
        assert_eq!(
            back["contents"][1]["parts"][0]["functionCall"]["args"]["city"],
            "bj"
        );
        assert_eq!(back["contents"][2]["role"], "user");
        assert_eq!(
            back["contents"][2]["parts"][0]["functionResponse"]["name"],
            "get_weather"
        );
        assert_eq!(
            back["contents"][2]["parts"][0]["functionResponse"]["response"]["temperature"],
            25
        );
    }

    // ---------- generationConfig 全字段映射（含 topK 进 ext） ----------
    #[test]
    fn generation_config_full_mapping() {
        let j = serde_json::json!({
            "contents": [{"role": "user", "parts": [{"text": "hi"}]}],
            "generationConfig": {
                "maxOutputTokens": 256,
                "temperature": 0.5,
                "topP": 0.95,
                "topK": 40,
                "stopSequences": ["END", "STOP"],
                "responseMimeType": "application/json"
            }
        });
        let mut c = ctx();
        let req = request_to_ir(&j, &mut c).unwrap();
        assert_eq!(req.max_tokens, Some(256));
        assert_eq!(req.temperature, Some(0.5));
        assert_eq!(req.top_p, Some(0.95));
        assert_eq!(req.ext.top_k, Some(40));
        assert_eq!(req.stop, Some(vec!["END".to_string(), "STOP".to_string()]));
        assert_eq!(
            req.response_format,
            Some(serde_json::json!({"type": "json_object"}))
        );

        let back = request_from_ir(&req, &mut c).unwrap();
        assert_eq!(back["generationConfig"]["maxOutputTokens"], 256);
        assert_eq!(back["generationConfig"]["temperature"], 0.5);
        assert_eq!(back["generationConfig"]["topP"], 0.95);
        assert_eq!(back["generationConfig"]["topK"], 40);
        assert_eq!(
            back["generationConfig"]["stopSequences"],
            serde_json::json!(["END", "STOP"])
        );
        assert_eq!(
            back["generationConfig"]["responseMimeType"],
            "application/json"
        );
    }

    // ---------- usageMetadata 提取（含 cached） ----------
    #[test]
    fn usage_metadata_extraction() {
        let j = serde_json::json!({
            "candidates": [{
                "content": {
                    "role": "model",
                    "parts": [
                        {"text": "hi there"},
                        {"thought": true, "text": "thinking..."}
                    ]
                },
                "finishReason": "STOP",
                "index": 0
            }],
            "usageMetadata": {
                "promptTokenCount": 10,
                "candidatesTokenCount": 5,
                "cachedContentTokenCount": 3,
                "thoughtsTokenCount": 2,
                "totalTokenCount": 15
            }
        });
        let mut c = ctx();
        let resp = response_to_ir(&j, &mut c).unwrap();
        assert_eq!(resp.choices.len(), 1);
        assert_eq!(resp.choices[0].finish_reason.as_deref(), Some("stop"));
        assert_eq!(
            resp.choices[0].message.content,
            Some(IrContent::Text("hi there".into()))
        );
        assert_eq!(
            resp.choices[0].message.reasoning_content.as_deref(),
            Some("thinking...")
        );
        assert_eq!(resp.extra["gemini_finish_reason"], "STOP");

        let u = resp.usage.as_ref().unwrap();
        // 口径归一：promptTokenCount=10 含缓存 3 → IR prompt=7、cache_read=3
        assert_eq!(u.prompt_tokens, 7);
        // 口径归一：completion = candidates(5) + thoughts(2)
        assert_eq!(u.completion_tokens, 7);
        assert_eq!(u.cache_read_tokens, Some(3));
        assert_eq!(u.total_tokens, Some(15));
        assert_eq!(u.extra["thoughtsTokenCount"], 2);
        assert_eq!(u.extra["reasoning_tokens"], 2);

        // IR → Gemini 响应
        let back = response_from_ir(&resp, &mut c).unwrap();
        assert_eq!(back["candidates"][0]["content"]["role"], "model");
        // 思考 part 在正文之前
        assert_eq!(
            back["candidates"][0]["content"]["parts"][0]["thought"],
            true
        );
        assert_eq!(
            back["candidates"][0]["content"]["parts"][0]["text"],
            "thinking..."
        );
        assert_eq!(
            back["candidates"][0]["content"]["parts"][1]["text"],
            "hi there"
        );
        assert_eq!(back["candidates"][0]["finishReason"], "STOP");
        // 出站把 cache_read 加回（口径归一）：IR prompt=7 + cached=3 → 10
        assert_eq!(back["usageMetadata"]["promptTokenCount"], 10);
        assert_eq!(back["usageMetadata"]["cachedContentTokenCount"], 3);
        // 回写防双计：candidates = completion(7) - reasoning(2) = 5
        assert_eq!(back["usageMetadata"]["candidatesTokenCount"], 5);
        assert_eq!(back["usageMetadata"]["thoughtsTokenCount"], 2);
        assert!(back["usageMetadata"].get("reasoning_tokens").is_none());
    }

    // ---------- 流式文本增量 ----------
    #[test]
    fn streaming_text_increments() {
        let mut c = ctx();
        let mut st = StreamState::default();

        let d1 = serde_json::json!({"candidates": [{"content": {"role": "model", "parts": [{"text": "Hello"}]}}]});
        let c1 = chunk_to_ir(&serde_json::to_string(&d1).unwrap(), &mut st, &mut c)
            .unwrap()
            .unwrap();
        assert_eq!(c1.choices[0].delta.role, Some(IrRole::Assistant));
        assert_eq!(c1.choices[0].delta.content.as_deref(), Some("Hello"));

        let d2 = serde_json::json!({"candidates": [{"content": {"role": "model", "parts": [{"text": " world"}]}}]});
        let c2 = chunk_to_ir(&serde_json::to_string(&d2).unwrap(), &mut st, &mut c)
            .unwrap()
            .unwrap();
        assert_eq!(c2.choices[0].delta.content.as_deref(), Some(" world"));

        // IR chunk → Gemini 流帧
        let out = chunk_from_ir(&c1, &mut st, &mut c).unwrap();
        let v: Value = serde_json::from_str(&out[0]).unwrap();
        assert_eq!(v["candidates"][0]["content"]["role"], "model");
        assert_eq!(v["candidates"][0]["content"]["parts"][0]["text"], "Hello");
    }

    // ---------- 流式工具调用聚合、冲刷、finish ----------
    #[test]
    fn streaming_tool_call_aggregation_and_flush() {
        let mut c = ctx();
        let mut st = StreamState::default();

        // 部分参数增量
        let d1 = serde_json::json!({"candidates": [{"content": {"role": "model", "parts": [
            {"functionCall": {"name": "get_weather", "args": {"city": "bj"}}}
        ]}}]});
        let c1 = chunk_to_ir(&serde_json::to_string(&d1).unwrap(), &mut st, &mut c)
            .unwrap()
            .unwrap();
        let tc = &c1.choices[0].delta.tool_calls[0];
        assert_eq!(tc.index, 0);
        assert_eq!(tc.name.as_deref(), Some("get_weather"));
        assert_eq!(tc.arguments.as_deref(), Some("{\"city\":\"bj\"}"));

        // 出站：参数分两片，首片不合法不发送
        let mut st2 = StreamState::default();
        let frag1 = serde_json::json!({
            "choices": [{"index": 0, "delta": {"tool_calls": [{"index": 0, "id": "call_1", "name": "get_weather", "arguments": "{\"ci"}]}, "finish_reason": null}]
        });
        let chunk1 = serde_json::from_value::<IrChunk>(frag1).unwrap();
        let out1 = chunk_from_ir(&chunk1, &mut st2, &mut c).unwrap();
        // 参数未成合法 JSON → 该帧不携带 functionCall part
        if out1[0].contains("functionCall") {
            // 极端：若 name 已有但 args 未完成，不应发
            panic!("参数未成合法 JSON，不应发出 functionCall");
        }

        // 第二片补齐参数 → 发出
        let frag2 = serde_json::json!({
            "choices": [{"index": 0, "delta": {"tool_calls": [{"index": 0, "arguments": "ty\":\"bj\"}"}]}, "finish_reason": null}]
        });
        let chunk2 = serde_json::from_value::<IrChunk>(frag2).unwrap();
        let out2 = chunk_from_ir(&chunk2, &mut st2, &mut c).unwrap();
        let v2: Value = serde_json::from_str(&out2[0]).unwrap();
        assert_eq!(
            v2["candidates"][0]["content"]["parts"][0]["functionCall"]["name"],
            "get_weather"
        );
        assert_eq!(
            v2["candidates"][0]["content"]["parts"][0]["functionCall"]["args"]["city"],
            "bj"
        );

        // finish_reason 强制冲刷未完成聚合
        let frag3 = serde_json::json!({
            "choices": [{"index": 0, "delta": {"tool_calls": [{"index": 1, "name": "other_tool", "arguments": "{\"x\""}]}, "finish_reason": "tool_calls"}]
        });
        let chunk3 = serde_json::from_value::<IrChunk>(frag3).unwrap();
        let out3 = chunk_from_ir(&chunk3, &mut st2, &mut c).unwrap();
        let v3: Value = serde_json::from_str(&out3[0]).unwrap();
        assert_eq!(v3["candidates"][0]["finishReason"], "STOP");
        // 未完成聚合被冲刷为一个 functionCall part
        assert_eq!(
            v3["candidates"][0]["content"]["parts"][0]["functionCall"]["name"],
            "other_tool"
        );

        // stream_end：无未完成聚合 → 空
        let mut empty_st = StreamState::default();
        assert_eq!(
            stream_end(&mut empty_st, &mut c).unwrap(),
            Vec::<String>::new()
        );
    }

    // ---------- URL 图片降级记录 ----------
    #[test]
    fn url_image_degraded() {
        let req = IrRequest {
            model: "m".into(),
            messages: vec![IrMessage {
                role: IrRole::User,
                content: Some(IrContent::Parts(vec![IrPart::ImageUrl {
                    url: "https://example.com/a.png".into(),
                }])),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut c = ctx();
        let back = request_from_ir(&req, &mut c).unwrap();
        // 以 fileData(fileUri) 携带
        assert_eq!(
            back["contents"][0]["parts"][0]["fileData"]["fileUri"],
            "https://example.com/a.png"
        );
        // 记录降级
        assert!(c.degraded.iter().any(|d| d.field == "image_url"));
    }
}

#[cfg(test)]
mod modern_field_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn thought_signature_roundtrip() {
        let mut ctx = ConvCtx::new();
        let v = json!({"contents": [
            {"role": "user", "parts": [{"text": "weather?"}]},
            {"role": "model", "parts": [{
                "functionCall": {"name": "get_weather", "args": {"city": "bj"}},
                "thoughtSignature": "sig_abc",
            }]},
            {"role": "user", "parts": [{"functionResponse": {"name": "get_weather", "response": {"t": 25}}}]}
        ]});
        let req = request_to_ir(&v, &mut ctx).unwrap();
        assert_eq!(
            req.messages[1].tool_calls[0].signature.as_deref(),
            Some("sig_abc")
        );
        let back = request_from_ir(&req, &mut ctx).unwrap();
        assert_eq!(
            back["contents"][1]["parts"][0]["thoughtSignature"],
            json!("sig_abc")
        );
    }

    #[test]
    fn thinking_config_roundtrip_and_effort_extraction() {
        let mut ctx = ConvCtx::new();
        let v = json!({
            "contents": [{"role": "user", "parts": [{"text": "hi"}]}],
            "generationConfig": {"thinkingConfig": {"thinkingLevel": "high", "includeThoughts": true}},
        });
        let req = request_to_ir(&v, &mut ctx).unwrap();
        assert_eq!(req.ext.effort.as_deref(), Some("high"));
        let back = request_from_ir(&req, &mut ctx).unwrap();
        assert_eq!(
            back["generationConfig"]["thinkingConfig"]["thinkingLevel"],
            json!("high")
        );
        assert_eq!(
            back["generationConfig"]["thinkingConfig"]["includeThoughts"],
            json!(true)
        );
    }

    #[test]
    fn chat_effort_converts_to_thinking_level() {
        let mut ctx = ConvCtx::new();
        let v = json!({
            "model": "m",
            "messages": [{"role": "user", "content": "hi"}],
            "reasoning_effort": "low",
        });
        let ir = crate::protocol::chat::request_to_ir(&v, &mut ctx).unwrap();
        let out = request_from_ir(&ir, &mut ctx).unwrap();
        assert_eq!(
            out["generationConfig"]["thinkingConfig"]["thinkingLevel"],
            json!("low")
        );
    }
}

#[cfg(test)]
mod prefill_tests {
    use super::*;
    use crate::protocol::chat;
    use serde_json::json;

    #[test]
    fn model_version_gate() {
        assert!(gemini_strict_params("gemini-3.6-flash"));
        assert!(gemini_strict_params("models/gemini-3.8-flash"));
        assert!(gemini_strict_params("gemini-4-hydrogen"));
        assert!(!gemini_strict_params("gemini-3.5-flash"));
        assert!(!gemini_strict_params("gemini-2.5-pro"));
        assert!(!gemini_strict_params("deepseek-v4"));
    }

    #[test]
    fn trailing_assistant_dropped_for_new_gemini() {
        let mut ctx = ConvCtx::new();
        let v = json!({
            "model": "gemini-3.6-flash",
            "messages": [
                {"role": "user", "content": "把这句话翻译成英文：你好"},
                {"role": "assistant", "content": "Translation:"},
            ],
        });
        let ir = chat::request_to_ir(&v, &mut ctx).unwrap();
        let out = request_from_ir(&ir, &mut ctx).unwrap();
        let contents = out["contents"].as_array().expect("contents 缺失");
        assert_eq!(contents.len(), 1);
        assert_eq!(contents[0]["role"], json!("user"));
        assert!(ctx
            .degraded_header()
            .unwrap_or_default()
            .contains("assistant_prefill"));
    }

    #[test]
    fn trailing_assistant_kept_for_old_gemini() {
        let mut ctx = ConvCtx::new();
        let v = json!({
            "model": "gemini-3.5-flash",
            "messages": [
                {"role": "user", "content": "hi"},
                {"role": "assistant", "content": "Translation:"},
            ],
        });
        let ir = chat::request_to_ir(&v, &mut ctx).unwrap();
        let out = request_from_ir(&ir, &mut ctx).unwrap();
        assert_eq!(out["contents"].as_array().unwrap().len(), 2);
    }
}

#[cfg(test)]
mod stream_error_tests {
    use super::*;
    use crate::protocol::ir::{IrChunk, IrChunkChoice, IrDelta, IrUsage};
    use serde_json::json;

    /// 入站：流内 `{"error":{...}}` 不再被 Ok(None) 丢弃，产出 failed 终止 chunk 并记降级。
    #[test]
    fn error_frame_yields_failed_chunk() {
        let mut ctx = ConvCtx::new();
        let mut st = StreamState::default();
        let data = json!({
            "error": { "code": 429, "message": "quota exceeded", "status": "RESOURCE_EXHAUSTED" }
        })
        .to_string();
        let chunk = chunk_to_ir(&data, &mut st, &mut ctx)
            .unwrap()
            .expect("error 帧应产出终止 chunk（此前被丢弃）");
        assert_eq!(chunk.choices.len(), 1);
        assert_eq!(chunk.choices[0].finish_reason.as_deref(), Some("failed"));
        assert!(ctx
            .degraded_header()
            .unwrap_or_default()
            .contains("stream.error"));
    }

    /// 出站：failed 终止 chunk 下发 error 帧（不再伪装成 finishReason 正常结束），并保留 usage。
    #[test]
    fn failed_chunk_emits_error_frame_with_usage() {
        let mut ctx = ConvCtx::new();
        let mut st = StreamState::default();
        let chunk = IrChunk {
            id: "x".into(),
            model: "gemini-2.5-pro".into(),
            created: 0,
            choices: vec![IrChunkChoice {
                index: 0,
                delta: IrDelta::default(),
                finish_reason: Some("failed".into()),
            }],
            usage: Some(IrUsage {
                prompt_tokens: 7,
                completion_tokens: 0,
                ..Default::default()
            }),
            ..Default::default()
        };
        let events = chunk_from_ir(&chunk, &mut st, &mut ctx).unwrap();
        assert_eq!(events.len(), 1, "{events:?}");
        let v: Value = serde_json::from_str(&events[0]).unwrap();
        assert_eq!(v["error"]["status"], "INTERNAL");
        assert_eq!(v["error"]["message"], "上游响应失败");
        assert!(
            v.get("candidates").is_none(),
            "失败不得下发 candidates: {v}"
        );
        assert!(v.get("usageMetadata").is_some(), "usage 应保留: {v}");
    }

    /// 同一 chunk 多 thought part：思考增量累加（此前后者覆盖前者）。
    #[test]
    fn multiple_thought_parts_accumulate() {
        let mut ctx = ConvCtx::new();
        let mut st = StreamState::default();
        let data = json!({
            "candidates": [{"content": {"parts": [
                {"text": "想一", "thought": true},
                {"text": "想二", "thought": true},
                {"text": "答案"}
            ]}}]
        })
        .to_string();
        let chunk = chunk_to_ir(&data, &mut st, &mut ctx).unwrap().unwrap();
        let d = &chunk.choices[0].delta;
        assert_eq!(d.reasoning_content.as_deref(), Some("想一想二"));
        assert_eq!(d.content.as_deref(), Some("答案"));
    }
}

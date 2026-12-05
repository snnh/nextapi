//! 上游渠道参数整形。
//!
//! 同一协议下的不同渠道对「思考强度 / 思考开关 / 采样参数」的接受形状并不一致：
//! 例如 OpenAI 兼容渠道里，Qwen 系认 `enable_thinking`，Kimi K3 只收
//! `reasoning_effort`，DeepSeek 用 `thinking{type}` + `reasoning_effort`；
//! Gemini 3.6 起忽略 `temperature/top_p/top_k`，部分渠道还要求
//! `thinkingConfig.includeThoughts`。
//!
//! 协议层只产出「目标协议的规范形状」，渠道差异由本模块按
//! `upstreams.extra.params` 声明改写，覆盖透传与转换两条路径。
//! 未配置任何字段时不做任何改动（保持协议层输出原样）。

use serde_json::{Map, Value};
use std::collections::BTreeMap;

use crate::protocol::ir::Protocol;

/// 渠道参数整形声明（`upstreams.extra.params`）。
///
/// 全部字段可选：未声明的维度不处理。
#[derive(Debug, Clone, Default, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct ParamStyle {
    /// 思考参数形状：
    /// - `thinking`：按协议规范形状发（`thinking{type}` + `reasoning_effort`），默认
    /// - `enable_thinking`：`enable_thinking: bool`（Qwen/DashScope、部分国内兼容渠道）
    /// - `effort_only`：只发思考强度，删除 `thinking`（如 Kimi K3）
    /// - `fixed`：思考恒开，写 `thinking: {type: "enabled"}`
    /// - `extended`：Anthropic 旧形状 `thinking: {type: "enabled", budget_tokens: N}`
    /// - `adaptive`：无条件写 `{type: "adaptive"}`（含 `disabled` 归一），
    ///   并删除 `effort=none`（恒开思考渠道不接受关闭）
    /// - `adaptive_keep_disabled`：思考块改为 adaptive，但保留 `disabled`
    ///   （可关闭思考的模型，如 MiniMax-M3）
    /// - `none`：删除一切思考参数（含 Gemini `thinkingConfig`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_style: Option<String>,
    /// 思考强度的落点（点路径，如 `reasoning_effort`、`output_config.effort`、
    /// `generationConfig.thinkingConfig.thinkingLevel`）。缺省沿用协议规范落点。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort_field: Option<String>,
    /// 需要剔除的字段点路径（如 Gemini 3.6+ 的 `generationConfig.temperature`）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub strip: Vec<String>,
    /// `max_tokens` 的字段名（Chat 协议）：`max_tokens`（默认）/ `max_completion_tokens`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens_field: Option<String>,
    /// `thinking_style = extended` 时的思考预算。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_budget: Option<u64>,
    /// Gemini：是否回传思考内容（`thinkingConfig.includeThoughts`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_thoughts: Option<bool>,
    /// Anthropic：是否保留会话中的 `role:"system"` 消息。
    /// - `None` / `true`：保留（默认，Anthropic 新行为）
    /// - `false`：折叠到顶层 `system`（兼容只接受 user/assistant 的兼容渠道）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mid_conversation_system: Option<bool>,
    /// 模型级覆盖：键为模型通配（与路由一致的 `*` 语法），命中后覆盖上面的同名字段。
    /// 用于同一渠道内混用多代模型（如 Kimi K3 与 K2.x、Qwen 与非 Qwen）。
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub by_model: BTreeMap<String, ParamStyle>,
}

impl ParamStyle {
    /// 是否为空声明（空则跳过整形）。
    pub fn is_noop(&self) -> bool {
        self.thinking_style.is_none()
            && self.effort_field.is_none()
            && self.strip.is_empty()
            && self.max_tokens_field.is_none()
            && self.thinking_budget.is_none()
            && self.include_thoughts.is_none()
            && self.mid_conversation_system.is_none()
            && self.by_model.is_empty()
    }

    /// 按模型解析出本次真正生效的声明：渠道级字段为底，最长命中的模型规则覆盖。
    /// 模型名为空或没有命中时不应用 `by_model`，保持渠道级行为。
    fn resolved(&self, model: &str) -> ParamStyle {
        let mut out = self.clone();
        out.by_model.clear();
        if model.is_empty() {
            return out;
        }
        let model_lower = model.to_ascii_lowercase();
        let mut best: Option<(&str, &ParamStyle)> = None;
        for (pattern, rule) in &self.by_model {
            if crate::routing::pattern_matches(&pattern.to_ascii_lowercase(), &model_lower)
                && best.is_none_or(|(p, _)| pattern.len() > p.len())
            {
                best = Some((pattern.as_str(), rule));
            }
        }
        if let Some((_, rule)) = best {
            out.overlay(rule);
        }
        out
    }

    /// 模型规则覆盖：只覆盖显式声明的字段，未声明字段继承渠道级配置。
    fn overlay(&mut self, rule: &ParamStyle) {
        if rule.thinking_style.is_some() {
            self.thinking_style = rule.thinking_style.clone();
        }
        if rule.effort_field.is_some() {
            self.effort_field = rule.effort_field.clone();
        }
        if !rule.strip.is_empty() {
            self.strip = rule.strip.clone();
        }
        if rule.max_tokens_field.is_some() {
            self.max_tokens_field = rule.max_tokens_field.clone();
        }
        if rule.thinking_budget.is_some() {
            self.thinking_budget = rule.thinking_budget;
        }
        if rule.include_thoughts.is_some() {
            self.include_thoughts = rule.include_thoughts;
        }
        if rule.mid_conversation_system.is_some() {
            self.mid_conversation_system = rule.mid_conversation_system;
        }
    }
}

/// 各协议下思考强度的规范落点（取第一个有值的）。
const EFFORT_PATHS: [&str; 4] = [
    "reasoning_effort",
    "reasoning.effort",
    "output_config.effort",
    "generationConfig.thinkingConfig.thinkingLevel",
];

/// 按模型解析渠道声明后改写请求体；模型未命中 `by_model` 时只应用渠道级声明。
pub fn apply_for_model(body: &mut Value, protocol: Protocol, style: &ParamStyle, model: &str) {
    let effective = style.resolved(model);
    if effective.is_noop() || !body.is_object() {
        return;
    }
    apply_effective(body, protocol, &effective);
}

/// Anthropic 目标：上游声明 `mid_conversation_system=false` 时，把
/// `messages[role="system"]` 折叠到顶层 `system`（兼容只接受 user/assistant 的渠道）。
/// 默认/true 不处理，保留 Anthropic 的消息级 system。
pub fn fold_anthropic_message_systems(
    body: &mut Value,
    style: &ParamStyle,
    model: &str,
    ctx: &mut crate::protocol::ConvCtx,
) {
    if style.resolved(model).mid_conversation_system != Some(false) {
        return;
    }
    let Some(obj) = body.as_object_mut() else {
        return;
    };
    let Some(messages) = obj.get_mut("messages").and_then(|v| v.as_array_mut()) else {
        return;
    };
    let mut moved = 0usize;
    let mut dropped_blocks = 0usize;
    let mut dropped_tool_changes = 0usize;
    let mut blocks: Vec<Value> = Vec::new();
    messages.retain(|m| {
        if m["role"].as_str() != Some("system") {
            return true;
        }
        moved += 1;
        match &m["content"] {
            Value::String(s) if !s.is_empty() => {
                blocks.push(serde_json::json!({"type": "text", "text": s}));
            }
            Value::Array(arr) => {
                for block in arr {
                    match block["type"].as_str() {
                        Some("text") => blocks.push(block.clone()),
                        Some("tool_addition" | "tool_removal" | "tool_reference") => {
                            dropped_tool_changes += 1;
                        }
                        _ => dropped_blocks += 1,
                    }
                }
            }
            _ => {}
        }
        false
    });
    if moved == 0 {
        return;
    }
    let existing = obj.remove("system");
    let mut merged: Vec<Value> = match existing {
        Some(Value::String(s)) if !s.is_empty() => {
            vec![serde_json::json!({"type": "text", "text": s})]
        }
        Some(Value::Array(arr)) => arr,
        _ => Vec::new(),
    };
    merged.extend(blocks);
    if !merged.is_empty() {
        obj.insert("system".into(), Value::Array(merged));
    }
    ctx.degrade(
        "mid_conversation_system",
        format!("上游声明不支持消息级 system，已把 {moved} 条合并到顶层 system"),
    );
    if dropped_tool_changes > 0 {
        ctx.degrade(
            "mid_conversation_tool_changes",
            format!(
                "上游声明不支持消息级 system，已丢弃 {dropped_tool_changes} 个工具追加/移除块；\
                 延迟加载工具需保留消息级 system（DeepSeek 等渠道请使用默认值 true）"
            ),
        );
    }
    if dropped_blocks > 0 {
        ctx.degrade(
            "message.system.content",
            format!("折叠消息级 system 时丢弃 {dropped_blocks} 个非 text block"),
        );
    }
}

/// 已解析声明的实际改写逻辑。
fn apply_effective(body: &mut Value, protocol: Protocol, style: &ParamStyle) {
    // 1. 剔除渠道不接受的字段
    for path in &style.strip {
        remove_path(body, path);
    }

    // 2. 思考强度改投到渠道字段
    if let Some(field) = &style.effort_field {
        if let Some(v) = take_effort(body) {
            set_path(body, field, v);
        }
    }

    // 3. 思考开关形状
    if let Some(kind) = style.thinking_style.as_deref() {
        apply_thinking_style(body, protocol, kind, style);
    }

    // 4. max_tokens 字段名（Chat）
    if let Some(field) = &style.max_tokens_field {
        if protocol == Protocol::OpenaiChat
            && field != "max_tokens"
            && field != "max_completion_tokens"
        {
            for k in ["max_tokens", "max_completion_tokens"] {
                if let Some(v) = body.get(k).cloned() {
                    remove_path(body, k);
                    set_path(body, field, v);
                }
            }
        } else if protocol == Protocol::OpenaiChat {
            for k in ["max_tokens", "max_completion_tokens"] {
                if k != field {
                    if let Some(v) = body.get(k).cloned() {
                        remove_path(body, k);
                        set_path(body, field, v);
                    }
                }
            }
        }
    }

    // 5. Gemini 思考内容回传
    if let Some(inc) = style.include_thoughts {
        if protocol == Protocol::Gemini {
            set_path(
                body,
                "generationConfig.thinkingConfig.includeThoughts",
                Value::Bool(inc),
            );
        }
    }
}

/// 按 `thinking_style` 写思考开关字段。
fn apply_thinking_style(body: &mut Value, protocol: Protocol, kind: &str, style: &ParamStyle) {
    match kind {
        "none" => {
            remove_path(body, "thinking");
            remove_path(body, "enable_thinking");
            remove_path(body, "generationConfig.thinkingConfig");
        }
        "enable_thinking" => {
            if protocol != Protocol::OpenaiChat {
                // enable_thinking 是 OpenAI 兼容渠道的私有字段，其他协议不适用
                return;
            }
            // 调用方未表达思考意图时不要凭空补 enable_thinking=true：
            // 部分 Qwen 以外的模型会直接拒绝该私有字段。只有出现 thinking 开关
            // 或思考强度时才改写成渠道私有字段。
            let has_thinking = body.get("thinking").is_some();
            let has_effort = EFFORT_PATHS
                .iter()
                .any(|path| get_path(body, path).is_some());
            if !has_thinking && !has_effort {
                return;
            }
            // reasoning_effort=none 与 thinking{type:disabled} 同义；其它强度值视为开启。
            let effort_none = EFFORT_PATHS
                .iter()
                .find_map(|path| get_path(body, path))
                .and_then(Value::as_str)
                .is_some_and(|v| v.eq_ignore_ascii_case("none"));
            let disabled = body["thinking"]["type"] == "disabled" || effort_none;
            remove_path(body, "thinking");
            set_path(body, "enable_thinking", Value::Bool(!disabled));
        }
        "effort_only" => {
            remove_path(body, "thinking");
            remove_path(body, "enable_thinking");
        }
        "reasoning_object" => {
            // OpenRouter 的规范形状是 `reasoning: {effort, max_tokens, exclude}`；
            // 把 OpenAI Chat 的 `reasoning_effort` 收敛到该对象，保留调用方已带的其他子字段。
            if protocol != Protocol::OpenaiChat {
                return;
            }
            remove_path(body, "thinking");
            remove_path(body, "enable_thinking");
            if let Some(effort) = take_effort(body) {
                let mut reasoning = body
                    .get("reasoning")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                reasoning.entry("effort".to_string()).or_insert(effort);
                set_path(body, "reasoning", Value::Object(reasoning));
            }
        }
        "adaptive" => {
            // 恒开思考的渠道不接受 effort=none（会 400）；可关闭模型忽略该值，
            // 一并删除以保持请求合法（Responses 也走 reasoning.effort）。
            drop_effort_none(body, style);
            // Responses 的请求 schema 没有 thinking 字段，只处理 Chat/Anthropic。
            if !matches!(protocol, Protocol::OpenaiChat | Protocol::Anthropic) {
                return;
            }
            remove_path(body, "enable_thinking");
            // enabled / disabled / adaptive / 其它形状统一为 adaptive，
            // 同时丢弃 Anthropic 的 budget_tokens。
            set_path(body, "thinking", serde_json::json!({ "type": "adaptive" }));
        }
        "adaptive_keep_disabled" => {
            drop_effort_none(body, style);
            if !matches!(protocol, Protocol::OpenaiChat | Protocol::Anthropic) {
                return;
            }
            remove_path(body, "enable_thinking");
            match body.get("thinking") {
                // 未表达思考意图时不注入，保留模型默认值（M3 默认关闭）。
                None => {}
                Some(t)
                    if t.get("type")
                        .and_then(Value::as_str)
                        .is_some_and(|v| v.eq_ignore_ascii_case("disabled")) =>
                {
                    // 可关闭思考的模型保留 disabled，避免把用户主动关闭改成开启。
                    set_path(body, "thinking", serde_json::json!({ "type": "disabled" }));
                }
                Some(_) => {
                    // enabled / adaptive / 其它形状统一为 MiniMax 接受的 adaptive。
                    set_path(body, "thinking", serde_json::json!({ "type": "adaptive" }));
                }
            }
        }
        "fixed" | "extended" if matches!(protocol, Protocol::OpenaiChat | Protocol::Anthropic) => {
            let mut t = Map::new();
            if kind == "extended" {
                t.insert("type".into(), Value::String("enabled".into()));
                if let Some(b) = style.thinking_budget {
                    t.insert("budget_tokens".into(), Value::from(b));
                }
            } else {
                t.insert("type".into(), Value::String("enabled".into()));
            }
            remove_path(body, "enable_thinking");
            set_path(body, "thinking", Value::Object(t));
        }
        // "thinking" 与其它未知值：保留协议层输出
        _ => {}
    }
}

/// 删除 `effort=none`：恒开思考渠道把它视为非法关闭，可关闭模型也会忽略它。
/// 同时检查渠道自定义的 `effort_field`，避免改投后漏删。
fn drop_effort_none(body: &mut Value, style: &ParamStyle) {
    let mut paths: Vec<&str> = style
        .effort_field
        .as_deref()
        .filter(|p| !p.is_empty())
        .into_iter()
        .collect();
    paths.extend(EFFORT_PATHS);
    for path in paths {
        let is_none = get_path(body, path)
            .and_then(Value::as_str)
            .is_some_and(|v| v.eq_ignore_ascii_case("none"));
        if is_none {
            remove_path(body, path);
        }
    }
}

/// 取走思考强度值（按协议规范落点顺序查找，命中后删除原字段）。
fn take_effort(body: &mut Value) -> Option<Value> {
    for path in EFFORT_PATHS {
        if let Some(v) = get_path(body, path).cloned() {
            remove_path(body, path);
            return Some(v);
        }
    }
    None
}

/// 读取点路径。空段跳过；不存在返回 None。
pub fn get_path<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    let mut cur = root;
    for seg in path.split('.').filter(|s| !s.is_empty()) {
        cur = cur.get(seg)?;
    }
    Some(cur)
}

/// 写入点路径（中间对象不存在则创建）。
pub fn set_path(root: &mut Value, path: &str, value: Value) {
    let segs: Vec<&str> = path.split('.').filter(|s| !s.is_empty()).collect();
    if segs.is_empty() {
        return;
    }
    let mut cur = root;
    for (i, seg) in segs.iter().enumerate() {
        if i == segs.len() - 1 {
            if !cur.is_object() {
                *cur = Value::Object(Map::new());
            }
            if let Some(o) = cur.as_object_mut() {
                o.insert((*seg).to_string(), value);
            }
            return;
        }
        if !cur.is_object() {
            *cur = Value::Object(Map::new());
        }
        let Some(o) = cur.as_object_mut() else {
            return;
        };
        cur = o
            .entry((*seg).to_string())
            .or_insert_with(|| Value::Object(Map::new()));
    }
}

/// 删除点路径（末级对象为空则一并删除父级空对象）。
pub fn remove_path(root: &mut Value, path: &str) {
    let segs: Vec<&str> = path.split('.').filter(|s| !s.is_empty()).collect();
    if segs.is_empty() {
        return;
    }
    remove_segs(root, &segs);
}

fn remove_segs(cur: &mut Value, segs: &[&str]) -> bool {
    if segs.len() == 1 {
        if let Some(o) = cur.as_object_mut() {
            o.remove(segs[0]);
            return o.is_empty();
        }
        return false;
    }
    let empty = match cur.as_object_mut().and_then(|o| o.get_mut(segs[0])) {
        Some(child) => remove_segs(child, &segs[1..]),
        None => false,
    };
    if empty {
        if let Some(o) = cur.as_object_mut() {
            o.remove(segs[0]);
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn style(v: Value) -> ParamStyle {
        serde_json::from_value(v).expect("声明解析失败")
    }

    fn apply(body: &mut Value, protocol: Protocol, style: &ParamStyle) {
        apply_for_model(body, protocol, style, "");
    }

    #[test]
    fn noop_when_empty() {
        let mut body = json!({"model":"m","temperature":0.7});
        let before = body.clone();
        apply(&mut body, Protocol::OpenaiChat, &ParamStyle::default());
        assert_eq!(body, before);
    }

    #[test]
    fn fold_anthropic_message_systems_when_disabled() {
        let st = style(json!({"mid_conversation_system": false}));
        let mut body = json!({
            "system": "top",
            "messages": [
                {"role": "user", "content": "hi"},
                {"role": "system", "content": "be terse"},
                {"role": "assistant", "content": "ok"}
            ]
        });
        let mut ctx = crate::protocol::ConvCtx::new();
        fold_anthropic_message_systems(&mut body, &st, "claude-opus-5-5", &mut ctx);
        let messages = body["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(body["system"][0]["text"], json!("top"));
        assert_eq!(body["system"][1]["text"], json!("be terse"));
        assert!(ctx
            .degraded_header()
            .unwrap_or_default()
            .contains("mid_conversation_system"));
    }

    #[test]
    fn fold_anthropic_message_systems_drops_tool_changes_with_warning() {
        let st = style(json!({"mid_conversation_system": false}));
        let mut body = json!({
            "messages": [
                {"role": "user", "content": "hi"},
                {"role": "system", "content": [
                    {"type": "text", "text": "be terse"},
                    {"type": "tool_addition", "tool": {"type": "tool_reference", "name": "get_weather"}}
                ]},
                {"role": "assistant", "content": "ok"}
            ]
        });
        let mut ctx = crate::protocol::ConvCtx::new();
        fold_anthropic_message_systems(&mut body, &st, "deepseek-flash", &mut ctx);
        // 消息级 system 被折叠，文本保留；工具追加块不能进入顶层 system，丢弃并记降级。
        assert_eq!(body["messages"].as_array().unwrap().len(), 2);
        assert_eq!(body["system"].as_array().unwrap().len(), 1);
        assert_eq!(body["system"][0]["text"], json!("be terse"));
        let degraded = ctx.degraded_header().unwrap_or_default();
        assert!(degraded.contains("mid_conversation_tool_changes"));
    }

    #[test]
    fn fold_anthropic_message_systems_keeps_by_default() {
        let st = style(json!({}));
        let mut body = json!({
            "system": "top",
            "messages": [
                {"role": "user", "content": "hi"},
                {"role": "system", "content": "be terse"},
                {"role": "assistant", "content": "ok"}
            ]
        });
        let before = body.clone();
        let mut ctx = crate::protocol::ConvCtx::new();
        fold_anthropic_message_systems(&mut body, &st, "claude-opus-5-5", &mut ctx);
        assert_eq!(body, before);
        assert!(ctx.degraded_header().is_none());
    }

    #[test]
    fn fold_anthropic_message_systems_by_model() {
        let st = style(json!({
            "mid_conversation_system": true,
            "by_model": {
                "claude-legacy*": {"mid_conversation_system": false}
            }
        }));
        let mut legacy = json!({
            "messages": [
                {"role": "user", "content": "hi"},
                {"role": "system", "content": "be terse"}
            ]
        });
        let mut ctx = crate::protocol::ConvCtx::new();
        fold_anthropic_message_systems(&mut legacy, &st, "claude-legacy-1", &mut ctx);
        assert_eq!(legacy["messages"].as_array().unwrap().len(), 1);
        assert_eq!(legacy["system"][0]["text"], json!("be terse"));

        let mut modern = json!({
            "messages": [
                {"role": "user", "content": "hi"},
                {"role": "system", "content": "be terse"}
            ]
        });
        let before = modern.clone();
        let mut ctx2 = crate::protocol::ConvCtx::new();
        fold_anthropic_message_systems(&mut modern, &st, "claude-opus-5-5", &mut ctx2);
        assert_eq!(modern, before);
    }

    #[test]
    fn enable_thinking_switches_shape() {
        let mut body =
            json!({"model":"m","thinking":{"type":"disabled"},"reasoning_effort":"high"});
        apply(
            &mut body,
            Protocol::OpenaiChat,
            &style(json!({"thinking_style":"enable_thinking"})),
        );
        assert_eq!(body["enable_thinking"], json!(false));
        assert!(body.get("thinking").is_none());
        // 强度字段不受形状切换影响
        assert_eq!(body["reasoning_effort"], json!("high"));
    }

    #[test]
    fn enable_thinking_defaults_on_without_thinking_block() {
        let mut body = json!({"model":"m","reasoning_effort":"low"});
        apply(
            &mut body,
            Protocol::OpenaiChat,
            &style(json!({"thinking_style":"enable_thinking"})),
        );
        assert_eq!(body["enable_thinking"], json!(true));
    }

    #[test]
    fn effort_only_drops_thinking_block() {
        let mut body =
            json!({"model":"m","thinking":{"type":"enabled"},"reasoning_effort":"medium"});
        apply(
            &mut body,
            Protocol::OpenaiChat,
            &style(json!({"thinking_style":"effort_only"})),
        );
        assert!(body.get("thinking").is_none());
        assert_eq!(body["reasoning_effort"], json!("medium"));
    }

    #[test]
    fn effort_field_moves_value_and_drops_source() {
        let mut body = json!({"model":"m","reasoning_effort":"xhigh"});
        apply(
            &mut body,
            Protocol::OpenaiChat,
            &style(json!({"effort_field":"output_config.effort"})),
        );
        assert_eq!(body["output_config"]["effort"], json!("xhigh"));
        assert!(body.get("reasoning_effort").is_none());
    }

    #[test]
    fn effort_field_fills_empty_target() {
        let mut body = json!({"model":"m"});
        apply(
            &mut body,
            Protocol::OpenaiChat,
            &style(json!({"effort_field":"reasoning_effort"})),
        );
        assert!(body.get("reasoning_effort").is_none());
    }

    #[test]
    fn adaptive_and_extended_shapes() {
        // 原有语义：adaptive 无条件写入（恒开思考渠道）。
        let mut body = json!({"model":"m"});
        apply(
            &mut body,
            Protocol::Anthropic,
            &style(json!({"thinking_style":"adaptive"})),
        );
        assert_eq!(body["thinking"], json!({"type":"adaptive"}));

        // Anthropic enabled + budget → MiniMax 接受的 adaptive，budget 丢弃。
        let mut body = json!({
            "model":"m",
            "thinking":{"type":"enabled","budget_tokens":32000}
        });
        apply(
            &mut body,
            Protocol::Anthropic,
            &style(json!({"thinking_style":"adaptive"})),
        );
        assert_eq!(body["thinking"], json!({"type":"adaptive"}));

        // 恒开渠道：disabled 与 effort=none 都要改成合法形状。
        let mut body = json!({
            "model":"m",
            "thinking":{"type":"disabled"},
            "reasoning_effort":"none"
        });
        apply(
            &mut body,
            Protocol::OpenaiChat,
            &style(json!({"thinking_style":"adaptive"})),
        );
        assert_eq!(body["thinking"], json!({"type":"adaptive"}));
        assert!(body.get("reasoning_effort").is_none());

        // 可关闭模型：保留 disabled，只把 enabled 改成 adaptive。
        let mut disabled = json!({"model":"m","thinking":{"type":"disabled"}});
        apply(
            &mut disabled,
            Protocol::Anthropic,
            &style(json!({"thinking_style":"adaptive_keep_disabled"})),
        );
        assert_eq!(disabled["thinking"], json!({"type":"disabled"}));

        let mut enabled = json!({
            "model":"m",
            "thinking":{"type":"enabled","budget_tokens":8000}
        });
        apply(
            &mut enabled,
            Protocol::Anthropic,
            &style(json!({"thinking_style":"adaptive_keep_disabled"})),
        );
        assert_eq!(enabled["thinking"], json!({"type":"adaptive"}));

        let mut absent = json!({"model":"m"});
        apply(
            &mut absent,
            Protocol::Anthropic,
            &style(json!({"thinking_style":"adaptive_keep_disabled"})),
        );
        assert!(absent.get("thinking").is_none());

        // Responses 没有 thinking 字段，不写入；但 reasoning.effort=none 仍要删除。
        let mut responses = json!({
            "model":"m",
            "thinking":{"type":"enabled"},
            "reasoning":{"effort":"none"}
        });
        apply(
            &mut responses,
            Protocol::OpenaiResponses,
            &style(json!({"thinking_style":"adaptive"})),
        );
        assert_eq!(
            responses,
            json!({"model":"m","thinking":{"type":"enabled"}})
        );

        let mut body = json!({"model":"m"});
        apply(
            &mut body,
            Protocol::Anthropic,
            &style(json!({"thinking_style":"extended","thinking_budget":32000})),
        );
        assert_eq!(body["thinking"]["type"], json!("enabled"));
        assert_eq!(body["thinking"]["budget_tokens"], json!(32000));
    }

    #[test]
    fn strip_removes_sampling_params() {
        let mut body =
            json!({"generationConfig":{"temperature":0.7,"topP":0.9,"maxOutputTokens":100}});
        apply(
            &mut body,
            Protocol::Gemini,
            &style(json!({"strip":["generationConfig.temperature","generationConfig.topP"]})),
        );
        assert!(body["generationConfig"].get("temperature").is_none());
        assert!(body["generationConfig"].get("topP").is_none());
        assert_eq!(body["generationConfig"]["maxOutputTokens"], json!(100));
    }

    #[test]
    fn max_tokens_field_renames_once() {
        let mut body = json!({"model":"m","max_tokens":512});
        apply(
            &mut body,
            Protocol::OpenaiChat,
            &style(json!({"max_tokens_field":"max_completion_tokens"})),
        );
        assert_eq!(body["max_completion_tokens"], json!(512));
        assert!(body.get("max_tokens").is_none());

        // 只改字段名，不给未提供上限的请求补默认值
        let mut no_limit = json!({"model":"m"});
        apply(
            &mut no_limit,
            Protocol::OpenaiChat,
            &style(json!({"max_tokens_field":"max_completion_tokens"})),
        );
        assert!(no_limit.get("max_tokens").is_none());
        assert!(no_limit.get("max_completion_tokens").is_none());
    }

    #[test]
    fn include_thoughts_only_for_gemini() {
        let mut body = json!({"generationConfig":{"thinkingConfig":{"thinkingLevel":"high"}}});
        apply(
            &mut body,
            Protocol::Gemini,
            &style(json!({"include_thoughts":true})),
        );
        assert_eq!(
            body["generationConfig"]["thinkingConfig"]["includeThoughts"],
            json!(true)
        );
        // 非 Gemini 协议不写（避免污染请求体）
        let mut other = json!({"model":"m"});
        apply(
            &mut other,
            Protocol::OpenaiChat,
            &style(json!({"include_thoughts":true})),
        );
        assert!(other.get("generationConfig").is_none());
    }

    #[test]
    fn thinking_style_none_clears_gemini_config() {
        let mut body = json!({"generationConfig":{"thinkingConfig":{"thinkingLevel":"high"},"maxOutputTokens":8}});
        apply(
            &mut body,
            Protocol::Gemini,
            &style(json!({"thinking_style":"none"})),
        );
        assert!(body["generationConfig"].get("thinkingConfig").is_none());
        assert_eq!(body["generationConfig"]["maxOutputTokens"], json!(8));
    }

    #[test]
    fn enable_thinking_respects_none_effort() {
        let mut body = json!({"model":"qwen-plus","reasoning_effort":"none"});
        apply_for_model(
            &mut body,
            Protocol::OpenaiChat,
            &style(json!({"thinking_style":"enable_thinking"})),
            "qwen-plus",
        );
        assert_eq!(body["enable_thinking"], json!(false));
    }

    #[test]
    fn enable_thinking_does_not_force_without_intent() {
        let mut body = json!({"model":"qwen-plus"});
        apply(
            &mut body,
            Protocol::OpenaiChat,
            &style(json!({"thinking_style":"enable_thinking"})),
        );
        // 调用方没提思考，不应凭空写 enable_thinking=true
        assert!(body.get("enable_thinking").is_none());
        assert_eq!(body["model"], json!("qwen-plus"));
    }

    #[test]
    fn by_model_rule_overrides_channel_style() {
        let st = style(json!({
            "thinking_style":"enable_thinking",
            "by_model":{
                "kimi-k3*":{"thinking_style":"effort_only"},
                "kimi-k3-turbo*":{"thinking_style":"reasoning_object"}
            }
        }));

        let mut k2 = json!({"model":"kimi-k2","thinking":{"type":"enabled"}});
        apply_for_model(&mut k2, Protocol::OpenaiChat, &st, "kimi-k2");
        assert_eq!(k2["enable_thinking"], json!(true));

        let mut k3 =
            json!({"model":"kimi-k3","thinking":{"type":"enabled"},"reasoning_effort":"high"});
        apply_for_model(&mut k3, Protocol::OpenaiChat, &st, "kimi-k3");
        assert!(k3.get("thinking").is_none());
        assert_eq!(k3["reasoning_effort"], json!("high"));

        // 最长通配优先：kimi-k3-turbo* 覆盖 kimi-k3*
        let mut turbo = json!({"model":"kimi-k3-turbo","reasoning_effort":"high"});
        apply_for_model(&mut turbo, Protocol::OpenaiChat, &st, "KIMI-K3-TURBO");
        assert_eq!(turbo["reasoning"]["effort"], json!("high"));
        assert!(turbo.get("reasoning_effort").is_none());
    }

    #[test]
    fn reasoning_object_preserves_other_subfields() {
        let mut body = json!({
            "model":"m",
            "thinking":{"type":"enabled"},
            "reasoning":{"exclude":true},
            "reasoning_effort":"high"
        });
        apply_for_model(
            &mut body,
            Protocol::OpenaiChat,
            &style(json!({"thinking_style":"reasoning_object"})),
            "m",
        );
        assert!(body.get("thinking").is_none());
        assert!(body.get("reasoning_effort").is_none());
        assert_eq!(body["reasoning"]["effort"], json!("high"));
        assert_eq!(body["reasoning"]["exclude"], json!(true));
    }

    #[test]
    fn remove_path_prunes_empty_parent() {
        let mut body = json!({"output_config":{"effort":"high"},"model":"m"});
        remove_path(&mut body, "output_config.effort");
        assert!(body.get("output_config").is_none());
        assert_eq!(body["model"], json!("m"));
    }
}

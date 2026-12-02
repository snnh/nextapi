//! 官方服务端工具（provider-native server tools）与同协议私有工具扩展的统一识别。
//!
//! 这里只做只读分类：判断请求是否声明了官方工具、是否携带上一轮的工具产物，
//! 不解析、不改写工具内容和响应体。识别为官方工具后由网关统一要求同协议透传，
//! 从而把各协议的私有 wire 格式原样交给上游。
//!
//! 除经典 server tool 外，延迟加载 / 中途工具变更（Anthropic `defer_loading`、
//! `tool_addition`、`tool_reference`；Responses `tool_search` 系列）也属于只能
//! 同协议透传的私有扩展：跨协议没有等价语义，丢掉会破坏客户端的工具目录。
//!
//! 普通 function tools 不属于此列；它们可以进入 IR 做跨协议转换。

use serde_json::Value;

use crate::protocol::Protocol;

/// 一次请求对官方服务端工具的使用情况。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ServerToolUse {
    /// 请求是否声明了官方工具（`tools` / `web_search_options`）。
    pub declared: bool,
    /// 请求是否携带了上一轮官方工具产物（calls / results / citations）。
    pub artifacts: bool,
}

impl ServerToolUse {
    /// 是否需要在入口协议上原样透传。
    pub fn requires_passthrough(self) -> bool {
        self.declared || self.artifacts
    }
}

/// 识别请求中的官方服务端工具用法。
///
/// 四协议的私有结构都在本模块集中归类，调用方只消费 [`ServerToolUse`]，
/// 不需要再按协议分支判断。
pub fn detect(entry: Protocol, body: &Value) -> ServerToolUse {
    let tools = body.get("tools").and_then(Value::as_array);
    ServerToolUse {
        declared: declares_server_tools(entry, body, tools),
        artifacts: carries_server_tool_artifacts(entry, body),
    }
}

fn declares_server_tools(entry: Protocol, body: &Value, tools: Option<&Vec<Value>>) -> bool {
    match entry {
        Protocol::OpenaiChat => {
            // Chat 的联网搜索是顶层 web_search_options；显式 null 表示未启用。
            // tools[] 中只有显式非 function 类型才算官方工具；缺 type 但带 function
            // 的请求常见于宽松客户端，按普通函数工具处理，避免误判成 503。
            body.get("web_search_options").is_some_and(|v| !v.is_null())
                || tools.is_some_and(|ts| {
                    ts.iter()
                        .any(|t| match t.get("type").and_then(Value::as_str) {
                            Some("function") => false,
                            Some(_) => true,
                            None => t.get("function").is_none(),
                        })
                })
        }
        Protocol::OpenaiResponses => tools.is_some_and(|ts| {
            ts.iter()
                .any(|t| match t.get("type").and_then(Value::as_str) {
                    // function 由 IR 转换；custom 是客户端自由格式工具，不是服务端托管工具。
                    Some("function") | Some("custom") => false,
                    Some(_) => true,
                    // 缺 type 时不强制透传，交给既有转换/降级路径处理。
                    None => false,
                })
        }),
        Protocol::Anthropic => {
            body.get("mcp_servers").is_some()
                || tools.is_some_and(|ts| ts.iter().any(anthropic_server_tool))
        }
        Protocol::Gemini => tools.is_some_and(|ts| {
            ts.iter().any(|t| {
                t.as_object().is_some_and(|o| {
                    // functionDeclarations 是普通函数工具；其余键（googleSearch /
                    // codeExecution / 未来官方工具）都按官方工具处理。
                    o.keys().any(|k| k != "functionDeclarations")
                })
            })
        }),
    }
}

fn anthropic_server_tool(t: &Value) -> bool {
    // 延迟加载的工具仍是普通客户端工具（带 input_schema），但 `defer_loading`
    // 与后续 tool_addition 只能在同协议内生效，不能交给跨协议转换。
    if t.get("defer_loading").and_then(Value::as_bool) == Some(true) {
        return true;
    }
    // 普通自定义工具必须带 input_schema；显式 type 但无 schema 的条目（web_search_*、
    // DeepSeek `deepseek_*` 等）按服务端工具处理。缺 type 且只有 name 的无参工具
    // 仍按普通工具，不让宽松客户端被误判成必须同协议透传。
    if t.get("input_schema").and_then(Value::as_object).is_some() {
        return false;
    }
    match t.get("type").and_then(Value::as_str) {
        Some("function") | Some("custom") => false,
        Some(_) => true,
        None => false,
    }
}

fn carries_server_tool_artifacts(entry: Protocol, body: &Value) -> bool {
    match entry {
        Protocol::OpenaiChat => chat_artifacts(body),
        Protocol::OpenaiResponses => responses_artifacts(body),
        Protocol::Anthropic => anthropic_artifacts(body),
        Protocol::Gemini => gemini_artifacts(body),
    }
}

fn chat_artifacts(body: &Value) -> bool {
    body.get("messages")
        .and_then(Value::as_array)
        .is_some_and(|msgs| {
            msgs.iter().any(|m| {
                // DeepSeek Chat 把服务端工具调用放在扩展字段 server_tool_calls；
                // 引用标记也可能单独残留，二者都说明上一轮用过官方工具。
                non_empty_array(m.get("server_tool_calls"))
                    || non_empty_array(m.get("server_tool_results"))
                    || non_empty_array(m.get("annotations"))
            })
        })
}

fn responses_artifacts(body: &Value) -> bool {
    body.get("input")
        .and_then(Value::as_array)
        .is_some_and(|items| {
            items.iter().any(|it| {
                it.get("type")
                    .and_then(Value::as_str)
                    .is_some_and(responses_native_artifact)
            })
        })
}

/// Responses 里除普通 function 调用外的工具产物都按 native 处理。
///
/// 用形状而不是枚举名称判断，新增服务端工具（如未来的 `*_call`）无需改网关；
/// 宁可多走一次同协议透传，也不把私有产物交给跨协议转换丢弃。
fn responses_native_artifact(ty: &str) -> bool {
    !matches!(
        ty,
        "message" | "reasoning" | "function_call" | "function_call_output" | "item_reference"
    ) && (ty.ends_with("_call")
        || ty.ends_with("_call_output")
        // DeepSeek Responses 的工具延迟加载：tool_search_output 携带新工具定义，
        // 名字不以 _call_output 结尾，单独列出。
        || ty == "tool_search_output"
        || ty.starts_with("mcp_")
        || ty.starts_with("local_shell_"))
}

fn anthropic_artifacts(body: &Value) -> bool {
    body.get("messages")
        .and_then(Value::as_array)
        .is_some_and(|msgs| {
            msgs.iter().any(|m| {
                m.get("content")
                    .and_then(Value::as_array)
                    .is_some_and(|blocks| blocks.iter().any(anthropic_native_block))
            })
        })
}

/// 单个 Anthropic content block 是否只能在同协议内原样回传。
///
/// 覆盖官方 server tool 产物、消息级工具变更，以及 `tool_result` 内嵌套的
/// `tool_reference`（DeepSeek 延迟加载工具会把它放在 tool_result.content 里）。
fn anthropic_native_block(b: &Value) -> bool {
    if b.get("type").and_then(Value::as_str).is_some_and(|ty| {
        ty == "server_tool_use"
            || ty == "tool_addition"
            || ty == "tool_removal"
            || ty == "tool_reference"
            || ty.ends_with("_tool_use")
            || (ty.ends_with("_tool_result") && !ty.starts_with("function"))
    }) {
        return true;
    }
    b.get("content")
        .and_then(Value::as_array)
        .is_some_and(|inner| inner.iter().any(anthropic_native_block))
}

fn gemini_artifacts(body: &Value) -> bool {
    body.get("contents")
        .and_then(Value::as_array)
        .is_some_and(|contents| {
            contents.iter().any(|c| {
                c.get("parts")
                    .and_then(Value::as_array)
                    .is_some_and(|parts| {
                        parts.iter().any(|p| {
                            p.get("executableCode").is_some()
                                || p.get("codeExecutionResult").is_some()
                        })
                    })
            })
        })
}

fn non_empty_array(v: Option<&Value>) -> bool {
    v.and_then(Value::as_array).is_some_and(|a| !a.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn server_tools_are_classified_per_protocol() {
        let chat = json!({
            "web_search_options": {"search_context_size": "high"},
            "tools": [{"type": "function", "function": {"name": "f"}}]
        });
        let use_ = detect(Protocol::OpenaiChat, &chat);
        assert!(use_.declared);
        assert!(!use_.artifacts);
        assert!(use_.requires_passthrough());

        assert!(
            detect(
                Protocol::OpenaiChat,
                &json!({"tools":[{"type":"deepseek_web_search"}]})
            )
            .declared
        );
        assert!(!detect(
            Protocol::OpenaiChat,
            &json!({"tools":[{"type":"function","function":{"name":"f"}}]})
        )
        .requires_passthrough());
        // 兼容性边界：null / 缺 type 的普通函数 / 无 schema 的无参工具不应误判为官方工具。
        assert!(
            !detect(Protocol::OpenaiChat, &json!({"web_search_options": null}))
                .requires_passthrough()
        );
        assert!(!detect(
            Protocol::OpenaiChat,
            &json!({"tools":[{"function":{"name":"f"}}]})
        )
        .requires_passthrough());

        assert!(
            detect(
                Protocol::OpenaiResponses,
                &json!({"tools":[{"type":"web_search_preview"}]})
            )
            .declared
        );
        assert!(
            detect(
                Protocol::OpenaiResponses,
                &json!({"tools":[{"type":"deepseek_web_search"}]})
            )
            .declared
        );
        assert!(
            detect(
                Protocol::OpenaiResponses,
                &json!({"tools":[{"type":"future_server_search","config":{}}]})
            )
            .declared
        );
        // DeepSeek Responses 延迟加载入口：tool_search 是客户端执行的工具搜索，
        // 但 tool_search_output 只能在同协议内生效。
        assert!(
            detect(
                Protocol::OpenaiResponses,
                &json!({"tools":[{"type":"tool_search","execution":"client"}]})
            )
            .declared
        );
        assert!(
            !detect(
                Protocol::OpenaiResponses,
                &json!({"tools":[{"type":"function","name":"f"}]})
            )
            .declared
        );
        assert!(
            !detect(
                Protocol::OpenaiResponses,
                &json!({"tools":[{"type":"custom","name":"freeform"}]})
            )
            .declared
        );

        assert!(
            detect(
                Protocol::Anthropic,
                &json!({"tools":[{"type":"web_search_20250305","name":"web_search"}]})
            )
            .declared
        );
        assert!(
            detect(
                Protocol::Anthropic,
                &json!({"tools":[{"type":"deepseek_web_search","name":"deepseek_web_search"}]})
            )
            .declared
        );
        assert!(
            detect(
                Protocol::Anthropic,
                &json!({"tools":[{"type":"deepseek_read_url","name":"deepseek_read_url"}]})
            )
            .declared
        );
        assert!(
            !detect(
                Protocol::Anthropic,
                &json!({"tools":[{"name":"f","input_schema":{"type":"object"}}]})
            )
            .declared
        );
        // DeepSeek 延迟加载：普通工具 + defer_loading 也必须同协议透传。
        assert!(
            detect(
                Protocol::Anthropic,
                &json!({"tools":[{"name":"get_weather","input_schema":{"type":"object"},"defer_loading":true}]})
            )
            .declared
        );
        assert!(
            !detect(
                Protocol::Anthropic,
                &json!({"tools":[{"name":"get_weather","input_schema":{"type":"object"},"defer_loading":false}]})
            )
            .declared
        );
        assert!(!detect(Protocol::Anthropic, &json!({"tools":[{"name":"f"}]})).declared);
        assert!(
            detect(
                Protocol::Anthropic,
                &json!({"tools":[{"type":"future_tool_2026","name":"future"}]})
            )
            .declared
        );
        assert!(
            detect(
                Protocol::Anthropic,
                &json!({"mcp_servers":[{"type":"url","url":"https://mcp.example.com"}]})
            )
            .declared
        );

        assert!(
            detect(
                Protocol::Gemini,
                &json!({"tools":[{"googleSearch":{}}, {"functionDeclarations":[]}]})
            )
            .declared
        );
        assert!(
            detect(
                Protocol::Gemini,
                &json!({"tools":[{"futureServerTool":{}}]})
            )
            .declared
        );
        assert!(
            !detect(
                Protocol::Gemini,
                &json!({"tools":[{"functionDeclarations":[{"name":"f"}]}]})
            )
            .declared
        );
    }

    #[test]
    fn server_tool_artifacts_are_classified_per_protocol() {
        assert!(
            detect(
                Protocol::OpenaiResponses,
                &json!({"input":[{"type":"web_search_call","id":"ws_1"}]})
            )
            .artifacts
        );
        assert!(
            !detect(
                Protocol::OpenaiResponses,
                &json!({"input":[{"type":"function_call","name":"f"}]})
            )
            .artifacts
        );
        assert!(
            detect(
                Protocol::OpenaiResponses,
                &json!({"input":[{"type":"custom_tool_call","id":"c1"}]})
            )
            .artifacts
        );
        assert!(
            detect(
                Protocol::OpenaiResponses,
                &json!({"input":[{"type":"future_server_call","id":"f1"}]})
            )
            .artifacts
        );
        // DeepSeek Responses 工具追加：tool_search_output 携带新工具定义。
        assert!(
            detect(
                Protocol::OpenaiResponses,
                &json!({"input":[{"type":"tool_search_output","call_id":"c1","tools":[
                    {"type":"function","name":"get_weather","parameters":{"type":"object"}}
                ]}]})
            )
            .artifacts
        );

        assert!(
            detect(
                Protocol::OpenaiChat,
                &json!({"messages":[{"role":"assistant","content":"ok","server_tool_calls":[
                    {"index":0,"calls":[{"type":"deepseek_web_search","kind":"search"}]}
                ]}]})
            )
            .artifacts
        );
        assert!(
            detect(
                Protocol::OpenaiChat,
                &json!({"messages":[{"role":"assistant","content":"ok","annotations":[
                    {"type":"url_citation","url_citation":{"url":"https://example.com"}}
                ]}]})
            )
            .artifacts
        );
        assert!(
            !detect(
                Protocol::OpenaiChat,
                &json!({"messages":[{"role":"assistant","content":"ok","server_tool_calls":[]}]})
            )
            .artifacts
        );

        assert!(
            detect(
                Protocol::Anthropic,
                &json!({"messages":[{"role":"assistant","content":[
                    {"type":"server_tool_use","id":"s1"},
                    {"type":"web_search_tool_result","tool_use_id":"s1"}
                ]}]})
            )
            .artifacts
        );
        assert!(
            detect(
                Protocol::Anthropic,
                &json!({"messages":[{"role":"assistant","content":[
                    {"type":"future_tool_use","id":"f1"}
                ]}]})
            )
            .artifacts
        );
        assert!(
            !detect(
                Protocol::Anthropic,
                &json!({"messages":[{"role":"user","content":[
                    {"type":"tool_result","tool_use_id":"t1","content":"ok"}
                ]}]})
            )
            .artifacts
        );
        // DeepSeek 工具追加：消息级 system 的 tool_addition 与 tool_result 内的
        // tool_reference 都只能在同协议内回传。
        assert!(
            detect(
                Protocol::Anthropic,
                &json!({"messages":[{"role":"system","content":[
                    {"type":"tool_addition","tool":{"type":"tool_reference","name":"get_weather"}}
                ]}]})
            )
            .artifacts
        );
        assert!(
            detect(
                Protocol::Anthropic,
                &json!({"messages":[{"role":"user","content":[
                    {"type":"tool_result","tool_use_id":"t1","content":[
                        {"type":"tool_reference","tool_name":"get_weather"},
                        {"type":"text","text":"continue"}
                    ]}
                ]}]})
            )
            .artifacts
        );
        assert!(
            detect(
                Protocol::Anthropic,
                &json!({"messages":[{"role":"system","content":[
                    {"type":"tool_removal","tool":{"type":"tool_reference","name":"get_weather"}}
                ]}]})
            )
            .artifacts
        );

        assert!(
            detect(
                Protocol::Gemini,
                &json!({"contents":[{"role":"model","parts":[
                    {"executableCode":{"language":"PYTHON","code":"1+1"}},
                    {"codeExecutionResult":{"outcome":"OUTCOME_OK","output":"2"}}
                ]}]})
            )
            .artifacts
        );
        assert!(
            !detect(
                Protocol::Gemini,
                &json!({"contents":[{"role":"model","parts":[
                    {"functionCall":{"name":"f","args":{}}}
                ]}]})
            )
            .artifacts
        );
    }
}

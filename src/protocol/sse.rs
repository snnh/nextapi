//! SSE 行解析与编码工具（协议无关）。
//!
//! SSE 透传/转换不是纯字节 pipe：网关按行解析 data 载荷，改写后重新编码。
//! 单行解析失败时该行原样放行，不中断流（由上层决定，解析器只负责切帧）。

/// SSE 帧解析器：增量喂入字节，产出完整的 data 载荷（可能一条事件多行 data，已按 SSE 规范拼接）。
#[derive(Debug, Default)]
pub struct SseParser {
    buf: Vec<u8>,
    /// 当前事件累积的 data 行
    data_lines: Vec<String>,
    /// 当前事件自开始以来的 data 总字节数（防止多行 data 无界累积）
    data_bytes: usize,
    /// 当前行超过上限后进入丢弃模式，直到遇到下一个换行
    skipping_line: bool,
    /// 当前事件已超限，丢弃到下一个空行（事件结束）
    skipping_event: bool,
}

/// 单行缓冲上限：异常/恶意上游持续输出无换行字节时避免内存无界增长。
const MAX_LINE_BYTES: usize = 1024 * 1024;
/// 单个 SSE 事件的 data 总字节上限。
const MAX_EVENT_BYTES: usize = 8 * 1024 * 1024;

impl SseParser {
    pub fn new() -> Self {
        Self::default()
    }

    fn push_data(&mut self, line: String) {
        if self.skipping_event {
            return;
        }
        let add = line.len().saturating_add(1);
        if self.data_bytes.saturating_add(add) > MAX_EVENT_BYTES {
            tracing::debug!("SSE 事件数据超过上限，丢弃当前事件");
            self.data_lines.clear();
            self.data_bytes = 0;
            self.skipping_event = true;
            return;
        }
        self.data_lines.push(line);
        self.data_bytes += add;
    }

    /// 喂入字节块，返回本次解析出的完整事件 data 载荷列表。
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<String> {
        let mut out = Vec::new();
        if self.skipping_line {
            if let Some(pos) = bytes.iter().position(|&b| b == b'\n') {
                self.skipping_line = false;
                let rest = &bytes[pos + 1..];
                if !rest.is_empty() {
                    let mut tail = self.feed(rest);
                    out.append(&mut tail);
                }
            }
            return out;
        }
        self.buf.extend_from_slice(bytes);
        if self.buf.len() > MAX_LINE_BYTES && !self.buf.contains(&b'\n') {
            // 超长单行：丢弃并跳过到下一个换行，防止缓冲无限增长；
            // 同时丢弃当前半截事件，避免剩余 data 行与截断行拼接成畸形事件。
            self.buf.clear();
            self.skipping_line = true;
            self.data_lines.clear();
            self.data_bytes = 0;
            self.skipping_event = true;
            return out;
        }
        // 游标推进：逐行处理但只在末尾一次性 drain（旧实现每行 drain 一次，
        // 剩余缓冲被反复 memmove，大 chunk 下退化为 O(n²)）
        let mut cursor = 0usize;
        while let Some(rel) = self.buf[cursor..].iter().position(|&b| b == b'\n') {
            let start = cursor;
            let end = cursor + rel + 1;
            cursor = end;
            let mut event_end = false;
            let mut payload: Option<String> = None;
            {
                let line = String::from_utf8_lossy(&self.buf[start..end]);
                let line = line.trim_end_matches(['\n', '\r']);
                if line.is_empty() {
                    event_end = true;
                } else if let Some(rest) = line.strip_prefix("data:") {
                    // data: 后允许一个前导空格；SSE 规范要求保留空 data 行。
                    payload = Some(rest.strip_prefix(' ').unwrap_or(rest).to_string());
                } else if line == "data" {
                    // 无冒号的 data 字段等价于空值（SSE 规范字段解析）。
                    payload = Some(String::new());
                }
                // 其他行（event:/id:/retry:/注释）忽略：转换以 data 载荷为准
            }
            if event_end {
                // 空行 = 事件结束
                if self.skipping_event {
                    self.data_lines.clear();
                    self.data_bytes = 0;
                    self.skipping_event = false;
                } else if !self.data_lines.is_empty() {
                    out.push(self.data_lines.join("\n"));
                    self.data_lines.clear();
                    self.data_bytes = 0;
                }
            } else if let Some(p) = payload {
                self.push_data(p);
            }
        }
        if cursor > 0 {
            self.buf.drain(..cursor);
        }
        out
    }

    /// 流结束时冲刷残余（无换行结尾的 data）。
    /// 即使最后一行不是 data，也必须清空缓冲，避免跨请求复用解析器时污染下一事件。
    pub fn finish(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.buf.is_empty() {
            let line = String::from_utf8_lossy(&self.buf)
                .trim_end_matches(['\n', '\r'])
                .to_string();
            self.buf.clear();
            if !self.skipping_event {
                if let Some(rest) = line.strip_prefix("data:") {
                    self.push_data(rest.strip_prefix(' ').unwrap_or(rest).to_string());
                } else if line == "data" {
                    self.push_data(String::new());
                }
            }
        }
        if !self.skipping_event && !self.data_lines.is_empty() {
            out.push(self.data_lines.join("\n"));
        }
        self.data_lines.clear();
        self.data_bytes = 0;
        self.skipping_event = false;
        out
    }
}

/// 编码单条 SSE 事件（data 载荷 + 空行）。
///
/// 多行 data（解析器按 SSE 规范以 `\n` 拼接）逐行各补 `data: ` 前缀：
/// 直接 `format!("data: {data}\n\n")` 会让第二行起丢失前缀，产出畸形帧
/// （仅出现于「解析失败原样放行」路径——JSON 载荷字符串内不含裸换行）。
pub fn encode_event(data: &str) -> String {
    let mut out = String::with_capacity(data.len() + 8);
    for line in data.split('\n') {
        out.push_str("data: ");
        out.push_str(line);
        out.push('\n');
    }
    out.push('\n');
    out
}

/// 编码单条 SSE 事件，并按 data 的 JSON `type` 补 `event:` 行。
///
/// 背景：Anthropic Messages / OpenAI Responses 流式规范以 `event:` 行分派事件，
/// 而事件名与其 data JSON 的 `type` 字段一致（如 `message_start` / `response.created`）；
/// OpenAI Chat / Gemini 的 data 无 `type`，按其规范不应输出 `event:` 行。
/// 透传重编码与转换出站统一走本函数：有 type 补事件名，无 type 退化为纯 data。
pub fn encode_typed_event(data: &str) -> String {
    // 只反序列化顶层 type 字段：比对整条 JSON 解析成 Value 更省分配。
    #[derive(serde::Deserialize)]
    struct TypeProbe {
        #[serde(default, rename = "type")]
        event_type: Option<String>,
    }
    let event: Option<String> = if data.trim_start().starts_with('{') {
        serde_json::from_str::<TypeProbe>(data)
            .ok()
            .and_then(|p| p.event_type)
            .filter(|t| !t.is_empty())
    } else {
        None
    };
    encode_typed_event_with_type(data, event.as_deref())
}

/// 已知事件类型时直接编码：省掉为取 `type` 而对同一 JSON 的二次解析
/// （流式热路径上每个事件帧都走这条，见 `rewrite_sse_payload` 与转换器）。
pub fn encode_typed_event_with_type(data: &str, event: Option<&str>) -> String {
    match event.filter(|t| !t.is_empty()) {
        Some(name) => format!("event: {name}\n{}", encode_event(data)),
        None => encode_event(data),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_split_across_feeds() {
        let mut p = SseParser::new();
        assert!(p.feed(b"data: {\"a\":").is_empty());
        let out = p.feed(b"1}\n\ndata: {\"b\":2}\n\n");
        assert_eq!(out, vec!["{\"a\":1}", "{\"b\":2}"]);
    }

    #[test]
    fn parses_crlf_and_single_byte_chunks() {
        let mut p = SseParser::new();
        let input = b"data: {\"ok\":true}\r\n\r\n";
        let mut out = Vec::new();
        for byte in input {
            out.extend(p.feed(&[*byte]));
        }
        assert_eq!(out, vec!["{\"ok\":true}"]);
    }

    #[test]
    fn multiline_data_joined() {
        let mut p = SseParser::new();
        let out = p.feed(b"data: line1\ndata: line2\n\n");
        assert_eq!(out, vec!["line1\nline2"]);
    }

    #[test]
    fn ignores_event_and_comment_lines() {
        let mut p = SseParser::new();
        let out = p.feed(b": ping\nevent: message\ndata: x\n\n");
        assert_eq!(out, vec!["x"]);
    }

    #[test]
    fn finish_flushes_trailing() {
        let mut p = SseParser::new();
        p.feed(b"data: tail");
        assert_eq!(p.finish(), vec!["tail"]);
    }

    #[test]
    fn typed_encode_adds_event_line_for_json_type() {
        // Anthropic/Responses 出站：data 带顶层 type → 输出 event: <type> 行
        assert_eq!(
            encode_typed_event(r#"{"type":"message_start","message":{}}"#),
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{}}\n\n"
        );
        assert_eq!(
            encode_typed_event(r#"{"type":"response.completed","response":{}}"#),
            "event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{}}\n\n"
        );
        // OpenAI Chat / Gemini：无 type → 纯 data
        assert_eq!(
            encode_typed_event(r#"{"choices":[{"delta":{"content":"hi"}}]}"#),
            "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\n"
        );
        // 非 JSON（[DONE]、纯文本）→ 纯 data
        assert_eq!(encode_typed_event("[DONE]"), "data: [DONE]\n\n");
        // type 非字符串/为空 → 不输出 event 行
        assert_eq!(
            encode_typed_event(r#"{"type":123}"#),
            "data: {\"type\":123}\n\n"
        );
    }

    #[test]
    fn multiline_data_reencoded_with_prefix_per_line() {
        // 多行 data（解析器以 \n 拼接）重编码必须每行补 data: 前缀，
        // 且能被解析器还原为同一载荷（round-trip）。
        let joined = "line1\nline2";
        let encoded = encode_event(joined);
        assert_eq!(encoded, "data: line1\ndata: line2\n\n");
        let mut p = SseParser::new();
        assert_eq!(p.feed(encoded.as_bytes()), vec![joined]);
        // typed 版本同样逐行前缀，event 行在前
        let encoded_typed = encode_typed_event(joined);
        assert_eq!(encoded_typed, "data: line1\ndata: line2\n\n");
    }
}

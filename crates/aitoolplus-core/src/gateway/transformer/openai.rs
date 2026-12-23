use serde_json::{json, Map, Value};

/// Convert an OpenAI Responses request (from Codex) into a standard OpenAI Chat Completions request.
pub fn responses_to_chat_request(responses_body: &Value) -> Result<Value, String> {
    let mut chat = Map::new();

    // Model
    if let Some(model) = responses_body.get("model").and_then(Value::as_str) {
        chat.insert("model".to_string(), Value::String(model.to_string()));
    } else {
        return Err("Missing model in Responses request".to_string());
    }

    // Stream
    if let Some(stream) = responses_body.get("stream").and_then(Value::as_bool) {
        chat.insert("stream".to_string(), Value::Bool(stream));
        if stream {
            chat.insert(
                "stream_options".to_string(),
                json!({ "include_usage": true }),
            );
        }
    }

    // Temperature
    if let Some(temp) = responses_body.get("temperature").and_then(Value::as_f64) {
        chat.insert("temperature".to_string(), json!(temp));
    }

    // Reasoning effort mapping
    if let Some(reasoning) = responses_body.get("reasoning") {
        if let Some(effort) = reasoning.get("effort").and_then(Value::as_str) {
            chat.insert("reasoning_effort".to_string(), Value::String(effort.to_string()));
        }
    }

    let mut messages: Vec<Value> = Vec::new();

    // Responses uses `input` array containing items
    if let Some(input_items) = responses_body.get("input").and_then(Value::as_array) {
        for item in input_items {
            let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
            match item_type {
                "message" => {
                    let role = item.get("role").and_then(Value::as_str).unwrap_or("user");
                    let mut text_buf = String::new();

                    if let Some(content_arr) = item.get("content").and_then(Value::as_array) {
                        for c in content_arr {
                            let c_type = c.get("type").and_then(Value::as_str).unwrap_or("");
                            if (c_type == "input_text" || c_type == "text")
                                && let Some(t) = c.get("text").and_then(Value::as_str)
                            {
                                text_buf.push_str(t);
                            }
                        }
                    } else if let Some(t) = item.get("content").and_then(Value::as_str) {
                        text_buf.push_str(t);
                    }

                    messages.push(json!({
                        "role": role,
                        "content": text_buf
                    }));
                }
                "function_call" => {
                    let call_id = item.get("call_id").and_then(Value::as_str).unwrap_or("");
                    let name = item.get("name").and_then(Value::as_str).unwrap_or("");
                    let arguments = item.get("arguments").and_then(Value::as_str).unwrap_or("{}");

                    messages.push(json!({
                        "role": "assistant",
                        "tool_calls": [{
                            "id": call_id,
                            "type": "function",
                            "function": {
                                "name": name,
                                "arguments": arguments
                            }
                        }]
                    }));
                }
                "function_call_output" => {
                    let call_id = item.get("call_id").and_then(Value::as_str).unwrap_or("");
                    let output = item.get("output").and_then(Value::as_str).unwrap_or("");

                    messages.push(json!({
                        "role": "tool",
                        "tool_call_id": call_id,
                        "content": output
                    }));
                }
                _ => {}
            }
        }
    }

    chat.insert("messages".to_string(), Value::Array(messages));

    // Tools
    if let Some(tools) = responses_body.get("tools").and_then(Value::as_array) {
        let mut chat_tools = Vec::new();
        for tool in tools {
            let tool_type = tool.get("type").and_then(Value::as_str).unwrap_or("");
            if tool_type == "function" {
                let name = tool.get("name").and_then(Value::as_str).unwrap_or("");
                let desc = tool.get("description").and_then(Value::as_str);
                let params = tool.get("parameters").unwrap_or(&Value::Null);

                let mut func_obj = json!({
                    "name": name,
                    "parameters": params
                });
                if let Some(d) = desc {
                    func_obj["description"] = Value::String(d.to_string());
                }

                chat_tools.push(json!({
                    "type": "function",
                    "function": func_obj
                }));
            }
        }
        if !chat_tools.is_empty() {
            chat.insert("tools".to_string(), Value::Array(chat_tools));
        }
    }

    Ok(Value::Object(chat))
}

/// Convert a Chat Completions JSON response into an OpenAI Responses JSON response for Codex.
pub fn chat_response_to_responses(chat_json: &Value) -> Value {
    let id = chat_json.get("id").and_then(Value::as_str).unwrap_or("resp_gw_translated");
    let model = chat_json.get("model").and_then(Value::as_str).unwrap_or("gpt-5");

    let choice = chat_json
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first());

    let mut output_items = Vec::new();
    let mut status = "completed";

    if let Some(choice) = choice {
        let message = choice.get("message");
        if let Some(message) = message {
            // Text content
            if let Some(text) = message.get("content").and_then(Value::as_str) {
                if !text.is_empty() {
                    output_items.push(json!({
                        "type": "message",
                        "id": format!("msg_{id}"),
                        "role": "assistant",
                        "content": [{
                            "type": "text",
                            "text": text
                        }]
                    }));
                }
            }

            // Tool calls
            if let Some(tool_calls) = message.get("tool_calls").and_then(Value::as_array) {
                for tc in tool_calls {
                    let tc_id = tc.get("id").and_then(Value::as_str).unwrap_or("");
                    let func = tc.get("function");
                    let name = func.and_then(|f| f.get("name")).and_then(Value::as_str).unwrap_or("");
                    let args = func.and_then(|f| f.get("arguments")).and_then(Value::as_str).unwrap_or("{}");

                    output_items.push(json!({
                        "type": "function_call",
                        "id": format!("fc_{tc_id}"),
                        "call_id": tc_id,
                        "name": name,
                        "arguments": args
                    }));
                }
            }
        }

        if let Some(finish) = choice.get("finish_reason").and_then(Value::as_str) {
            match finish {
                "stop" | "tool_calls" => status = "completed",
                "length" => status = "incomplete",
                _ => status = "completed",
            }
        }
    }

    let input_tokens = chat_json
        .get("usage")
        .and_then(|u| u.get("prompt_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let output_tokens = chat_json
        .get("usage")
        .and_then(|u| u.get("completion_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);

    json!({
        "id": id,
        "object": "response",
        "created_at": chrono::Utc::now().timestamp(),
        "status": status,
        "model": model,
        "output": output_items,
        "usage": {
            "input_tokens": input_tokens,
            "output_tokens": output_tokens,
            "total_tokens": input_tokens + output_tokens
        }
    })
}

/// State for translating OpenAI Chat Completions SSE chunks into OpenAI Responses SSE events.
#[derive(Debug, Default)]
pub struct ResponsesSseState {
    pub response_id: String,
    pub model: String,
    pub created_sent: bool,
    pub finished: bool,
    pub accumulated_text: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Accumulated tool calls as `(call_id, name, arguments)`.
    pub tool_calls: Vec<(String, String, String)>,
}

/// Convert an incoming OpenAI Chat Completions SSE line into OpenAI Responses SSE events.
pub fn transform_chat_chunk_to_responses_sse(
    line: &str,
    state: &mut ResponsesSseState,
) -> Vec<String> {
    let mut events = Vec::new();
    let trimmed = line.trim();
    if !trimmed.starts_with("data:") {
        return events;
    }
    let data_str = trimmed["data:".len()..].trim();

    let emit_completed = |state: &mut ResponsesSseState, status: &str, events: &mut Vec<String>| {
        if state.finished {
            return;
        }
        let mut output_items = Vec::new();
        if !state.accumulated_text.is_empty() {
            let id = if state.response_id.is_empty() {
                "resp_gw_stream".to_string()
            } else {
                state.response_id.clone()
            };
            output_items.push(json!({
                "type": "message",
                "id": format!("msg_{id}"),
                "role": "assistant",
                "content": [{ "type": "output_text", "text": state.accumulated_text }]
            }));
        }
        for (call_id, name, args) in &state.tool_calls {
            output_items.push(json!({
                "type": "function_call",
                "id": format!("fc_{call_id}"),
                "call_id": call_id,
                "name": name,
                "arguments": args
            }));
        }
        let payload = json!({
            "type": "response.completed",
            "response": {
                "id": if state.response_id.is_empty() { "resp_gw_stream" } else { state.response_id.as_str() },
                "object": "response",
                "status": status,
                "model": if state.model.is_empty() { "gpt-5" } else { state.model.as_str() },
                "output": output_items,
                "usage": {
                    "input_tokens": state.input_tokens,
                    "output_tokens": state.output_tokens,
                    "total_tokens": state.input_tokens + state.output_tokens
                }
            }
        });
        events.push(format!("event: response.completed\ndata: {payload}\n\n"));
        state.finished = true;
    };

    if data_str == "[DONE]" {
        emit_completed(state, "completed", &mut events);
        return events;
    }

    let Ok(chunk_json) = serde_json::from_str::<Value>(data_str) else {
        return events;
    };

    if state.response_id.is_empty()
        && let Some(id) = chunk_json.get("id").and_then(Value::as_str)
    {
        state.response_id = id.to_string();
    }
    if state.model.is_empty()
        && let Some(m) = chunk_json.get("model").and_then(Value::as_str)
    {
        state.model = m.to_string();
    }

    // Always capture usage (OpenAI sends a final usage-only chunk with empty `choices`).
    if let Some(usage) = chunk_json.get("usage") {
        if let Some(in_tok) = usage
            .get("prompt_tokens")
            .or_else(|| usage.get("input_tokens"))
            .and_then(Value::as_u64)
        {
            state.input_tokens = in_tok;
        }
        if let Some(out_tok) = usage
            .get("completion_tokens")
            .or_else(|| usage.get("output_tokens"))
            .and_then(Value::as_u64)
        {
            state.output_tokens = out_tok;
        }
    }

    let Some(choice) = chunk_json
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
    else {
        return events;
    };

    if !state.created_sent {
        let created = json!({
            "type": "response.created",
            "response": {
                "id": if state.response_id.is_empty() { "resp_gw_stream" } else { state.response_id.as_str() },
                "object": "response",
                "status": "in_progress",
                "model": if state.model.is_empty() { "gpt-5" } else { state.model.as_str() },
                "output": []
            }
        });
        events.push(format!("event: response.created\ndata: {created}\n\n"));
        state.created_sent = true;
    }

    if let Some(delta) = choice.get("delta") {
        if let Some(text) = delta.get("content").and_then(Value::as_str)
            && !text.is_empty()
        {
            state.accumulated_text.push_str(text);
            let payload = json!({
                "type": "response.output_text.delta",
                "delta": text
            });
            events.push(format!("event: response.output_text.delta\ndata: {payload}\n\n"));
        }

        if let Some(tool_calls) = delta.get("tool_calls").and_then(Value::as_array) {
            for tc in tool_calls {
                let idx = tc
                    .get("index")
                    .and_then(Value::as_u64)
                    .map(|i| i as usize)
                    .unwrap_or_else(|| state.tool_calls.len().saturating_sub(1));
                while state.tool_calls.len() <= idx {
                    state.tool_calls.push((String::new(), String::new(), String::new()));
                }
                if let Some(id) = tc.get("id").and_then(Value::as_str)
                    && !id.is_empty()
                {
                    state.tool_calls[idx].0 = id.to_string();
                }
                if let Some(func) = tc.get("function") {
                    if let Some(name) = func.get("name").and_then(Value::as_str)
                        && !name.is_empty()
                    {
                        state.tool_calls[idx].1 = name.to_string();
                    }
                    if let Some(args) = func.get("arguments").and_then(Value::as_str)
                        && !args.is_empty()
                    {
                        state.tool_calls[idx].2.push_str(args);
                        let call_id = state.tool_calls[idx].0.clone();
                        let name = state.tool_calls[idx].1.clone();
                        let payload = json!({
                            "type": "response.function_call_arguments.delta",
                            "item_id": format!("fc_{call_id}"),
                            "call_id": call_id,
                            "name": name,
                            "delta": args
                        });
                        events.push(format!(
                            "event: response.function_call_arguments.delta\ndata: {payload}\n\n"
                        ));
                    }
                }
            }
        }
    }

    if let Some(finish) = choice.get("finish_reason").and_then(Value::as_str) {
        let status = match finish {
            "length" => "incomplete",
            _ => "completed",
        };
        emit_completed(state, status, &mut events);
    }

    events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_responses_to_chat_request_conversion() {
        let responses_req = json!({
            "model": "gpt-5-codex",
            "input": [
                {
                    "type": "message",
                    "role": "user",
                    "content": [{ "type": "input_text", "text": "Fix this bug" }]
                }
            ],
            "reasoning": { "effort": "high" },
            "stream": true
        });

        let chat_req = responses_to_chat_request(&responses_req).unwrap();
        assert_eq!(chat_req["model"], "gpt-5-codex");
        assert_eq!(chat_req["stream"], true);
        assert_eq!(chat_req["reasoning_effort"], "high");
        let msgs = chat_req["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0]["role"], "user");
        assert_eq!(msgs[0]["content"], "Fix this bug");
        assert_eq!(chat_req["stream_options"]["include_usage"], true);
    }

    #[test]
    fn test_transform_chat_chunk_to_responses_sse() {
        let mut state = ResponsesSseState::default();
        let mut out = String::new();
        out.push_str(&transform_chat_chunk_to_responses_sse(
            r#"data: {"id":"chatcmpl-1","model":"gpt-5","choices":[{"delta":{"content":"Hello "},"finish_reason":null}]}"#,
            &mut state,
        ).join(""));
        out.push_str(&transform_chat_chunk_to_responses_sse(
            r#"data: {"id":"chatcmpl-1","model":"gpt-5","choices":[{"delta":{"content":"world"},"finish_reason":null}]}"#,
            &mut state,
        ).join(""));
        out.push_str(&transform_chat_chunk_to_responses_sse(
            r#"data: {"id":"chatcmpl-1","model":"gpt-5","choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"ls","arguments":"{\"a\":"}}]},"finish_reason":null}]}"#,
            &mut state,
        ).join(""));
        out.push_str(&transform_chat_chunk_to_responses_sse(
            r#"data: {"choices":[],"usage":{"prompt_tokens":15,"completion_tokens":7}}"#,
            &mut state,
        ).join(""));
        out.push_str(&transform_chat_chunk_to_responses_sse(
            r#"data: {"choices":[{"delta":{},"finish_reason":"stop"}]}"#,
            &mut state,
        ).join(""));
        out.push_str(&transform_chat_chunk_to_responses_sse("data: [DONE]", &mut state).join(""));

        assert_eq!(out.matches("event: response.created").count(), 1);
        assert_eq!(out.matches("event: response.completed").count(), 1);
        assert!(out.contains("event: response.output_text.delta"));
        assert!(out.contains("event: response.function_call_arguments.delta"));
        assert!(out.contains("\"input_tokens\":15"));
        assert!(out.contains("\"output_tokens\":7"));
        assert!(out.contains("\"total_tokens\":22"));
    }
}

//! pi's RPC mode (`BrowserChatAgentProcess`): one JSON command per line on the agent's standard input, responses and
//! session events, one JSON object per line, on its standard output.

use serde_json::{Map, Value};

/// Splits a stream into records at LF only: a JSON string may hold U+2028 and U+2029, which are no boundaries. What
/// follows the last LF stays in `buffer`.
pub fn records(buffer: &mut Vec<u8>) -> Vec<Vec<u8>> {
    let mut records = Vec::new();
    while let Some(newline) = buffer.iter().position(|byte| *byte == b'\n') {
        let mut record: Vec<u8> = buffer.drain(..=newline).collect();
        record.pop();
        if record.last() == Some(&b'\r') {
            record.pop();
        }
        if !record.is_empty() {
            records.push(record);
        }
    }
    records
}

/// A command's line with its ID, ending in LF.
pub fn command_line(mut command: Map<String, Value>, id: &str) -> String {
    command.insert("id".into(), Value::String(id.to_owned()));
    let mut line = serde_json::to_string(&Value::Object(command)).unwrap_or_default();
    line.push('\n');
    line
}

/// What a line of the agent's output is.
#[derive(Clone, Debug, PartialEq)]
pub enum Record {
    /// The answer to the command with the ID: its data, or its error.
    Response { id: String, answer: Result<Map<String, Value>, String> },
    /// A session event, an extension's question, anything else.
    Event(Map<String, Value>),
}

/// A line of the agent's output; `None` for one that is not a JSON object.
pub fn parse(record: &[u8]) -> Option<Record> {
    let Value::Object(object) = serde_json::from_slice::<Value>(record).ok()? else { return None };
    if object.get("type").and_then(Value::as_str) == Some("response")
        && let Some(id) = object.get("id").and_then(Value::as_str)
    {
        let answer = if object.get("success").and_then(Value::as_bool) == Some(false) {
            Err(object.get("error").and_then(Value::as_str).unwrap_or("?").to_owned())
        } else {
            Ok(match object.get("data") {
                Some(Value::Object(data)) => data.clone(),
                _ => Map::new(),
            })
        };
        return Some(Record::Response { id: id.to_owned(), answer });
    }
    Some(Record::Event(object))
}

/// The last line with text of what the agent wrote on standard error, as its reason for stopping.
pub fn last_error_line(errors: &str) -> Option<String> {
    errors.lines().rev().find(|line| !line.trim().is_empty()).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn records_split_at_lf_only() {
        let mut buffer = "{\"a\":\"x\u{2028}y\"}\r\n\n{\"b\":1}\n{\"c\"".as_bytes().to_vec();
        let found = records(&mut buffer);
        assert_eq!(found, vec!["{\"a\":\"x\u{2028}y\"}".as_bytes().to_vec(), b"{\"b\":1}".to_vec()]);
        assert_eq!(buffer, b"{\"c\"");
    }

    #[test]
    fn responses_and_events_part() {
        assert_eq!(
            parse(br#"{"type":"response","id":"openarc-1","success":true,"data":{"x":1}}"#),
            Some(Record::Response { id: "openarc-1".into(), answer: Ok(json!({"x": 1}).as_object().unwrap().clone()) })
        );
        assert_eq!(
            parse(br#"{"type":"response","id":"openarc-2","success":false,"error":"nope"}"#),
            Some(Record::Response { id: "openarc-2".into(), answer: Err("nope".into()) })
        );
        assert!(matches!(parse(br#"{"type":"agent_start"}"#), Some(Record::Event(_))));
        assert_eq!(parse(b"[1]"), None);
        let line = command_line(json!({"type": "prompt"}).as_object().unwrap().clone(), "openarc-3");
        assert_eq!(line, "{\"id\":\"openarc-3\",\"type\":\"prompt\"}\n");
        assert_eq!(last_error_line("a\nboom\n  \n").as_deref(), Some("boom"));
    }
}

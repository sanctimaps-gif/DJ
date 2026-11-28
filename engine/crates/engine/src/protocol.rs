//! JSON-lines IPC contract between the Electron main process and the engine.
//!
//! * Requests (stdin):  `{"id": 7, "cmd": "deck.play", "args": {"deck": 0}}`
//! * Responses (stdout): `{"type":"response","id":7,"ok":true,"result":...}`
//!   or `{"type":"response","id":7,"ok":false,"error":{"code":"...","message":"..."}}`
//! * Events (stdout):   `{"type":"event","event":"status","data":{...}}`
//!
//! The full command list is documented in `docs/ARCHITECTURE.md`.
//! Every argument is validated here (types, ranges, lengths) before reaching
//! the engine.

use serde_json::{json, Value};

pub const PROTOCOL_VERSION: u32 = 1;
pub const MAX_LINE_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Request {
    pub id: u64,
    pub cmd: String,
    pub args: Value,
}

#[derive(Debug, Clone)]
pub struct ProtoError {
    pub code: &'static str,
    pub message: String,
}

impl ProtoError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
    pub fn bad(message: impl Into<String>) -> Self {
        Self::new("bad_request", message)
    }
}

impl From<anyhow::Error> for ProtoError {
    fn from(e: anyhow::Error) -> Self {
        Self::new("error", e.to_string())
    }
}

pub type PResult<T> = Result<T, ProtoError>;

pub fn parse_request(line: &str) -> PResult<Request> {
    if line.len() > MAX_LINE_BYTES {
        return Err(ProtoError::bad("request too large"));
    }
    let v: Value = serde_json::from_str(line).map_err(|e| ProtoError::bad(format!("invalid JSON: {e}")))?;
    let id = v.get("id").and_then(|x| x.as_u64()).ok_or_else(|| ProtoError::bad("missing numeric id"))?;
    let cmd = v.get("cmd").and_then(|x| x.as_str()).ok_or_else(|| ProtoError::bad("missing cmd"))?;
    if cmd.len() > 64 || !cmd.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_') {
        return Err(ProtoError::bad("invalid cmd"));
    }
    let args = v.get("args").cloned().unwrap_or(Value::Object(Default::default()));
    if !args.is_object() {
        return Err(ProtoError::bad("args must be an object"));
    }
    Ok(Request { id, cmd: cmd.to_string(), args })
}

pub fn response_ok(id: u64, result: Value) -> String {
    json!({"type": "response", "id": id, "ok": true, "result": result}).to_string()
}

pub fn response_err(id: u64, e: &ProtoError) -> String {
    json!({"type": "response", "id": id, "ok": false, "error": {"code": e.code, "message": e.message}}).to_string()
}

pub fn event(name: &str, data: Value) -> String {
    json!({"type": "event", "event": name, "data": data}).to_string()
}

/// Typed accessors with validation.
pub trait Args {
    fn deck(&self) -> PResult<usize>;
    fn num(&self, k: &str) -> PResult<f64>;
    fn num_in(&self, k: &str, lo: f64, hi: f64) -> PResult<f64>;
    fn opt_num(&self, k: &str) -> PResult<Option<f64>>;
    fn boolean(&self, k: &str) -> PResult<bool>;
    fn opt_bool(&self, k: &str) -> PResult<Option<bool>>;
    fn int(&self, k: &str) -> PResult<i64>;
    fn opt_int(&self, k: &str) -> PResult<Option<i64>>;
    fn string(&self, k: &str, max: usize) -> PResult<String>;
    fn opt_string(&self, k: &str, max: usize) -> PResult<Option<String>>;
    fn ids(&self, k: &str) -> PResult<Vec<i64>>;
    fn strings(&self, k: &str, max_items: usize, max_len: usize) -> PResult<Vec<String>>;
}

impl Args for Value {
    fn deck(&self) -> PResult<usize> {
        let d = self.get("deck").and_then(|v| v.as_u64()).ok_or_else(|| ProtoError::bad("deck required"))?;
        if d as usize >= crate::rt::NUM_DECKS {
            return Err(ProtoError::bad("deck out of range"));
        }
        Ok(d as usize)
    }
    fn num(&self, k: &str) -> PResult<f64> {
        self.opt_num(k)?.ok_or_else(|| ProtoError::bad(format!("{k} required")))
    }
    fn num_in(&self, k: &str, lo: f64, hi: f64) -> PResult<f64> {
        let v = self.num(k)?;
        if v < lo || v > hi {
            return Err(ProtoError::bad(format!("{k} out of range [{lo}, {hi}]")));
        }
        Ok(v)
    }
    fn opt_num(&self, k: &str) -> PResult<Option<f64>> {
        match self.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => {
                let f = v.as_f64().ok_or_else(|| ProtoError::bad(format!("{k} must be a number")))?;
                if !f.is_finite() {
                    return Err(ProtoError::bad(format!("{k} must be finite")));
                }
                Ok(Some(f))
            }
        }
    }
    fn boolean(&self, k: &str) -> PResult<bool> {
        self.opt_bool(k)?.ok_or_else(|| ProtoError::bad(format!("{k} required")))
    }
    fn opt_bool(&self, k: &str) -> PResult<Option<bool>> {
        match self.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => v.as_bool().map(Some).ok_or_else(|| ProtoError::bad(format!("{k} must be a boolean"))),
        }
    }
    fn int(&self, k: &str) -> PResult<i64> {
        self.opt_int(k)?.ok_or_else(|| ProtoError::bad(format!("{k} required")))
    }
    fn opt_int(&self, k: &str) -> PResult<Option<i64>> {
        match self.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(v) => v.as_i64().map(Some).ok_or_else(|| ProtoError::bad(format!("{k} must be an integer"))),
        }
    }
    fn string(&self, k: &str, max: usize) -> PResult<String> {
        self.opt_string(k, max)?.ok_or_else(|| ProtoError::bad(format!("{k} required")))
    }
    fn opt_string(&self, k: &str, max: usize) -> PResult<Option<String>> {
        match self.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => {
                if s.len() > max || s.contains('\0') {
                    return Err(ProtoError::bad(format!("{k} too long / invalid")));
                }
                Ok(Some(s.clone()))
            }
            _ => Err(ProtoError::bad(format!("{k} must be a string"))),
        }
    }
    fn ids(&self, k: &str) -> PResult<Vec<i64>> {
        let a = self.get(k).and_then(|v| v.as_array()).ok_or_else(|| ProtoError::bad(format!("{k} must be an array")))?;
        if a.len() > 100_000 {
            return Err(ProtoError::bad("too many ids"));
        }
        a.iter().map(|v| v.as_i64().ok_or_else(|| ProtoError::bad("ids must be integers"))).collect()
    }
    fn strings(&self, k: &str, max_items: usize, max_len: usize) -> PResult<Vec<String>> {
        let a = self.get(k).and_then(|v| v.as_array()).ok_or_else(|| ProtoError::bad(format!("{k} must be an array")))?;
        if a.len() > max_items {
            return Err(ProtoError::bad("too many items"));
        }
        a.iter()
            .map(|v| match v.as_str() {
                Some(s) if s.len() <= max_len && !s.contains('\0') => Ok(s.to_string()),
                _ => Err(ProtoError::bad("invalid string item")),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_validates() {
        let r = parse_request(r#"{"id":3,"cmd":"deck.play","args":{"deck":1}}"#).unwrap();
        assert_eq!(r.id, 3);
        assert_eq!(r.args.deck().unwrap(), 1);
        assert!(parse_request(r#"{"cmd":"x"}"#).is_err());
        assert!(parse_request(r#"{"id":1,"cmd":"rm -rf"}"#).is_err());
        assert!(parse_request(r#"{"id":1,"cmd":"a","args":[1]}"#).is_err());
        let a = json!({"deck": 5, "x": "NaN", "p": 0.5, "s": "abc"});
        assert!(a.deck().is_err());
        assert!(a.num("x").is_err());
        assert!(a.num_in("p", 0.0, 0.4).is_err());
        assert!(a.string("s", 2).is_err());
    }
}

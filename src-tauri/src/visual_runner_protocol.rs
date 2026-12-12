//! Shared strict text-session protocol. No process launch or approval.
use crate::{model::*, visual_host, visual_index, worker_protocol};
use serde_json::{json, Value};
pub(crate) const EXECUTION: &str =
    "c4264f8a67f65f4d3a45857647f33be521818143a19b7fbcd0fa202cb6aef1d6";
pub(crate) fn parse(bytes: &[u8], generation: i64, texts: &[&str]) -> Result<Vec<Value>> {
    if bytes.len() > worker_protocol::MAX_OUTPUT || !bytes.ends_with(b"\n") {
        return Err(err("VISUAL_PROTOCOL", "输出边界无效"));
    }
    let mut lines = bytes[..bytes.len() - 1].split(|b| *b == b'\n');
    let ready: Value = serde_json::from_slice(
        lines
            .next()
            .ok_or_else(|| err("VISUAL_PROTOCOL", "缺少就绪"))?,
    )
    .map_err(|e| err("VISUAL_PROTOCOL", e))?;
    if ready
        != json!({"protocol":1,"ready":true,"generation":generation,"spaceId":visual_host::SPACE,"executionId":EXECUTION})
    {
        return Err(err("VISUAL_PROTOCOL", "就绪身份不符"));
    }
    let mut values = vec![];
    for i in 0..texts.len() {
        let line = lines
            .next()
            .ok_or_else(|| err("VISUAL_PROTOCOL", "缺少响应"))?;
        if line.len() > 65536 {
            return Err(err("VISUAL_PROTOCOL", "响应过长"));
        }
        let v: Value = serde_json::from_slice(line).map_err(|e| err("VISUAL_PROTOCOL", e))?;
        let expected = [
            "protocol",
            "id",
            "generation",
            "ok",
            "spaceId",
            "vector",
            "truncated",
            "executionId",
        ];
        if v.as_object().map(|o| o.len()) != Some(expected.len())
            || expected.iter().any(|k| v.get(*k).is_none())
            || v["protocol"] != 1
            || v["generation"] != generation
            || v["id"] != i.to_string()
            || v["ok"] != true
            || v["executionId"] != EXECUTION
            || !v["truncated"].is_boolean()
        {
            return Err(err("VISUAL_PROTOCOL", "响应身份不符"));
        }
        visual_index::vector(&v)?;
        values.push(v);
    }
    if lines.next().is_some() {
        return Err(err("VISUAL_PROTOCOL", "额外响应"));
    }
    Ok(values)
}

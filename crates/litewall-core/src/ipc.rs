use crate::config::MESSAGE_LIMIT;
use crate::json::Json;

/// Every reply must fit the pipe's message size. A larger reply is replaced by
/// a compact error document that reports the real size.
pub fn bounded_reply(response: Json) -> Json {
    if response.dump().len() <= MESSAGE_LIMIT {
        return response;
    }
    let actual = response.dump().len();
    let mut bounded = Json::object();
    bounded
        .set("ok", false)
        .set(
            "error",
            "response exceeds the IPC message limit; use the runtime diagnostics export",
        )
        .set("truncated", true)
        .set("response_bytes", actual as f64)
        .set("limit", MESSAGE_LIMIT as f64);
    for key in ["command", "state", "version"] {
        if let Some(value) = response.get(key).and_then(Json::as_str) {
            bounded.set(key, value.to_string());
        }
    }
    if bounded.dump().len() > MESSAGE_LIMIT {
        let mut minimal = Json::object();
        minimal.set("ok", false).set("error", "response too large");
        return minimal;
    }
    bounded
}

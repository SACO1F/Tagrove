//! The thin process knows the desktop wire format and has no library access.
use serde::{Deserialize, Serialize};
use serde_json::{value::RawValue, Value};

const CREDENTIAL_ENV: &str = "SHIQIAN_MCP_CREDENTIAL";
const PIPE_PREFIX: &str = r"\\.\pipe\Shiqian.Read.";
const MAX_CREDENTIAL_BYTES: usize = 1024;
const MAX_REQUEST_BYTES: usize = 8 * 1024;
const MAX_REQUEST_FRAME: usize = 12 * 1024;
const MAX_REPLY_BYTES: usize = 64 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Credential {
    protocol_version: u32,
    pipe: String,
    token: String,
    project_id: String,
}

fn lower_hex(text: &str, length: usize) -> bool {
    text.len() == length
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Credential {
    pub fn from_env() -> Option<Self> {
        std::env::var(CREDENTIAL_ENV)
            .ok()
            .and_then(|raw| Self::parse(&raw))
    }

    fn parse(raw: &str) -> Option<Self> {
        if raw.len() > MAX_CREDENTIAL_BYTES {
            return None;
        }
        let credential: Self = serde_json::from_str(raw).ok()?;
        let suffix = credential.pipe.strip_prefix(PIPE_PREFIX)?;
        let project = &credential.project_id;
        (credential.protocol_version == 1
            && lower_hex(suffix, 32)
            && lower_hex(&credential.token, 64)
            && !project.is_empty()
            && project.len() <= 128
            && project.trim() == project
            && !project.chars().any(char::is_control))
        .then_some(credential)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    NeedsGrant,
    DesktopUnavailable,
    Busy,
    Timeout,
    ScopeDenied,
    InvalidInput,
    NotFound,
    ResponseLimit,
    ReadFailed,
    ProtocolError,
}

impl Failure {
    pub fn code(self) -> &'static str {
        match self {
            Self::NeedsGrant => "MCP_NEEDS_GRANT",
            Self::DesktopUnavailable => "MCP_DESKTOP_UNAVAILABLE",
            Self::Busy => "MCP_BUSY",
            Self::Timeout => "MCP_TIMEOUT",
            Self::ScopeDenied => "MCP_SCOPE_DENIED",
            Self::InvalidInput => "MCP_INVALID_INPUT",
            Self::NotFound => "MCP_NOT_FOUND",
            Self::ResponseLimit => "MCP_RESPONSE_LIMIT",
            Self::ReadFailed => "MCP_READ_FAILED",
            Self::ProtocolError => "MCP_PROTOCOL_ERROR",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::NeedsGrant => "Open read access in the desktop app and supply a fresh connection credential.",
            Self::DesktopUnavailable => "The desktop or this grant is unavailable. Open the desktop and replace the credential if access was revoked, the library was restored, or the app restarted.",
            Self::Busy => "The desktop is busy. Retry this read shortly.",
            Self::Timeout => "The desktop did not finish the request in time.",
            Self::ScopeDenied => "This project or connection credential is outside the active grant.",
            Self::InvalidInput => "The read parameters exceed the supported limits or are invalid.",
            Self::NotFound => "The requested record is unavailable in this project.",
            Self::ResponseLimit => "The result exceeds the requested byte budget. Request fewer rows or increase the budget.",
            Self::ReadFailed => "The desktop could not read the record.",
            Self::ProtocolError => "The desktop returned an invalid response.",
        }
    }

    fn from_desktop(code: &str) -> Self {
        match code {
            "MCP_BUSY" => Self::Busy,
            "MCP_SCOPE_DENIED" => Self::ScopeDenied,
            "MCP_INVALID_INPUT" => Self::InvalidInput,
            "MCP_NOT_FOUND" => Self::NotFound,
            "MCP_RESPONSE_LIMIT" => Self::ResponseLimit,
            "MCP_READ_FAILED" => Self::ReadFailed,
            _ => Self::ProtocolError,
        }
    }
}

#[derive(Serialize)]
struct Request<'a, T> {
    tool: &'a str,
    arguments: &'a T,
}

#[derive(Serialize)]
struct Envelope<'a> {
    token: &'a str,
    request: &'a RawValue,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply<'a> {
    ok: bool,
    #[serde(borrow)]
    result: Option<&'a RawValue>,
    error: Option<DesktopError>,
}

#[derive(Deserialize)]
struct DesktopError {
    code: String,
}

fn decode_reply(raw: &[u8], budget: usize) -> Result<Value, Failure> {
    let reply: Reply<'_> = serde_json::from_slice(raw).map_err(|_| Failure::ProtocolError)?;
    match (reply.ok, reply.result, reply.error) {
        (true, Some(value), None) if value.get().len() > budget => Err(Failure::ResponseLimit),
        (true, Some(value), None) => {
            let value: Value =
                serde_json::from_str(value.get()).map_err(|_| Failure::ProtocolError)?;
            if !value.is_object() {
                return Err(Failure::ProtocolError);
            }
            Ok(value)
        }
        (false, None, Some(error)) => Err(Failure::from_desktop(&error.code)),
        _ => Err(Failure::ProtocolError),
    }
}

pub async fn read<T: Serialize>(
    credential: Option<&Credential>,
    tool: &str,
    project_id: &str,
    max_bytes: usize,
    arguments: &T,
) -> Result<Value, Failure> {
    let credential = credential.ok_or(Failure::NeedsGrant)?;
    if credential.project_id != project_id {
        return Err(Failure::ScopeDenied);
    }
    if !(128..=MAX_REPLY_BYTES).contains(&max_bytes) {
        return Err(Failure::InvalidInput);
    }
    let request = serde_json::value::to_raw_value(&Request { tool, arguments })
        .map_err(|_| Failure::InvalidInput)?;
    if request.get().len() > MAX_REQUEST_BYTES {
        return Err(Failure::InvalidInput);
    }
    let envelope = serde_json::to_vec(&Envelope {
        token: &credential.token,
        request: &request,
    })
    .map_err(|_| Failure::InvalidInput)?;
    if envelope.len() > MAX_REQUEST_FRAME {
        return Err(Failure::InvalidInput);
    }
    let reply = exchange(&credential.pipe, &envelope).await?;
    decode_reply(&reply, max_bytes)
}

#[cfg(windows)]
async fn exchange(path: &str, request: &[u8]) -> Result<Vec<u8>, Failure> {
    use std::{io::ErrorKind, time::Duration};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::windows::named_pipe::ClientOptions,
        time::{sleep, timeout, Instant},
    };
    const PIPE_BUSY: i32 = 231;
    const MAX_REPLY_FRAME: u32 = (MAX_REPLY_BYTES + 1024) as u32;

    let deadline = Instant::now() + Duration::from_secs(1);
    let mut pipe = loop {
        match ClientOptions::new().open(path) {
            Ok(pipe) => break pipe,
            Err(error) if error.raw_os_error() == Some(PIPE_BUSY) && Instant::now() < deadline => {
                sleep(Duration::from_millis(20)).await;
            }
            Err(error) if error.raw_os_error() == Some(PIPE_BUSY) => return Err(Failure::Busy),
            Err(error) if error.kind() == ErrorKind::PermissionDenied => {
                return Err(Failure::ScopeDenied)
            }
            Err(_) => return Err(Failure::DesktopUnavailable),
        }
    };
    timeout(Duration::from_secs(5), async {
        let disconnected = |_| Failure::DesktopUnavailable;
        pipe.write_u32_le(request.len() as u32)
            .await
            .map_err(disconnected)?;
        pipe.write_all(request).await.map_err(disconnected)?;
        let length = pipe.read_u32_le().await.map_err(disconnected)?;
        if !(1..=MAX_REPLY_FRAME).contains(&length) {
            return Err(Failure::ProtocolError);
        }
        let mut body = vec![0; length as usize];
        pipe.read_exact(&mut body).await.map_err(disconnected)?;
        let _ = pipe.write_u8(0).await;
        Ok(body)
    })
    .await
    .map_err(|_| Failure::Timeout)?
}

#[cfg(not(windows))]
async fn exchange(_: &str, _: &[u8]) -> Result<Vec<u8>, Failure> {
    Err(Failure::DesktopUnavailable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn credential_accepts_only_the_local_versioned_pipe_shape() {
        let mut input = json!({
            "protocolVersion":1, "pipe":format!("{PIPE_PREFIX}{}", "a".repeat(32)),
            "token":"b".repeat(64), "projectId":"now",
        });
        assert!(Credential::parse(&input.to_string()).is_some());
        input["pipe"] = json!(r"\\other\pipe\Shiqian.Read.demo");
        assert!(Credential::parse(&input.to_string()).is_none());
        input["pipe"] = json!(format!("{PIPE_PREFIX}{}", "a".repeat(32)));
        input["protocolVersion"] = json!(2);
        assert!(Credential::parse(&input.to_string()).is_none());
    }

    #[test]
    fn validates_reply_shape_and_never_uses_desktop_error_messages() {
        assert_eq!(
            decode_reply(br#"{"ok":true,"result":{"item":1}}"#, 32).unwrap(),
            json!({"item":1})
        );
        assert_eq!(
            decode_reply(br#"{"ok":true,"result":{"item":1}}"#, 2),
            Err(Failure::ResponseLimit)
        );
        assert_eq!(
            decode_reply(br#"{"ok":true,"result":[]}"#, 32),
            Err(Failure::ProtocolError)
        );
        assert_eq!(
            decode_reply(
                br#"{"ok":false,"error":{"code":"MCP_BUSY","message":"remote text"}}"#,
                32
            ),
            Err(Failure::Busy)
        );
    }
}

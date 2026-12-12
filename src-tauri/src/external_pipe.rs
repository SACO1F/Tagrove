//! A single, session-only project grant served by the Windows desktop process.
use crate::{
    db::Store,
    external_read::ProjectGrant,
    model::{err, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, value::RawValue, Value};
use std::{
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::NamedPipeServer,
    runtime::Handle,
    task::JoinHandle,
    time::timeout,
};
use windows_sys::Win32::Foundation::{ERROR_NO_DATA, ERROR_PIPE_NOT_CONNECTED};

const MAX_FRAME: u32 = 12 * 1024;
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConnectionInfo {
    protocol_version: u32,
    pipe: String,
    token: String,
    project_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<'a> {
    token: &'a str,
    #[serde(borrow)]
    request: &'a RawValue,
}

struct Session {
    project_id: String,
    cancelled: Arc<AtomicBool>,
    task: JoinHandle<()>,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.task.abort();
    }
}

#[derive(Default)]
pub(crate) struct Control(Mutex<Option<Session>>);

impl Control {
    pub(crate) fn status(&self, project_id: &str) -> Result<Value> {
        let guard = self.0.lock().map_err(|_| unavailable())?;
        let active = guard.as_ref().filter(|session| !session.task.is_finished());
        Ok(json!({
            "supported":true,
            "active":active.is_some_and(|session| session.project_id == project_id),
            "otherActive":active.is_some_and(|session| session.project_id != project_id),
        }))
    }

    pub(crate) fn grant(
        &self,
        store: Arc<Mutex<Store>>,
        library_id: String,
        project_id: String,
    ) -> Result<ConnectionInfo> {
        let mut guard = self.0.lock().map_err(|_| unavailable())?;
        let runtime = Handle::try_current().map_err(|_| unavailable())?;
        let pipe = format!(r"\\.\pipe\Shiqian.Read.{}", uuid::Uuid::new_v4().simple());
        let token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let sid = acl::current_user_sid().map_err(|_| unavailable())?;
        let listener = acl::listen(&pipe, &sid, true).map_err(|_| unavailable())?;
        let cancelled = Arc::new(AtomicBool::new(false));
        let task = runtime.spawn(serve(
            listener,
            pipe.clone(),
            sid,
            store,
            Access {
                token: token.clone(),
                library_id,
                project_id: project_id.clone(),
                cancelled: cancelled.clone(),
            },
        ));
        *guard = Some(Session {
            project_id: project_id.clone(),
            cancelled,
            task,
        });
        Ok(ConnectionInfo {
            protocol_version: 1,
            pipe,
            token,
            project_id,
        })
    }

    pub(crate) fn revoke(&self, project_id: &str) -> Result<()> {
        let mut guard = self.0.lock().map_err(|_| unavailable())?;
        if guard
            .as_ref()
            .is_some_and(|session| session.project_id == project_id)
        {
            guard.take();
        }
        Ok(())
    }

    pub(crate) fn shutdown(&self) {
        if let Ok(mut guard) = self.0.lock() {
            guard.take();
        }
    }
}

struct Access {
    token: String,
    library_id: String,
    project_id: String,
    cancelled: Arc<AtomicBool>,
}

fn unavailable() -> String {
    err("MCP_UNAVAILABLE", "无法启动桌面只读连接")
}

fn failure(code: &str, message: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({"ok":false,"error":{"code":code,"message":message}}))
        .expect("static error JSON")
}

fn token_matches(expected: &str, actual: &str) -> bool {
    actual.len() == expected.len()
        && actual
            .bytes()
            .zip(expected.bytes())
            .fold(0, |diff, (a, b)| diff | (a ^ b))
            == 0
}

async fn serve(
    mut listener: NamedPipeServer,
    path: String,
    sid: String,
    store: Arc<Mutex<Store>>,
    access: Access,
) {
    while !access.cancelled.load(Ordering::SeqCst) {
        let accepted = match listener.connect().await {
            Ok(()) => true,
            Err(error)
                if error.raw_os_error().is_some_and(|code| {
                    matches!(code as u32, ERROR_NO_DATA | ERROR_PIPE_NOT_CONNECTED)
                }) =>
            {
                false
            }
            Err(_) => return,
        };
        // Keep one listener present and give each connection its own I/O buffers.
        let Ok(next) = acl::listen(&path, &sid, false) else {
            return;
        };
        let mut connected = std::mem::replace(&mut listener, next);
        if accepted {
            let _ = timeout(
                EXCHANGE_TIMEOUT,
                exchange(&mut connected, store.clone(), &access),
            )
            .await;
        }
        let _ = connected.disconnect();
    }
}

async fn exchange(
    pipe: &mut NamedPipeServer,
    store: Arc<Mutex<Store>>,
    access: &Access,
) -> io::Result<()> {
    let len = pipe.read_u32_le().await?;
    let reply = if !(1..=MAX_FRAME).contains(&len) {
        failure("MCP_INVALID_INPUT", "连接请求超出字节限制")
    } else {
        let mut raw = vec![0; len as usize];
        pipe.read_exact(&mut raw).await?;
        match serde_json::from_slice::<Envelope<'_>>(&raw) {
            Ok(envelope) if token_matches(&access.token, envelope.token) => {
                let library_id = access.library_id.clone();
                let project_id = access.project_id.clone();
                let request = envelope.request.get().as_bytes().to_vec();
                let cancelled = access.cancelled.clone();
                match tokio::task::spawn_blocking(move || {
                    if cancelled.load(Ordering::SeqCst) {
                        return Err(err("MCP_SCOPE_DENIED", "桌面授权已撤销"));
                    }
                    let store = store
                        .try_lock()
                        .map_err(|_| err("MCP_BUSY", "桌面资料库正忙"))?;
                    store.external_read(
                        &ProjectGrant {
                            library_id: &library_id,
                            project_id: &project_id,
                        },
                        &request,
                    )
                })
                .await
                {
                    Ok(Ok(result)) => {
                        let mut reply = b"{\"ok\":true,\"result\":".to_vec();
                        reply.extend_from_slice(&result);
                        reply.push(b'}');
                        reply
                    }
                    Ok(Err(error)) => {
                        let (code, detail) = error
                            .split_once(": ")
                            .unwrap_or(("MCP_READ_FAILED", "桌面资料库读取失败"));
                        failure(code, detail)
                    }
                    Err(_) => failure("MCP_READ_FAILED", "桌面资料库读取失败"),
                }
            }
            Ok(_) => failure("MCP_SCOPE_DENIED", "连接凭据无效"),
            Err(_) => failure("MCP_INVALID_INPUT", "连接请求格式无效"),
        }
    };
    if access.cancelled.load(Ordering::SeqCst) {
        return Ok(());
    }
    pipe.write_u32_le(reply.len() as u32).await?;
    pipe.write_all(&reply).await?;
    // Wait for client consumption before disconnecting. A client may close
    // after reading the frame or acknowledge with one byte.
    let _ = pipe.read_u8().await;
    Ok(())
}

#[path = "external_pipe_acl.rs"]
mod acl;
#[cfg(test)]
#[path = "external_pipe_tests.rs"]
mod tests;

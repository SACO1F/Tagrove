//! Bounded JSON Lines child protocol. No shell, user Python, URLs or arbitrary commands.
use crate::model::*;
use serde::{Deserialize, Serialize};
#[cfg(test)]
use serde_json::Value;
use std::{
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};
pub const PROTOCOL: u32 = 1;
pub const MAX_OUTPUT: usize = 512 * 1024;
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub protocol: u32,
    pub id: String,
    pub generation: i64,
    pub op: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_png: Option<String>,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Line {
    pub text: String,
    pub score: f64,
    pub points: [[f64; 2]; 4],
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Output {
    pub kind: String,
    pub engine: String,
    pub engine_version: String,
    pub runtime_version: String,
    pub lines: Vec<Line>,
    pub width: u32,
    pub height: u32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    protocol: u32,
    id: String,
    generation: i64,
    ok: bool,
    result: Option<Output>,
    error: Option<String>,
}
pub fn parse(bytes: &[u8], request: &Request) -> Result<Output> {
    if bytes.len() > MAX_OUTPUT || !bytes.ends_with(b"\n") {
        return Err(err("OCR_PROTOCOL", "worker 输出长度或行结束无效"));
    }
    let response: Response = serde_json::from_slice(bytes).map_err(|e| err("OCR_PROTOCOL", e))?;
    if response.protocol != PROTOCOL
        || response.id != request.id
        || response.generation != request.generation
    {
        return Err(err("OCR_PROTOCOL", "worker 响应身份不匹配"));
    }
    if !response.ok {
        return Err(err("OCR_WORKER_FAILED", response.error.unwrap_or_default()));
    }
    if response.error.is_some() {
        return Err(err("OCR_PROTOCOL", "worker 响应状态无效"));
    }
    let out = response
        .result
        .ok_or_else(|| err("OCR_PROTOCOL", "worker 缺少结果"))?;
    if out.engine != "RapidOCR"
        || out.engine_version != "3.10.0"
        || out.runtime_version != "1.31.0"
        || out.width == 0
        || out.height == 0
        || out.width > 1600
        || out.height > 1600
        || out.lines.len() > 2000
        || out.kind
            != if request.op == "probe" {
                "ready"
            } else {
                "recognized"
            }
    {
        return Err(err("OCR_PROTOCOL", "worker 能力或结果范围无效"));
    }
    for line in &out.lines {
        if line.text.chars().count() > 4096
            || line.text.contains('\0')
            || !line.score.is_finite()
            || !(0.0..=1.0).contains(&line.score)
            || line.points.iter().any(|p| {
                !p[0].is_finite()
                    || !p[1].is_finite()
                    || p[0] < 0.0
                    || p[1] < 0.0
                    || p[0] > out.width as f64 + 1.0
                    || p[1] > out.height as f64 + 1.0
            })
        {
            return Err(err("OCR_PROTOCOL", "worker 行坐标或置信值无效"));
        }
    }
    Ok(out)
}
#[cfg(windows)]
pub(crate) struct ProcessJob(windows_sys::Win32::Foundation::HANDLE);
#[cfg(windows)]
impl ProcessJob {
    pub(crate) fn cloned_handle(&self) -> std::io::Result<std::os::windows::io::OwnedHandle> {
        unsafe { std::os::windows::io::BorrowedHandle::borrow_raw(self.0).try_clone_to_owned() }
    }
    pub(crate) fn attach(child: &std::process::Child) -> Result<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{Foundation::CloseHandle, System::JobObjects::*};
        unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return Err(err("OCR_START_FAILED", std::io::Error::last_os_error()));
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags =
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
            info.ProcessMemoryLimit = 1024 * 1024 * 1024;
            let ok = SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of_val(&info) as u32,
            ) != 0
                && AssignProcessToJobObject(handle, child.as_raw_handle()) != 0;
            if !ok {
                let error = std::io::Error::last_os_error();
                CloseHandle(handle);
                return Err(err("OCR_START_FAILED", error));
            }
            Ok(Self(handle))
        }
    }
}
#[cfg(windows)]
impl Drop for ProcessJob {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}
/// Own and reap every child, including failures, timeouts and cancellation.
pub fn run(
    cap: &Path,
    temp: &Path,
    request: &Request,
    timeout: Duration,
    current: impl Fn() -> bool,
) -> Result<Output> {
    let value = serde_json::to_value(request).map_err(|e| err("OCR_PROTOCOL", e))?;
    let bytes = run_json(cap, temp, &value, timeout, current)?;
    parse(&bytes, request)
}
/// Shared process ownership only; callers must validate their own typed protocol.
pub(crate) fn run_json(
    cap: &Path,
    temp: &Path,
    request: &serde_json::Value,
    timeout: Duration,
    current: impl Fn() -> bool,
) -> Result<Vec<u8>> {
    let payload = serde_json::to_vec(request).map_err(|e| err("OCR_PROTOCOL", e))?;
    run_payload(
        cap,
        temp,
        &cap.join("worker.py"),
        &[],
        payload,
        timeout,
        current,
    )
}
#[cfg(test)]
pub(crate) fn run_lines_experiment(
    cap: &Path,
    temp: &Path,
    entry: &Path,
    args: &[&std::ffi::OsStr],
    lines: &[serde_json::Value],
    timeout: Duration,
    current: impl Fn() -> bool,
) -> Result<Vec<u8>> {
    if lines.is_empty() || lines.len() > 17 {
        return Err(err("VISUAL_LIMIT", "实验批次超限"));
    }
    let mut payload = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let bytes = serde_json::to_vec(line).map_err(|e| err("VISUAL_PROTOCOL", e))?;
        if bytes.len() > 65535 {
            return Err(err("VISUAL_LIMIT", "实验请求行超限"));
        }
        if i > 0 {
            payload.push(b'\n');
        }
        payload.extend(bytes);
    }
    run_payload(cap, temp, entry, args, payload, timeout, current)
}
fn run_payload(
    cap: &Path,
    temp: &Path,
    entry: &Path,
    args: &[&std::ffi::OsStr],
    payload: Vec<u8>,
    timeout: Duration,
    current: impl Fn() -> bool,
) -> Result<Vec<u8>> {
    if !current() {
        return Err(err("OCR_CANCELLED", "任务已取消"));
    }
    let mut command = Command::new(cap.join("runtime/python.exe"));
    command
        .args(["-I", "-B"])
        .arg(entry)
        .args(args)
        .current_dir(cap)
        .env_clear();
    for key in ["SystemRoot", "WINDIR"] {
        if let Some(v) = std::env::var_os(key) {
            command.env(key, v);
        }
    }
    command
        .env("TEMP", temp)
        .env("TMP", temp)
        .env("PATH", cap.join("runtime"))
        .env("OMP_NUM_THREADS", "2");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| err("OCR_START_FAILED", e))?;
    #[cfg(windows)]
    let _job = match ProcessJob::attach(&child) {
        Ok(job) => job,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e);
        }
    };
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let writer = std::thread::spawn(move || {
        stdin.write_all(&payload)?;
        stdin.write_all(b"\n")
    });
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut b = vec![];
        let result = stdout.take(MAX_OUTPUT as u64 + 1).read_to_end(&mut b);
        let _ = tx.send((result, b));
    });
    // Always drain stderr, retaining no source text or unbounded logs in the host.
    let log = std::thread::spawn(move || {
        let _ = std::io::copy(&mut stderr.take(1024 * 1024 + 1), &mut std::io::sink());
    });
    let start = Instant::now();
    let outcome = loop {
        if !current() {
            break Err(err("OCR_CANCELLED", "任务已取消或来源变化"));
        }
        if start.elapsed() > timeout {
            break Err(err("OCR_TIMEOUT", "离线任务超时，可重试"));
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                break if status.success() {
                    rx.recv_timeout(Duration::from_secs(2))
                        .map_err(|_| err("OCR_PROTOCOL", "worker 输出未完成"))
                        .and_then(|(r, b)| {
                            r.map_err(|e| err("OCR_PROTOCOL", e))?;
                            if b.len() > MAX_OUTPUT || !b.ends_with(b"\n") {
                                return Err(err("OCR_PROTOCOL", "worker 输出超限"));
                            }
                            Ok(b)
                        })
                } else {
                    Err(err("OCR_WORKER_FAILED", format!("worker 退出：{status}")))
                }
            }
            Err(e) => break Err(err("OCR_WORKER_FAILED", e)),
            Ok(None) => std::thread::sleep(Duration::from_millis(80)),
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    let _ = writer.join();
    let _ = reader.join();
    let _ = log.join();
    outcome
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn identities_bounds_and_unknown_output_are_rejected() {
        let req = Request {
            protocol: 1,
            id: "test".into(),
            generation: 4,
            op: "probe".into(),
            image_png: None,
        };
        let valid = json!({"protocol":1,"id":"test","generation":4,"ok":true,"result":{"kind":"ready","engine":"RapidOCR","engineVersion":"3.10.0","runtimeVersion":"1.31.0","lines":[],"width":64,"height":64},"error":null});
        let bytes = |v: &Value| format!("{v}\n").into_bytes();
        assert!(parse(&bytes(&valid), &req).is_ok());
        for mode in 0..7 {
            let mut v = valid.clone();
            match mode {
                0 => v["id"] = json!("other"),
                1 => v["generation"] = json!(3),
                2 => v["result"]["width"] = json!(99999),
                3 => v["result"]["extra"] = json!(1),
                4 => {
                    v["result"]["lines"] =
                        json!([{"text":"bad","score":2,"points":[[0,0],[1,0],[1,1],[0,1]]}])
                }
                5 => {
                    v["result"]["lines"] =
                        json!([{"text":"bad","score":1,"points":[[-1,0],[1,0],[1,1],[0,1]]}])
                }
                _ => v["protocol"] = json!(2),
            };
            assert!(parse(&bytes(&v), &req).is_err());
        }
        assert!(parse(&vec![b' '; MAX_OUTPUT + 1], &req).is_err());
        assert!(parse(format!("{valid}\n{valid}\n").as_bytes(), &req).is_err());
    }
}

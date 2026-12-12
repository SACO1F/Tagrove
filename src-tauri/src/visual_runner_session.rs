//! Windows ready-first bounded session core. No API registration.
use crate::{
    model::*, visual_host, visual_runner_protocol as protocol, worker_protocol::ProcessJob,
};
use serde_json::{json, Value};
use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};
enum Timer {
    Until(Instant),
    Stop,
}
pub(crate) struct Session {
    child: Child,
    job: Option<ProcessJob>,
    send: Option<mpsc::SyncSender<Vec<u8>>>,
    receive: mpsc::Receiver<Result<Vec<u8>>>,
    fault: Arc<AtomicBool>,
    threads: Vec<thread::JoinHandle<()>>,
    timer: mpsc::Sender<Timer>,
    watchdog: Option<thread::JoinHandle<()>>,
    deadline: Instant,
    generation: i64,
    count: usize,
    assets: Vec<File>,
    ready: Vec<u8>,
}
impl Session {
    pub(crate) fn usable(&mut self) -> bool {
        Instant::now() < self.deadline
            && self.count < 16
            && matches!(self.child.try_wait(), Ok(None))
    }
    pub(crate) fn launch_current(
        cap: &Path,
        entry: &Path,
        args: &[&std::ffi::OsStr],
        generation: i64,
        assets: Vec<File>,
        startup: Duration,
        lifetime: Duration,
        current: &impl Fn() -> bool,
    ) -> Result<Self> {
        Self::launch_inner(
            cap, entry, args, generation, assets, startup, lifetime, current,
        )
    }
    #[cfg(test)]
    fn launch(
        cap: &Path,
        entry: &Path,
        args: &[&std::ffi::OsStr],
        generation: i64,
        assets: Vec<File>,
        startup: Duration,
        lifetime: Duration,
    ) -> Result<Self> {
        Self::launch_inner(
            cap,
            entry,
            args,
            generation,
            assets,
            startup,
            lifetime,
            &|| true,
        )
    }
    fn launch_inner(
        cap: &Path,
        entry: &Path,
        args: &[&std::ffi::OsStr],
        generation: i64,
        assets: Vec<File>,
        startup: Duration,
        lifetime: Duration,
        current: &impl Fn() -> bool,
    ) -> Result<Self> {
        use std::os::windows::{io::AsRawHandle, process::CommandExt};
        let started = Instant::now();
        let deadline = started + lifetime;
        let mut cmd = Command::new(cap.join("runtime/python.exe"));
        cmd.args(["-I", "-B"])
            .arg(entry)
            .args(args)
            .env_clear()
            .current_dir(cap)
            .creation_flags(0x08000000);
        for key in ["SystemRoot", "WINDIR", "TEMP", "TMP"] {
            if let Some(v) = std::env::var_os(key) {
                cmd.env(key, v);
            }
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| err("VISUAL_START", e))?;
        let job = match ProcessJob::attach(&child) {
            Ok(j) => j,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
        };
        let handle = match job.cloned_handle() {
            Ok(h) => h,
            Err(e) => {
                drop(job);
                let _ = child.kill();
                let _ = child.wait();
                return Err(err("VISUAL_START", e));
            }
        };
        let (timer, timers) = mpsc::channel();
        let watchdog = thread::spawn(move || {
            let mut until = deadline.min(started + startup);
            loop {
                match timers.recv_timeout(until.saturating_duration_since(Instant::now())) {
                    Ok(Timer::Until(next)) => until = next.min(deadline),
                    Ok(Timer::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        unsafe {
                            windows_sys::Win32::System::JobObjects::TerminateJobObject(
                                handle.as_raw_handle(),
                                1,
                            );
                        }
                        break;
                    }
                }
            }
        });
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(1);
        let (out, input) = mpsc::sync_channel::<Result<Vec<u8>>>(4);
        let fault = Arc::new(AtomicBool::new(false));
        let errors = out.clone();
        let failed = fault.clone();
        let writer = thread::spawn(move || {
            let mut stdin = stdin;
            while let Ok(bytes) = rx.recv() {
                if let Err(e) = stdin.write_all(&bytes).and_then(|_| stdin.flush()) {
                    if errors.try_send(Err(err("VISUAL_PIPE", e))).is_err() {
                        failed.store(true, Ordering::SeqCst);
                    }
                    break;
                }
            }
        });
        let failed = fault.clone();
        let reader = thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut bytes = Vec::new();
                let n = reader.by_ref().take(65537).read_until(b'\n', &mut bytes);
                let end = match n {
                    Ok(0) => Some(err("VISUAL_EOF", "worker 已退出")),
                    Ok(_) if bytes.len() > 65536 || !bytes.ends_with(b"\n") => {
                        Some(err("VISUAL_PROTOCOL", "响应行超限"))
                    }
                    Err(e) => Some(err("VISUAL_PIPE", e)),
                    _ => None,
                };
                if let Some(e) = end {
                    if out.try_send(Err(e)).is_err() {
                        failed.store(true, Ordering::SeqCst);
                    }
                    break;
                }
                if out.try_send(Ok(bytes)).is_err() {
                    failed.store(true, Ordering::SeqCst);
                    break;
                }
            }
        });
        let log = thread::spawn(move || {
            let _ = std::io::copy(&mut stderr.take(1024 * 1024), &mut std::io::sink());
        });
        let mut s = Self {
            child,
            job: Some(job),
            send: Some(tx),
            receive: input,
            fault,
            threads: vec![writer, reader, log],
            timer,
            watchdog: Some(watchdog),
            deadline,
            generation,
            count: 0,
            assets,
            ready: vec![],
        };
        s.write(json!({"protocol":1,"generation":generation,"leaseMs":60000,"idleMs":30000,"maxRequests":16}))?;
        s.ready = s.next(started + startup, current)?;
        let v: Value = serde_json::from_slice(&s.ready).map_err(|e| err("VISUAL_PROTOCOL", e))?;
        if v != json!({"protocol":1,"ready":true,"generation":generation,"spaceId":visual_host::SPACE,"executionId":protocol::EXECUTION})
        {
            return Err(err("VISUAL_PROTOCOL", "就绪身份不符"));
        }
        s.arm(Instant::now() + Duration::from_secs(30));
        Ok(s)
    }
    fn arm(&self, until: Instant) {
        let _ = self.timer.send(Timer::Until(until));
    }
    fn write(&self, value: Value) -> Result<()> {
        let mut bytes = serde_json::to_vec(&value).map_err(|e| err("VISUAL_PROTOCOL", e))?;
        if bytes.len() > 65535 {
            return Err(err("VISUAL_LIMIT", "请求行超限"));
        }
        bytes.push(b'\n');
        self.send
            .as_ref()
            .ok_or_else(|| err("VISUAL_CLOSED", "会话关闭"))?
            .try_send(bytes)
            .map_err(|e| err("VISUAL_PIPE", e))
    }
    fn next(&mut self, until: Instant, current: &impl Fn() -> bool) -> Result<Vec<u8>> {
        let until = until.min(self.deadline);
        loop {
            if !current() {
                return Err(err("VISUAL_CANCELLED", "查询取消"));
            }
            if Instant::now() >= until {
                return Err(err("VISUAL_TIMEOUT", "会话超时"));
            }
            if self.fault.load(Ordering::SeqCst) {
                return Err(err("VISUAL_PROTOCOL", "响应队列异常"));
            }
            match self.receive.recv_timeout(Duration::from_millis(10)) {
                Ok(v) => {
                    if !current() {
                        return Err(err("VISUAL_CANCELLED", "查询取消"));
                    }
                    if Instant::now() >= until {
                        return Err(err("VISUAL_TIMEOUT", "会话超时"));
                    }
                    if self.fault.load(Ordering::SeqCst) {
                        return Err(err("VISUAL_PROTOCOL", "响应队列异常"));
                    }
                    return v;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(err("VISUAL_EOF", "管道结束"))
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }
    pub(crate) fn request(
        &mut self,
        text: &str,
        timeout: Duration,
        current: impl Fn() -> bool,
    ) -> Result<Value> {
        let outcome = (|| {
            if self.count >= 16 || text.chars().count() > 8192 {
                return Err(err("VISUAL_LIMIT", "请求超限"));
            }
            let i = self.count;
            let until = Instant::now() + timeout;
            self.arm(until);
            self.write(json!({"protocol":1,"id":i.to_string(),"generation":self.generation,"op":"encodeText","text":text}))?;
            let bytes = self.next(until, &current)?;
            if !current() {
                return Err(err("VISUAL_CANCELLED", "查询取消"));
            }
            let mut v: Value =
                serde_json::from_slice(&bytes).map_err(|e| err("VISUAL_PROTOCOL", e))?;
            // Reuse strict batch parser with a single response numbered zero.
            if v["id"] != i.to_string() {
                return Err(err("VISUAL_PROTOCOL", "请求身份不符"));
            }
            v["id"] = json!("0");
            let payload = [self.ready.clone(), format!("{v}\n").into_bytes()].concat();
            let mut value = protocol::parse(&payload, self.generation, &[text])?.remove(0);
            value["id"] = json!(i.to_string());
            self.count += 1;
            self.arm(Instant::now() + Duration::from_secs(30));
            Ok(value)
        })();
        if outcome.is_err() {
            self.close();
        }
        outcome
    }
    fn close(&mut self) {
        let _ = self.timer.send(Timer::Stop);
        if let Some(w) = self.watchdog.take() {
            let _ = w.join();
        }
        self.job.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.send.take();
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
        self.assets.clear();
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
#[path = "visual_runner_session_tests.rs"]
mod tests;

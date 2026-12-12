//! Actor owning a non-Send native session. No API registration.
use crate::{model::*, visual_runner_session::Session};
use serde_json::Value;
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
pub(crate) trait Runner {
    fn request(&mut self, text: &str, current: &dyn Fn() -> bool) -> Result<Value>;
    fn usable(&mut self) -> bool;
}
impl Runner for Session {
    fn request(&mut self, text: &str, current: &dyn Fn() -> bool) -> Result<Value> {
        self.request(text, Duration::from_secs(10), || current())
    }
    fn usable(&mut self) -> bool {
        self.usable()
    }
}
struct State {
    epoch: AtomicU64,
    stopped: AtomicBool,
    busy: AtomicBool,
    paused: AtomicBool,
    released: AtomicU64,
    gate: Mutex<()>,
}
struct Query {
    deadline: Instant,
    epoch: u64,
    text: String,
    reply: mpsc::SyncSender<Result<Value>>,
}
pub(crate) struct Controller {
    state: Arc<State>,
    sender: Option<mpsc::SyncSender<Query>>,
    owner: Option<thread::JoinHandle<()>>,
    maintenance_required: bool,
}
pub(crate) struct Pending {
    state: Arc<State>,
    epoch: u64,
    receiver: mpsc::Receiver<Result<Value>>,
    done: bool,
}
impl Pending {
    fn wait(self, timeout: Duration) -> Result<Value> {
        self.wait_current(timeout, &|| true)
    }
    pub(crate) fn wait_current(
        mut self,
        timeout: Duration,
        current: &dyn Fn() -> bool,
    ) -> Result<Value> {
        let start = Instant::now();
        let result = loop {
            if !current() {
                return Err(err("VISUAL_CANCELLED", "查询等待已取消"));
            }
            let remaining = timeout.saturating_sub(start.elapsed());
            if remaining.is_zero() {
                return Err(err("VISUAL_TIMEOUT", "控制器等待超时"));
            }
            match self
                .receiver
                .recv_timeout(remaining.min(Duration::from_millis(10)))
            {
                Ok(v) => break v,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err(err("VISUAL_CLOSED", "控制器回复已关闭")),
            }
        };
        if !current() {
            return Err(err("VISUAL_CANCELLED", "查询等待已取消"));
        }
        let _gate = self.state.gate.lock().unwrap();
        if self.epoch != self.state.epoch.load(Ordering::SeqCst)
            || self.state.stopped.load(Ordering::SeqCst)
        {
            return Err(err("VISUAL_STALE", "旧代结果拒绝"));
        }
        self.done = true;
        result
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        if !self.done {
            let _g = self.state.gate.lock().unwrap();
            if !self.state.paused.load(Ordering::SeqCst)
                && self.state.epoch.load(Ordering::SeqCst) == self.epoch
            {
                self.state.epoch.fetch_add(1, Ordering::SeqCst);
            }
        }
    }
}
impl Controller {
    fn new<F>(factory: F) -> Self
    where
        F: Fn(u64, &dyn Fn() -> bool) -> Result<Box<dyn Runner>> + Send + 'static,
    {
        Self::new_budgeted(move |serial, current, _| factory(serial, current))
    }
    pub(crate) fn new_budgeted<F>(factory: F) -> Self
    where
        F: Fn(u64, &dyn Fn() -> bool, Instant) -> Result<Box<dyn Runner>> + Send + 'static,
    {
        let state = Arc::new(State {
            epoch: AtomicU64::new(1),
            stopped: AtomicBool::new(false),
            busy: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            released: AtomicU64::new(0),
            gate: Mutex::new(()),
        });
        let (sender, receive) = mpsc::sync_channel::<Query>(1);
        let s = state.clone();
        let owner = thread::spawn(move || {
            let mut runner: Option<Box<dyn Runner>> = None;
            let mut epoch = 1;
            let mut serial = 1;
            loop {
                if s.stopped.load(Ordering::SeqCst) {
                    break;
                }
                if s.paused.load(Ordering::SeqCst) {
                    // Drop joins the worker and closes asset handles before acknowledgement.
                    runner.take();
                    let _g = s.gate.lock().unwrap();
                    if s.paused.load(Ordering::SeqCst) {
                        // Admission and draining share the gate: a resumed request
                        // cannot be consumed by an already-entered pause branch.
                        while let Ok(q) = receive.try_recv() {
                            let _ = q.reply.try_send(Err(err("VISUAL_STALE", "暂停前请求失效")));
                        }
                        s.busy.store(false, Ordering::SeqCst);
                        s.released
                            .store(s.epoch.load(Ordering::SeqCst), Ordering::SeqCst);
                    }
                    drop(_g);
                    thread::sleep(Duration::from_millis(2));
                    continue;
                }
                let now = s.epoch.load(Ordering::SeqCst);
                if now != epoch {
                    runner.take();
                    epoch = now;
                }
                if runner.as_mut().is_some_and(|r| !r.usable()) {
                    runner.take();
                }
                let q = match receive.recv_timeout(Duration::from_millis(10)) {
                    Ok(q) => q,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(_) => break,
                };
                let current = || {
                    !s.stopped.load(Ordering::SeqCst)
                        && !s.paused.load(Ordering::SeqCst)
                        && s.epoch.load(Ordering::SeqCst) == q.epoch
                        && Instant::now() < q.deadline
                };
                let value = (|| {
                    if !current() {
                        return Err(err("VISUAL_STALE", "请求代次失效"));
                    }
                    if epoch != q.epoch {
                        runner.take();
                        epoch = q.epoch;
                    }
                    if runner.is_none() {
                        let next = factory(serial, &current, q.deadline)?;
                        serial += 1;
                        runner = Some(next);
                    }
                    if !current() {
                        return Err(err("VISUAL_STALE", "启动已取消"));
                    }
                    runner.as_mut().unwrap().request(&q.text, &current)
                })();
                if value.is_err() || !current() {
                    runner.take();
                }
                let _g = s.gate.lock().unwrap();
                s.busy.store(false, Ordering::SeqCst);
                let _ = q.reply.try_send(if current() {
                    value
                } else {
                    Err(if Instant::now() >= q.deadline {
                        err("VISUAL_TIMEOUT", "查询预算已耗尽")
                    } else {
                        err("VISUAL_STALE", "旧代结果拒绝")
                    })
                });
            }
            drop(runner);
            s.busy.store(false, Ordering::SeqCst);
        });
        Self {
            state,
            sender: Some(sender),
            owner: Some(owner),
            maintenance_required: false,
        }
    }
    fn submit(&self, text: &str) -> Result<Pending> {
        self.submit_until(text, Instant::now() + Duration::from_secs(90))
    }
    pub(crate) fn submit_until(&self, text: &str, deadline: Instant) -> Result<Pending> {
        if Instant::now() >= deadline {
            return Err(err("VISUAL_TIMEOUT", "查询预算已耗尽"));
        }
        let _g = self.state.gate.lock().unwrap();
        if self.state.stopped.load(Ordering::SeqCst) {
            return Err(err("VISUAL_CLOSED", "控制器停止"));
        }
        if self.state.paused.load(Ordering::SeqCst) {
            return Err(err("VISUAL_PAUSED", "控制器已暂停"));
        }
        if self.state.busy.swap(true, Ordering::SeqCst) {
            return Err(err("VISUAL_BUSY", "已有查询"));
        }
        let epoch = self.state.epoch.load(Ordering::SeqCst);
        let (tx, rx) = mpsc::sync_channel(1);
        if self
            .sender
            .as_ref()
            .unwrap()
            .try_send(Query {
                deadline,
                epoch,
                text: text.into(),
                reply: tx,
            })
            .is_err()
        {
            self.state.busy.store(false, Ordering::SeqCst);
            return Err(err("VISUAL_BUSY", "控制器队列已满"));
        }
        Ok(Pending {
            state: self.state.clone(),
            epoch,
            receiver: rx,
            done: false,
        })
    }
    pub(crate) fn invalidate(&self) {
        let _g = self.state.gate.lock().unwrap();
        self.state.epoch.fetch_add(1, Ordering::SeqCst);
    }
    // Exclusive access serializes maintenance callers and resume operations.
    // Timeout leaves admission closed; it never grants permission to replace assets.
    fn pause_and_wait(&mut self, timeout: Duration) -> Result<()> {
        {
            let _g = self.state.gate.lock().unwrap();
            if self.state.stopped.load(Ordering::SeqCst) {
                return Err(err("VISUAL_CLOSED", "控制器停止"));
            }
            self.state.paused.store(true, Ordering::SeqCst);
            self.state.epoch.fetch_add(1, Ordering::SeqCst);
        }
        let start = Instant::now();
        loop {
            {
                let _g = self.state.gate.lock().unwrap();
                if self.state.released.load(Ordering::SeqCst)
                    == self.state.epoch.load(Ordering::SeqCst)
                    && !self.state.busy.load(Ordering::SeqCst)
                {
                    return Ok(());
                }
            }
            if start.elapsed() >= timeout {
                return Err(err("VISUAL_TIMEOUT", "等待会话释放超时，保持暂停"));
            }
            thread::sleep(Duration::from_millis(1));
        }
    }
    fn resume(&mut self) -> Result<()> {
        let _g = self.state.gate.lock().unwrap();
        if self.state.stopped.load(Ordering::SeqCst) {
            return Err(err("VISUAL_CLOSED", "控制器停止"));
        }
        if self.maintenance_required
            || !self.state.paused.load(Ordering::SeqCst)
            || self.state.released.load(Ordering::SeqCst) != self.state.epoch.load(Ordering::SeqCst)
            || self.state.busy.load(Ordering::SeqCst)
        {
            return Err(err("VISUAL_BUSY", "尚未确认会话释放"));
        }
        self.state.paused.store(false, Ordering::SeqCst);
        Ok(())
    }
    // Errors and unwinding leave admission closed and require a full retry.
    // The caller owns rollback/recovery; this wrapper does not claim atomicity.
    fn maintain<T>(
        &mut self,
        timeout: Duration,
        action: impl FnOnce() -> Result<T>,
        validate: impl FnOnce() -> Result<()>,
    ) -> Result<T> {
        self.maintenance_required = true;
        self.pause_and_wait(timeout)?;
        let outcome = action()?;
        validate()?;
        self.maintenance_required = false;
        self.resume()?;
        Ok(outcome)
    }
    #[cfg(test)]
    fn maintain_query<T>(
        &mut self,
        query: &crate::visual_query::Control,
        timeout: Duration,
        action: impl FnOnce() -> Result<T>,
        validate: impl FnOnce() -> Result<()>,
    ) -> Result<T> {
        query.begin_maintenance();
        let value = self.maintain(
            timeout,
            || {
                query.drain_and_clear(timeout)?;
                action()
            },
            validate,
        )?;
        query.end_maintenance();
        Ok(value)
    }
    fn stop(&mut self) {
        {
            let _g = self.state.gate.lock().unwrap();
            self.state.stopped.store(true, Ordering::SeqCst);
            self.state.epoch.fetch_add(1, Ordering::SeqCst);
        }
        self.sender.take();
        if let Some(owner) = self.owner.take() {
            let _ = owner.join();
        }
    }
}
impl Drop for Controller {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
#[path = "visual_runner_control_tests.rs"]
mod tests;

pub mod dns;
pub mod http;
pub mod link;
pub mod reach;
pub mod resolve;
pub mod sock;
pub mod urlconn;

use crate::{thread, Machine};
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct State {
    #[serde(skip)]
    deadlines: HashMap<u32, Instant>,
    pub dns: dns::Cache,
    pub sync_fetches: HashMap<u32, http::Job>,
    pub conns: Vec<urlconn::Active>,
    pub reachability_notified: Vec<crate::objc::Id>,
    pub hostent: appemulon_cpu::GuestPtr,
    pub blocks: Vec<appemulon_cpu::GuestPtr>,
    pub downloads: u32,
    pub disposition: appemulon_cpu::GuestPtr,
}

pub fn enabled(m: &Machine) -> bool {
    m.options.network
}

pub enum Wait {
    Ready,
    TimedOut,
    Blocked,
}

fn nested_secondary(m: &Machine) -> bool {
    m.threads.current.is_some() && !m.guest_levels.is_empty()
}

fn host_nap(m: &mut Machine, d: Duration) {
    m.keep_host_alive();
    std::thread::sleep(d.min(Duration::from_millis(1)));
}

pub fn wait(m: &mut Machine, what: &str, timeout: Option<Duration>, ready: impl Fn(&Machine) -> bool) -> Wait {
    let tid = thread::current_id(m);
    if ready(m) {
        m.fw.net.deadlines.remove(&tid);
        return Wait::Ready;
    }
    let deadline = timeout.map(|t| *m.fw.net.deadlines.entry(tid).or_insert_with(|| Instant::now() + t));
    let expired = |d: Option<Instant>| d.is_some_and(|d| Instant::now() >= d);
    let main = thread::is_main(m);
    if main || nested_secondary(m) {
        loop {
            if ready(m) {
                m.fw.net.deadlines.remove(&tid);
                return Wait::Ready;
            }
            if expired(deadline) {
                m.fw.net.deadlines.remove(&tid);
                return Wait::TimedOut;
            }
            let nap = deadline.map(|d| d.saturating_duration_since(Instant::now())).unwrap_or(Duration::from_millis(2)).min(Duration::from_millis(2));
            if main {
                crate::foundation::runloop::wait_host(m, nap);
            } else {
                host_nap(m, nap);
            }
        }
    }
    if expired(deadline) {
        m.fw.net.deadlines.remove(&tid);
        return Wait::TimedOut;
    }
    let pc = m.cpu.pc();
    m.cpu.set_pc_with_thumb(pc - 4);
    if !thread::block_current_for(m, Duration::from_millis(2)) {
        m.cpu.set_pc_with_thumb(pc);
        m.crash(&format!("cannot block on {what} from a nested guest call on a secondary thread"));
    }
    thread::restore_svc_args(m);
    Wait::Blocked
}

pub struct Args([u32; 4]);

pub fn save_args(m: &Machine) -> Args {
    Args([m.cpu.reg(0), m.cpu.reg(1), m.cpu.reg(2), m.cpu.reg(3)])
}

pub fn restore_args(m: &mut Machine, a: &Args) {
    for (i, v) in a.0.iter().enumerate() {
        m.cpu.set_reg(i, *v);
    }
}

pub fn retry_later(m: &mut Machine, what: &str) -> bool {
    if thread::is_main(m) {
        crate::foundation::runloop::wait_host(m, Duration::from_millis(2));
        return true;
    }
    if nested_secondary(m) {
        host_nap(m, Duration::from_millis(1));
        return true;
    }
    let pc = m.cpu.pc();
    m.cpu.set_pc_with_thumb(pc - 4);
    if !thread::block_current_for(m, Duration::from_millis(2)) {
        m.cpu.set_pc_with_thumb(pc);
        m.crash(&format!("cannot block on {what} from a nested guest call on a secondary thread"));
    }
    thread::restore_svc_args(m);
    false
}

pub fn pump(m: &mut Machine) {
    if !enabled(m) {
        return;
    }
    urlconn::pump(m);
    reach::pump(m);
}

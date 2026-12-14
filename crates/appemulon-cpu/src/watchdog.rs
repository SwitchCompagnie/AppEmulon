use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub(crate) struct Handle(pub(crate) *mut unicorn_engine_sys::uc_engine);

unsafe impl Send for Handle {}

pub(crate) struct Stopper {
    pub(crate) flag: Arc<AtomicBool>,
    pub(crate) uc: Option<Handle>,
}

impl Stopper {
    fn stop(&self) {
        self.flag.store(true, Ordering::Release);
        if let Some(h) = &self.uc {
            unsafe {
                unicorn_engine_sys::uc_emu_stop(h.0);
            }
        }
    }
}

#[derive(Default)]
struct WatchState {
    deadline: Option<Instant>,
    tick: Option<Duration>,
    next_tick: Option<Instant>,
    untimed: bool,
    fired: bool,
    shutdown: bool,
    parked: bool,
}

pub(crate) struct Watchdog {
    shared: Arc<(Mutex<WatchState>, Condvar)>,
    pub(crate) tick_due: Arc<AtomicBool>,
    pub(crate) ticking: bool,
    thread: Option<std::thread::JoinHandle<()>>,
}

const WATCHDOG_IDLE_POLL: Duration = Duration::from_millis(2);
const WATCHDOG_IDLE_ROUNDS: u32 = 50;

impl Watchdog {
    pub(crate) fn new(stopper: Stopper) -> Self {
        let shared = Arc::new((Mutex::new(WatchState::default()), Condvar::new()));
        let tick_due = Arc::new(AtomicBool::new(false));
        let s2 = shared.clone();
        let due = tick_due.clone();
        let thread = std::thread::spawn(move || {
            let stopper = stopper;
            let (lock, cv) = &*s2;
            let mut idle_rounds = 0u32;
            loop {
                let mut st = lock.lock().expect("watchdog lock");
                if st.shutdown {
                    return;
                }
                let now = Instant::now();
                if let (Some(period), Some(at)) = (st.tick, st.next_tick) {
                    if now >= at {
                        st.next_tick = Some(now + period);
                        due.store(true, Ordering::Release);
                        if st.untimed {
                            st.fired = true;
                            stopper.stop();
                        }
                    }
                }
                let pause = match st.deadline {
                    None if idle_rounds >= WATCHDOG_IDLE_ROUNDS && st.tick.is_none() => {
                        st.parked = true;
                        while st.parked && !st.shutdown {
                            st = cv.wait(st).expect("watchdog wait");
                        }
                        idle_rounds = 0;
                        continue;
                    }
                    None => {
                        idle_rounds += 1;
                        WATCHDOG_IDLE_POLL
                    }
                    Some(d) => {
                        idle_rounds = 0;
                        if now >= d {
                            st.deadline = None;
                            st.fired = true;
                            stopper.stop();
                            continue;
                        }
                        d - now
                    }
                };
                let pause = match st.next_tick {
                    Some(t) => pause.min(t.saturating_duration_since(now)),
                    None => pause,
                };
                drop(st);
                std::thread::sleep(pause);
            }
        });
        Watchdog { shared, tick_due, ticking: false, thread: Some(thread) }
    }

    fn unpark(st: &mut WatchState, cv: &Condvar) {
        if st.parked {
            st.parked = false;
            cv.notify_one();
        }
    }

    pub(crate) fn set_tick(&mut self, period: Option<Duration>) {
        let (lock, cv) = &*self.shared;
        let mut st = lock.lock().expect("watchdog lock");
        st.tick = period;
        st.next_tick = period.map(|p| Instant::now() + p);
        self.ticking = period.is_some();
        Self::unpark(&mut st, cv);
    }

    pub(crate) fn arm(&self, d: Duration) {
        let (lock, cv) = &*self.shared;
        let mut st = lock.lock().expect("watchdog lock");
        st.fired = false;
        st.deadline = Some(Instant::now() + d);
        Self::unpark(&mut st, cv);
    }

    pub(crate) fn disarm(&self) -> bool {
        let (lock, _) = &*self.shared;
        let mut st = lock.lock().expect("watchdog lock");
        st.deadline = None;
        std::mem::replace(&mut st.fired, false)
    }

    pub(crate) fn begin_untimed(&self) {
        let (lock, _) = &*self.shared;
        let mut st = lock.lock().expect("watchdog lock");
        st.fired = false;
        st.untimed = true;
    }

    pub(crate) fn end_untimed(&self) -> bool {
        let (lock, _) = &*self.shared;
        let mut st = lock.lock().expect("watchdog lock");
        st.untimed = false;
        std::mem::replace(&mut st.fired, false)
    }

    pub(crate) fn take_tick(&self) -> bool {
        self.tick_due.load(Ordering::Relaxed) && self.tick_due.swap(false, Ordering::Acquire)
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        {
            let (lock, cv) = &*self.shared;
            let mut st = lock.lock().expect("watchdog lock");
            st.shutdown = true;
            st.parked = false;
            cv.notify_one();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

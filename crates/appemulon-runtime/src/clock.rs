use std::cell::RefCell;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Real,
    Virtual,
}

pub struct Clock {
    mode: Mode,
    origin: Instant,
    skipped: f64,
    unix_origin: f64,
}

fn system_unix() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

impl Clock {
    pub fn new(mode: Mode) -> Clock {
        Clock { mode, origin: Instant::now(), skipped: 0.0, unix_origin: system_unix() }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn now(&self) -> f64 {
        self.origin.elapsed().as_secs_f64() + self.skipped
    }

    pub fn skipped(&self) -> f64 {
        self.skipped
    }

    pub fn unix(&self) -> f64 {
        match self.mode {
            Mode::Real => system_unix(),
            Mode::Virtual => self.unix_origin + self.now(),
        }
    }

    pub fn set_mode(&mut self, mode: Mode) {
        if mode == Mode::Virtual && self.mode == Mode::Real {
            self.unix_origin = system_unix() - self.now();
        }
        self.mode = mode;
    }

    pub fn sleep(&mut self, d: Duration) {
        match self.mode {
            Mode::Real => std::thread::sleep(d),
            Mode::Virtual => self.skipped += d.as_secs_f64(),
        }
    }

    pub fn exclude(&mut self, d: Duration) {
        if self.mode == Mode::Virtual {
            self.skipped -= d.as_secs_f64();
        }
    }

    pub fn sleep_until(&mut self, t: f64) {
        let left = t - self.now();
        if left > 0.0 {
            self.sleep(Duration::from_secs_f64(left));
        }
    }

    pub fn set_now(&mut self, t: f64) {
        let before = self.now();
        self.origin = Instant::now();
        self.skipped = t;
        self.unix_origin += before - t;
    }

    pub fn restart(&mut self) {
        *self = Clock::new(self.mode);
    }
}

thread_local! {
    static CLOCK: RefCell<Clock> = RefCell::new(Clock::new(Mode::Real));
}

pub fn now() -> f64 {
    CLOCK.with(|c| c.borrow().now())
}

pub fn unix_now() -> f64 {
    CLOCK.with(|c| c.borrow().unix())
}

pub fn mode() -> Mode {
    CLOCK.with(|c| c.borrow().mode())
}

pub fn is_virtual() -> bool {
    mode() == Mode::Virtual
}

pub fn skipped() -> f64 {
    CLOCK.with(|c| c.borrow().skipped())
}

pub fn set_mode(mode: Mode) {
    CLOCK.with(|c| c.borrow_mut().set_mode(mode));
}

pub fn sleep(d: Duration) {
    CLOCK.with(|c| c.borrow_mut().sleep(d));
}

pub fn exclude(d: Duration) {
    CLOCK.with(|c| c.borrow_mut().exclude(d));
}

pub fn sleep_until(t: f64) {
    CLOCK.with(|c| c.borrow_mut().sleep_until(t));
}

pub fn set_now(t: f64) {
    CLOCK.with(|c| c.borrow_mut().set_now(t));
}

pub fn restart() {
    CLOCK.with(|c| c.borrow_mut().restart());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_sleep_advances_without_waiting() {
        let mut c = Clock::new(Mode::Virtual);
        let real = Instant::now();
        let t0 = c.now();
        let u0 = c.unix();
        c.sleep(Duration::from_secs(30));
        c.sleep_until(c.now() + 15.0);
        assert!(real.elapsed() < Duration::from_millis(500));
        assert!(c.now() - t0 >= 45.0);
        assert!((c.unix() - u0 - (c.now() - t0)).abs() < 0.01);
    }

    #[test]
    fn excluded_host_time_does_not_reach_virtual_time() {
        let mut c = Clock::new(Mode::Virtual);
        let t0 = c.now();
        let busy = Instant::now();
        std::thread::sleep(Duration::from_millis(30));
        c.exclude(busy.elapsed());
        assert!(c.now() - t0 < 0.01);
        let mut r = Clock::new(Mode::Real);
        r.exclude(Duration::from_secs(5));
        assert_eq!(r.skipped(), 0.0);
    }

    #[test]
    fn real_sleep_waits_and_keeps_system_time() {
        let mut c = Clock::new(Mode::Real);
        let real = Instant::now();
        c.sleep(Duration::from_millis(20));
        assert!(real.elapsed() >= Duration::from_millis(20));
        assert!(c.now() >= 0.02);
        assert_eq!(c.skipped(), 0.0);
        assert!((c.unix() - system_unix()).abs() < 0.5);
    }

    #[test]
    fn switching_to_virtual_keeps_time_continuous() {
        let mut c = Clock::new(Mode::Real);
        let before = (c.now(), c.unix());
        c.set_mode(Mode::Virtual);
        assert!(c.now() >= before.0);
        assert!((c.unix() - before.1).abs() < 0.5);
        c.sleep(Duration::from_secs(3600));
        assert!(c.unix() - before.1 >= 3600.0);
    }

    fn words(v: f64) -> [u32; 2] {
        let b = v.to_bits();
        [b as u32, (b >> 32) as u32]
    }

    fn fire_order(mode: Mode, scale: f64) -> (Vec<u32>, Vec<u32>, f64, Duration) {
        let mut b = crate::testbench::Bench::new();
        set_mode(mode);
        let log = b.class_msg("NSMutableArray", "new", &[]);
        let add = crate::objc::sel(&mut b.m, "addObject:");
        let timer = |b: &mut crate::testbench::Bench, secs: f64| {
            let [lo, hi] = words(secs * scale);
            b.class_msg("NSTimer", "scheduledTimerWithTimeInterval:target:selector:userInfo:repeats:", &[lo, hi, log, add, 0, 0])
        };
        let delayed = b.string("delayed");
        let late = timer(&mut b, 0.3);
        let [lo, hi] = words(0.25 * scale);
        b.msg(log, "performSelector:withObject:afterDelay:", &[add, delayed, lo, hi]);
        let first = timer(&mut b, 0.1);
        let second = timer(&mut b, 0.2);
        let v0 = b.now_seconds();
        let real = Instant::now();
        let [lo, hi] = words(0.4 * scale);
        let until = b.class_msg("NSDate", "dateWithTimeIntervalSinceNow:", &[lo, hi]);
        let rl = b.class_msg("NSRunLoop", "currentRunLoop", &[]);
        b.msg(rl, "runUntilDate:", &[until]);
        let took = real.elapsed();
        let advanced = b.now_seconds() - v0;
        let n = b.msg(log, "count", &[]);
        let fired = (0..n).map(|i| b.msg(log, "objectAtIndex:", &[i])).collect();
        set_mode(Mode::Real);
        (fired, vec![first, second, delayed, late], advanced, took)
    }

    #[test]
    fn virtual_timers_fire_in_order_without_waiting() {
        let (fired, expected, advanced, took) = fire_order(Mode::Virtual, 100.0);
        assert_eq!(fired, expected);
        assert!(advanced >= 40.0, "virtual time advanced {advanced}");
        assert!(took < Duration::from_secs(5), "took {took:?}");
    }

    #[test]
    fn real_timers_fire_in_order_in_real_time() {
        let (fired, expected, advanced, took) = fire_order(Mode::Real, 2.0);
        assert_eq!(fired, expected);
        assert!(advanced >= 0.8);
        assert!(took >= Duration::from_millis(795), "took {took:?}");
    }

    #[test]
    fn virtual_sleep_and_absolute_time_agree() {
        let mut b = crate::testbench::Bench::new();
        set_mode(Mode::Virtual);
        let real = Instant::now();
        let (lo0, hi0) = b.call("_mach_absolute_time", &[]);
        b.call("_usleep", &[900_000]);
        b.call("_sleep", &[20]);
        let (lo1, hi1) = b.call("_mach_absolute_time", &[]);
        let t0 = (hi0 as u64) << 32 | lo0 as u64;
        let t1 = (hi1 as u64) << 32 | lo1 as u64;
        set_mode(Mode::Real);
        assert!(t1 - t0 >= 20_900_000_000, "{}", t1 - t0);
        assert!(real.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn restored_time_is_exact() {
        let mut c = Clock::new(Mode::Virtual);
        c.sleep(Duration::from_secs(100));
        let u = c.unix();
        c.set_now(40.0);
        assert!((c.now() - 40.0).abs() < 0.01);
        assert!((c.unix() - u).abs() < 0.01);
    }
}

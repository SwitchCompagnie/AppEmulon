use crate::Machine;

fn waiting(m: &Machine, id: u32) -> Option<&str> {
    m.threads.waiting.get(&id).map(|s| s.as_str())
}

fn thread_line(m: &Machine, name: &str, regs: &[u32; 16], state: String) -> String {
    format!("[diag]   {name}: {state}; pc in {}, lr in {}{}\n", m.dyld.describe_addr(regs[15]), m.dyld.describe_addr(regs[14]), m.frame_chain(regs[7]))
}

pub fn report(m: &Machine) -> String {
    let now = m.now_seconds();
    let mut s = format!("[diag] report at t={now:.1}s frames={}\n", m.options.frames_presented);
    s.push_str(&format!("[diag] last {} host calls (oldest first):\n", m.options.recent.len()));
    for (n, lr, tid) in &m.options.recent {
        let name = m.dyld.host_fns.get(*n as usize).map(|e| e.name.as_str()).unwrap_or("?");
        let who = if *tid == 0 { "main".to_string() } else { format!("T{tid}") };
        s.push_str(&format!("[diag]   {who} {name} <- {}\n", m.dyld.describe_addr(*lr)));
    }
    s.push_str("[diag] threads:\n");
    let current = m.threads.current;
    let main_regs = match (current, &m.threads.main_state) {
        (Some(_), Some(st)) => st.regs,
        _ => m.cpu.save().regs,
    };
    let mut main_state = waiting(m, 0).map(|w| format!("waiting on {w}")).unwrap_or_else(|| if current.is_none() { "running".into() } else { "preempted".into() });
    if m.threads.main_suspended > 0 {
        main_state.push_str(" (suspended)");
    }
    s.push_str(&thread_line(m, "main", &main_regs, main_state));
    for (i, t) in m.threads.list.iter().enumerate() {
        if !t.started || t.finished {
            continue;
        }
        let regs = if current == Some(i) { m.cpu.save().regs } else { t.state.regs };
        let mut state = match (waiting(m, t.id), t.wake_at) {
            _ if t.pooled => "idle in the dispatch thread pool".into(),
            (Some(w), _) => format!("waiting on {w}"),
            (None, Some(at)) if at > now => format!("sleeping until t={at:.2}s"),
            _ if current == Some(i) => "running".into(),
            _ => "runnable".into(),
        };
        if t.suspended > 0 {
            state.push_str(" (suspended)");
        }
        s.push_str(&thread_line(m, &format!("T{}", t.id), &regs, state));
    }
    let bt = m.guest_backtrace();
    if !bt.is_empty() {
        s.push_str("[diag] backtrace of the thread that was running:\n");
        for line in bt.lines() {
            s.push_str(&format!("[diag]   {}\n", line.trim_start_matches("appemulon:").trim()));
        }
    }
    s.push_str(&format!("[diag] clock: {:.1}s emulated, {:.1}s of waiting skipped\n", now, crate::clock::skipped()));
    s
}

pub fn check_time_limit(m: &mut Machine) {
    let Some(limit) = m.options.exit_after else {
        return;
    };
    if m.script_time().unwrap_or_else(|| m.now_seconds()) < limit {
        return;
    }
    m.options.exit_after = None;
    stop(m, &format!("stopped after {limit} s of emulated time"));
}

pub fn stop(m: &mut Machine, why: &str) -> ! {
    crate::libc::write_stderr(format!("[diag] {why}\n").as_bytes());
    crate::libc::stdio::flush_all(m);
    m.report_end();
    std::process::exit(0);
}

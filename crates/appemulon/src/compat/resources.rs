const MIN_RUN_JOBS: usize = 2;
const MAX_RUN_JOBS: usize = 12;
const THREADS_PER_RUN: usize = 3;
const COMMIT_PER_RUN: u64 = 1536 << 20;
const COMMIT_RESERVE: u64 = 1 << 30;

pub fn run_jobs_for(threads: usize, free_commit: Option<u64>) -> usize {
    let by_cpu = threads / THREADS_PER_RUN;
    let by_memory = free_commit.map(|f| (f.saturating_sub(COMMIT_RESERVE) / COMMIT_PER_RUN) as usize).unwrap_or(usize::MAX);
    by_cpu.min(by_memory).clamp(MIN_RUN_JOBS, MAX_RUN_JOBS)
}

pub fn default_run_jobs() -> usize {
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    run_jobs_for(threads, free_commit())
}

#[cfg(windows)]
#[repr(C)]
struct MemoryStatusEx {
    length: u32,
    memory_load: u32,
    total_phys: u64,
    avail_phys: u64,
    total_page_file: u64,
    avail_page_file: u64,
    total_virtual: u64,
    avail_virtual: u64,
    avail_extended_virtual: u64,
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusEx) -> i32;
}

#[cfg(windows)]
pub fn free_commit() -> Option<u64> {
    let mut s = MemoryStatusEx {
        length: std::mem::size_of::<MemoryStatusEx>() as u32,
        memory_load: 0,
        total_phys: 0,
        avail_phys: 0,
        total_page_file: 0,
        avail_page_file: 0,
        total_virtual: 0,
        avail_virtual: 0,
        avail_extended_virtual: 0,
    };
    let ok = unsafe { GlobalMemoryStatusEx(&mut s) };
    (ok != 0).then_some(s.avail_page_file)
}

#[cfg(not(windows))]
pub fn free_commit() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_run_jobs_from_threads_and_free_memory() {
        assert_eq!(run_jobs_for(1, None), MIN_RUN_JOBS);
        assert_eq!(run_jobs_for(32, None), 10);
        assert_eq!(run_jobs_for(128, None), MAX_RUN_JOBS);
        assert_eq!(run_jobs_for(32, Some(8 << 30)), 4);
        assert_eq!(run_jobs_for(32, Some(64 << 30)), 10);
        assert_eq!(run_jobs_for(32, Some(1 << 30)), MIN_RUN_JOBS);
        assert!(free_commit().is_none_or(|f| f > 0));
    }
}

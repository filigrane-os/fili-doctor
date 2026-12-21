// The calls into libc that have no safe Rust API: the only module of the library with unsafe code (lib.rs opts it in),
// each block with the reason it is sound. Everything else uses the safe functions below.
use std::ffi::CStr;

/// The real user id of the process.
pub fn uid() -> u32 {
    // SAFETY: getuid takes no argument, cannot fail and touches no memory of ours
    unsafe { libc::getuid() }
}

/// Sends `signal` to the process `pid` (ignored when the pid does not fit a `pid_t`).
pub fn kill(pid: u32, signal: i32) {
    let Ok(pid) = libc::pid_t::try_from(pid) else { return };
    // SAFETY: kill takes plain integers and touches no memory of ours
    unsafe { libc::kill(pid, signal) };
}

/// Whether this process may access `path` with `mode` (`libc::R_OK`, `W_OK`…).
pub fn access(path: &CStr, mode: i32) -> bool {
    // SAFETY: `path` is a NUL-terminated string alive for the call; access only reads it
    unsafe { libc::access(path.as_ptr(), mode) == 0 }
}

/// Clock ticks per second (the unit of the times in /proc/<pid>/stat), at least 1.
pub fn clock_ticks() -> i64 {
    // SAFETY: sysconf takes a plain integer; it returns -1 for an unknown name, which max() turns into 1
    unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1)
}

/// `secs` (seconds since the epoch) in the local time zone: year, month (1-12), day, hours, minutes, seconds (the epoch
/// itself when the C library cannot convert it).
pub fn local_time(secs: i64) -> [i32; 6] {
    // SAFETY: libc::tm is plain old data (integers and a pointer), for which all zeroes is a valid value
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers come from references to live locals; localtime_r only writes into `tm`
    unsafe { libc::localtime_r(&raw const secs, &raw mut tm) };
    [tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec]
}

/// The seconds since the epoch of a local date and time (month 0-11 as in C, daylight saving time guessed by the C
/// library), -1 when it cannot be represented.
pub fn mktime(year: i32, month0: i32, day: i32, hour: i32, min: i32, sec: i32) -> i64 {
    // SAFETY: libc::tm is plain old data, for which all zeroes is a valid value
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = year - 1900;
    tm.tm_mon = month0;
    tm.tm_mday = day;
    tm.tm_hour = hour;
    tm.tm_min = min;
    tm.tm_sec = sec;
    tm.tm_isdst = -1;
    // SAFETY: the pointer comes from a reference to a live local; mktime reads and normalises it
    unsafe { libc::mktime(&raw mut tm) }
}

/// Restores the default action of SIGPIPE (Rust ignores it), so that `fili-doctor check | head` ends quietly.
pub fn default_sigpipe() {
    // SAFETY: called at start, before any thread; SIG_DFL is a valid disposition
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
}

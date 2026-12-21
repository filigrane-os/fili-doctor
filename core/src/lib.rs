//! Synoptique (fili-doctor) without Qt: what the sound stack looks like (pw.rs, stack.rs), the diagram and the findings
//! that follow from it (sound.rs, a pure function so that recorded graphs can be tested), and the actions that repair
//! (actions.rs). Used by `fili-doctor` (main.rs) and by the window (the crate above).
pub mod actions;
pub mod bluetooth;
pub mod calls;
pub mod dbus;
pub mod history;
pub mod model;
pub mod monitor;
pub mod power;
pub mod printing;
pub mod pw;
pub mod sound;
pub mod stack;
// The libc calls without a safe wrapper: the only unsafe code of the library
#[allow(unsafe_code)]
pub mod sys;
pub mod syslog;
pub mod wifi;

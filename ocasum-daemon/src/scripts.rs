use ocasum_core::config::{Config, SwitchSource, ThemeMode, update_daemon_status};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use windows_sys::Win32::System::Threading::WaitForSingleObject;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WAIT_TIMEOUT: u32 = 0x0000_0102;
const MAX_RECORDED_SCRIPT_ERRORS: usize = 20;
const MAX_CONCURRENT_SCRIPTS: usize = 8;

static ACTIVE_SCRIPT_WORKERS: AtomicUsize = AtomicUsize::new(0);

struct WorkerSlot;

impl Drop for WorkerSlot {
    fn drop(&mut self) {
        ACTIVE_SCRIPT_WORKERS.fetch_sub(1, Ordering::Relaxed);
    }
}

fn record_script_error(msg: String) {
    tracing::warn!(error = %msg, "custom script failure");
    let _ = update_daemon_status(env!("OCASUM_VERSION"), |st| {
        st.last_script_errors.push(msg);
        if st.last_script_errors.len() > MAX_RECORDED_SCRIPT_ERRORS {
            let overflow = st.last_script_errors.len() - MAX_RECORDED_SCRIPT_ERRORS;
            st.last_script_errors.drain(0..overflow);
        }
    });
}

pub fn run_custom_scripts(mode: ThemeMode, cfg: &Config, source: SwitchSource) {
    if !cfg.scripts_enabled {
        return;
    }
    for s in &cfg.scripts {
        if !s.enabled || s.command.trim().is_empty() {
            continue;
        }
        if !s.allowed_sources.is_empty() && !s.allowed_sources.contains(&source) {
            continue;
        }
        if ACTIVE_SCRIPT_WORKERS.load(Ordering::Relaxed) >= MAX_CONCURRENT_SCRIPTS {
            record_script_error(format!("{}: skipped (max concurrent scripts reached)", s.name));
            continue;
        }
        let args = match mode {
            ThemeMode::Light => &s.args_light,
            ThemeMode::Dark => &s.args_dark,
        };
        let mut cmd = Command::new(&s.command);
        cmd.args(args).creation_flags(CREATE_NO_WINDOW);
        if !s.working_directory.trim().is_empty() {
            cmd.current_dir(&s.working_directory);
        }
        let name = if s.name.trim().is_empty() {
            s.command.clone()
        } else {
            s.name.clone()
        };
        let timeout_secs = if s.timeout_secs == 0 {
            30
        } else {
            s.timeout_secs
        };
        match cmd.spawn() {
            Ok(mut child) => {
                ACTIVE_SCRIPT_WORKERS.fetch_add(1, Ordering::Relaxed);
                thread::spawn(move || {
                    let _slot = WorkerSlot;
                    let timeout_ms = timeout_secs.saturating_mul(1000);
                    let wait_res = unsafe { WaitForSingleObject(child.as_raw_handle(), timeout_ms) };
                    if wait_res == WAIT_TIMEOUT {
                        let _ = child.kill();
                        let _ = child.wait();
                        record_script_error(format!("{name}: timed out after {timeout_secs}s"));
                        return;
                    }
                    match child.wait() {
                        Ok(status) => {
                            if !status.success() {
                                let code = status
                                    .code()
                                    .map(|c| c.to_string())
                                    .unwrap_or_else(|| String::from("unknown"));
                                record_script_error(format!("{name}: exited with code {code}"));
                            }
                        }
                        Err(e) => record_script_error(format!("{name}: wait error: {e}")),
                    }
                });
            }
            Err(e) => record_script_error(format!("{name}: spawn failed: {e}")),
        }
    }
}

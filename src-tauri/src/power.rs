use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PowerAction {
    Shutdown,
    Sleep,
    Restart,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionReceipt {
    pub action: PowerAction,
    pub force: bool,
    pub command: String,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub verified_at_epoch_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionError {
    pub action: PowerAction,
    pub force: bool,
    pub command: String,
    pub exit_code: Option<i32>,
    pub message: String,
}

pub trait PowerExecutor: Send + Sync {
    fn execute(&self, action: PowerAction, force: bool) -> Result<ExecutionReceipt, ExecutionError>;
    fn cancel_os_shutdown(&self) -> Result<(), String>;
}

/// Build arguments for Windows `shutdown.exe`.
/// Non-forced is the default: `/f` is ONLY appended when `force == true`.
pub fn shutdown_args(action: PowerAction, force: bool) -> Option<Vec<&'static str>> {
    match action {
        PowerAction::Shutdown => {
            let mut args = vec!["/s", "/t", "0"];
            if force {
                args.push("/f");
            }
            Some(args)
        }
        PowerAction::Restart => {
            let mut args = vec!["/r", "/t", "0"];
            if force {
                args.push("/f");
            }
            Some(args)
        }
        PowerAction::Sleep => None,
    }
}

pub struct WindowsPowerExecutor;

#[cfg(windows)]
#[repr(C)]
struct DeviceNotifySubscribeParameters {
    callback: unsafe extern "system" fn(
        *mut std::ffi::c_void,
        u32,
        *mut std::ffi::c_void,
    ) -> u32,
    context: *mut std::ffi::c_void,
}

#[cfg(windows)]
const DEVICE_NOTIFY_CALLBACK: u32 = 2;
#[cfg(windows)]
const PBT_APMRESUMESUSPEND: u32 = 0x0007;
#[cfg(windows)]
const PBT_APMRESUMEAUTOMATIC: u32 = 0x0012;

#[cfg(windows)]
#[link(name = "PowrProf")]
extern "system" {
    fn SetSuspendState(bHibernate: u8, bForce: u8, bWakeupEventsDisabled: u8) -> u8;
    fn PowerRegisterSuspendResumeNotification(
        flags: u32,
        recipient: *const DeviceNotifySubscribeParameters,
        registration_handle: *mut *mut std::ffi::c_void,
    ) -> u32;
    fn PowerUnregisterSuspendResumeNotification(registration_handle: *mut std::ffi::c_void) -> u32;
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetLastError() -> u32;
    fn QueryUnbiasedInterruptTime(unbiased_time: *mut u64) -> i32;
}

/// Returns OS unbiased interrupt time in milliseconds (advances ONLY while OS is awake;
/// pauses during S0ix Modern Standby, S3 Sleep, and S4 Hibernate).
pub fn query_unbiased_interrupt_ms() -> Option<u64> {
    #[cfg(windows)]
    {
        let mut ticks_100ns: u64 = 0;
        let ok = unsafe { QueryUnbiasedInterruptTime(&mut ticks_100ns) };
        if ok != 0 {
            Some(ticks_100ns / 10_000)
        } else {
            None
        }
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Pure predicate used by the 250ms ticker to separate real OS sleep/hibernate/stalls
/// from pure forward/backward NTP clock jumps (where mono_delta_ms ~ 250ms and no power event fired).
pub fn detect_ticker_resume_or_stall(
    os_power_event: bool,
    mono_delta_ms: i64,
    unbiased_delta_ms: Option<i64>,
) -> bool {
    if os_power_event {
        return true;
    }
    if mono_delta_ms > 5_000 {
        return true;
    }
    if let Some(unbiased_ms) = unbiased_delta_ms {
        if mono_delta_ms - unbiased_ms > 5_000 {
            return true;
        }
    }
    false
}

#[cfg(windows)]
unsafe extern "system" fn suspend_resume_callback(
    context: *mut std::ffi::c_void,
    event_type: u32,
    _setting: *mut std::ffi::c_void,
) -> u32 {
    if !context.is_null()
        && (event_type == PBT_APMRESUMEAUTOMATIC || event_type == PBT_APMRESUMESUSPEND)
    {
        let flag = &*(context as *const AtomicBool);
        flag.store(true, Ordering::Release);
    }
    0
}

/// RAII Win32 suspend/resume notification watcher (covers S0ix, S3, and S4 Hibernate;
/// never fires on NTP or manual system clock jumps).
pub struct SuspendResumeWatcher {
    #[cfg(windows)]
    handle: *mut std::ffi::c_void,
    #[cfg(windows)]
    ctx_ptr: *const AtomicBool,
    resumed_flag: Arc<AtomicBool>,
}

// Safety: handle is unregistered once on Drop; ctx_ptr points to an Arc<AtomicBool>
// reclaimed only after PowerUnregisterSuspendResumeNotification completes.
unsafe impl Send for SuspendResumeWatcher {}
unsafe impl Sync for SuspendResumeWatcher {}

impl SuspendResumeWatcher {
    pub fn register() -> Result<Self, u32> {
        let flag = Arc::new(AtomicBool::new(false));
        #[cfg(windows)]
        {
            let ctx_ptr = Arc::into_raw(Arc::clone(&flag));
            let params = DeviceNotifySubscribeParameters {
                callback: suspend_resume_callback,
                context: ctx_ptr as *mut std::ffi::c_void,
            };
            let mut handle: *mut std::ffi::c_void = std::ptr::null_mut();
            let err = unsafe {
                PowerRegisterSuspendResumeNotification(
                    DEVICE_NOTIFY_CALLBACK,
                    &params as *const DeviceNotifySubscribeParameters,
                    &mut handle as *mut *mut std::ffi::c_void,
                )
            };
            if err != 0 {
                unsafe {
                    let _ = Arc::from_raw(ctx_ptr);
                }
                return Err(err);
            }
            Ok(Self {
                handle,
                ctx_ptr,
                resumed_flag: flag,
            })
        }
        #[cfg(not(windows))]
        {
            Ok(Self { resumed_flag: flag })
        }
    }

    pub fn take_resumed(&self) -> bool {
        self.resumed_flag.swap(false, Ordering::AcqRel)
    }
}

impl Drop for SuspendResumeWatcher {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            if !self.handle.is_null() {
                let _ = PowerUnregisterSuspendResumeNotification(self.handle);
                self.handle = std::ptr::null_mut();
            }
            if !self.ctx_ptr.is_null() {
                let _ = Arc::from_raw(self.ctx_ptr);
                self.ctx_ptr = std::ptr::null();
            }
        }
    }
}

impl PowerExecutor for WindowsPowerExecutor {
    fn execute(&self, action: PowerAction, force: bool) -> Result<ExecutionReceipt, ExecutionError> {
        match action {
            PowerAction::Shutdown | PowerAction::Restart => {
                let args = shutdown_args(action, force).unwrap_or_default();
                let cmd_display = format!("shutdown.exe {}", args.join(" "));

                let mut cmd = Command::new("shutdown.exe");
                cmd.args(&args);
                #[cfg(windows)]
                cmd.creation_flags(CREATE_NO_WINDOW);

                let output = cmd.output().map_err(|e| ExecutionError {
                    action,
                    force,
                    command: cmd_display.clone(),
                    exit_code: None,
                    message: format!("Failed to spawn shutdown.exe: {}", e),
                })?;

                let exit_code = output.status.code().unwrap_or(-1);
                let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

                if output.status.success() {
                    Ok(ExecutionReceipt {
                        action,
                        force,
                        command: cmd_display,
                        exit_code,
                        stdout,
                        stderr,
                        verified_at_epoch_ms: Utc::now().timestamp_millis(),
                    })
                } else {
                    let detail = if !stderr.is_empty() {
                        stderr
                    } else if !stdout.is_empty() {
                        stdout
                    } else {
                        format!("OS command exited with code {}", exit_code)
                    };
                    Err(ExecutionError {
                        action,
                        force,
                        command: cmd_display,
                        exit_code: Some(exit_code),
                        message: detail,
                    })
                }
            }
            PowerAction::Sleep => {
                // Per ADR-001: always pass bForce = 0 unconditionally for SetSuspendState.
                let cmd_display =
                    "PowrProf.dll::SetSuspendState(hibernate=0, force=0, wakeup_disabled=0)"
                        .to_string();
                #[cfg(windows)]
                {
                    let ok = unsafe { SetSuspendState(0, 0, 0) };
                    if ok != 0 {
                        Ok(ExecutionReceipt {
                            action,
                            force: false,
                            command: cmd_display,
                            exit_code: 0,
                            stdout: String::new(),
                            stderr: String::new(),
                            verified_at_epoch_ms: Utc::now().timestamp_millis(),
                        })
                    } else {
                        let win_err = unsafe { GetLastError() };
                        Err(ExecutionError {
                            action,
                            force: false,
                            command: cmd_display,
                            exit_code: Some(win_err as i32),
                            message: format!("SetSuspendState failed with Win32 error {}", win_err),
                        })
                    }
                }
                #[cfg(not(windows))]
                {
                    Err(ExecutionError {
                        action,
                        force: false,
                        command: cmd_display,
                        exit_code: None,
                        message: "Sleep is only supported on Windows".to_string(),
                    })
                }
            }
        }
    }

    fn cancel_os_shutdown(&self) -> Result<(), String> {
        let mut cmd = Command::new("shutdown.exe");
        cmd.arg("/a");
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let output = cmd
            .output()
            .map_err(|e| format!("Failed to spawn shutdown.exe /a: {}", e))?;

        let code = output.status.code().unwrap_or(-1);
        // 0 = aborted successfully, 1116 = no system shutdown was in progress
        if output.status.success() || code == 1116 {
            Ok(())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            Err(if stderr.is_empty() {
                format!("shutdown /a failed with code {}", code)
            } else {
                stderr
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t07_non_forced_default_omits_force_flag() {
        assert_eq!(
            shutdown_args(PowerAction::Shutdown, false),
            Some(vec!["/s", "/t", "0"])
        );
        assert_eq!(
            shutdown_args(PowerAction::Shutdown, true),
            Some(vec!["/s", "/t", "0", "/f"])
        );
        assert_eq!(
            shutdown_args(PowerAction::Restart, false),
            Some(vec!["/r", "/t", "0"])
        );
        assert_eq!(
            shutdown_args(PowerAction::Restart, true),
            Some(vec!["/r", "/t", "0", "/f"])
        );
        assert_eq!(shutdown_args(PowerAction::Sleep, false), None);
    }
}

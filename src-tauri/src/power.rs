use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::process::Command;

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
#[link(name = "PowrProf")]
extern "system" {
    fn SetSuspendState(bHibernate: u8, bForce: u8, bWakeupEventsDisabled: u8) -> u8;
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn GetLastError() -> u32;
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
                let cmd_display = format!(
                    "PowrProf.dll::SetSuspendState(hibernate=0, force={}, wakeup_disabled=0)",
                    if force { 1 } else { 0 }
                );
                #[cfg(windows)]
                {
                    let ok = unsafe { SetSuspendState(0, if force { 1 } else { 0 }, 0) };
                    if ok != 0 {
                        Ok(ExecutionReceipt {
                            action,
                            force,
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
                            force,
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
                        force,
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

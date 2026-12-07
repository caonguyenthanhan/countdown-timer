use crate::persistence::{
    sanitize_preferences, PersistedSession, PersistenceStore, Preferences, SessionRecovery,
};
use crate::power::{ExecutionError, ExecutionReceipt, PowerAction};
use chrono::{Local, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

const CLOCK_JUMP_THRESHOLD_MS: i64 = 5_000;
const RESUME_GRACE_SECONDS: u64 = 30;
const MAX_DURATION_SECONDS: u64 = 24 * 60 * 60; // 24h cap

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimerStatus {
    Idle,
    Scheduled,
    PreWarning,
    Executing,
    Executed,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleMode {
    Duration,
    ExactTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeKind {
    ClockAdjusted,
    SleepResumeDetected,
    RecoveredFromUnexpectedExit,
    ExecutionVerified,
    ExecutionFailed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notice {
    pub kind: NoticeKind,
    pub detail: Option<String>,
    pub at_epoch_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimerSnapshot {
    pub status: TimerStatus,
    pub action: PowerAction,
    pub mode: Option<ScheduleMode>,
    pub force: bool,
    pub remaining_ms: u64,
    pub total_ms: u64,
    pub target_epoch_ms: Option<i64>,
    pub warning_seconds: u64,
    pub notice: Option<Notice>,
    pub last_receipt: Option<ExecutionReceipt>,
    pub last_error: Option<ExecutionError>,
    pub preferences: Preferences,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TickEffect {
    None,
    StateChanged,
    EnteredPreWarning,
    TriggerExecution {
        generation: u64,
        action: PowerAction,
        force: bool,
    },
}

pub struct TimerEngine {
    status: TimerStatus,
    action: PowerAction,
    mode: Option<ScheduleMode>,
    force: bool,
    total_ms: u64,
    remaining_ms: u64,
    target_epoch_ms: Option<i64>,
    mono_deadline: Option<Instant>,
    last_mono: Instant,
    last_wall_ms: i64,
    exec_generation: u64,
    notice: Option<Notice>,
    last_receipt: Option<ExecutionReceipt>,
    last_error: Option<ExecutionError>,
    preferences: Preferences,
    store: PersistenceStore,
}

impl TimerEngine {
    pub fn new(store: PersistenceStore) -> Self {
        let preferences = store.load_preferences();
        let stale = store.recover_stale_session();
        let now_wall = Utc::now().timestamp_millis();

        let notice = match stale {
            SessionRecovery::None => None,
            SessionRecovery::Valid(s) => Some(Notice {
                kind: NoticeKind::RecoveredFromUnexpectedExit,
                detail: Some(format!("{:?}", s.action)),
                at_epoch_ms: now_wall,
            }),
            SessionRecovery::Corrupt => Some(Notice {
                kind: NoticeKind::RecoveredFromUnexpectedExit,
                detail: Some("corrupt_session".to_string()),
                at_epoch_ms: now_wall,
            }),
        };

        Self {
            status: TimerStatus::Idle,
            action: PowerAction::Shutdown,
            mode: None,
            force: preferences.force_shutdown,
            total_ms: 0,
            remaining_ms: 0,
            target_epoch_ms: None,
            mono_deadline: None,
            last_mono: Instant::now(),
            last_wall_ms: now_wall,
            exec_generation: 0,
            notice,
            last_receipt: None,
            last_error: None,
            preferences,
            store,
        }
    }

    pub fn snapshot(&self) -> TimerSnapshot {
        TimerSnapshot {
            status: self.status,
            action: self.action,
            mode: self.mode,
            force: self.force,
            remaining_ms: self.remaining_ms,
            total_ms: self.total_ms,
            target_epoch_ms: self.target_epoch_ms,
            warning_seconds: self.preferences.warning_seconds,
            notice: self.notice.clone(),
            last_receipt: self.last_receipt.clone(),
            last_error: self.last_error.clone(),
            preferences: self.preferences.clone(),
        }
    }

    pub fn is_active(&self) -> bool {
        matches!(self.status, TimerStatus::Scheduled | TimerStatus::PreWarning)
    }

    pub fn status(&self) -> TimerStatus {
        self.status
    }

    pub fn is_busy_status(status: TimerStatus) -> bool {
        matches!(
            status,
            TimerStatus::Scheduled | TimerStatus::PreWarning | TimerStatus::Executing
        )
    }

    pub fn is_busy(&self) -> bool {
        Self::is_busy_status(self.status)
    }

    pub fn preferences(&self) -> &Preferences {
        &self.preferences
    }

    pub fn is_portable(&self) -> bool {
        self.store.is_portable()
    }

    pub fn data_dir(&self) -> &std::path::Path {
        self.store.data_dir()
    }

    pub fn wipe_all_data(&mut self) -> Result<(), String> {
        self.store.wipe_all_data()
    }

    pub fn update_preferences(&mut self, prefs: Preferences) -> Result<TimerSnapshot, String> {
        let prefs = sanitize_preferences(prefs);
        self.store.save_preferences(&prefs)?;
        self.preferences = prefs;
        if self.status == TimerStatus::Idle {
            self.force = self.preferences.force_shutdown;
        }
        Ok(self.snapshot())
    }

    pub fn dismiss_notice(&mut self) -> TimerSnapshot {
        self.notice = None;
        if matches!(self.status, TimerStatus::Executed | TimerStatus::Failed) {
            self.status = TimerStatus::Idle;
        }
        self.snapshot()
    }

    pub fn schedule_duration(
        &mut self,
        action: PowerAction,
        duration_seconds: u64,
        force: Option<bool>,
    ) -> Result<TimerSnapshot, String> {
        self.schedule_duration_at(
            action,
            duration_seconds,
            force,
            Instant::now(),
            Utc::now().timestamp_millis(),
        )
    }

    pub fn schedule_duration_at(
        &mut self,
        action: PowerAction,
        duration_seconds: u64,
        force: Option<bool>,
        now_mono: Instant,
        now_wall_ms: i64,
    ) -> Result<TimerSnapshot, String> {
        if duration_seconds == 0 || duration_seconds > MAX_DURATION_SECONDS {
            return Err("Duration must be between 1 second and 24 hours".to_string());
        }
        if self.status == TimerStatus::Executing {
            return Err("Cannot schedule while a power action is executing".to_string());
        }
        if self.is_active() {
            return Err(
                "An active schedule is already running. Cancel it before scheduling a new one."
                    .to_string(),
            );
        }

        let effective_force = force.unwrap_or(self.preferences.force_shutdown);
        let dur_ms = duration_seconds * 1000;
        let target_epoch_ms = now_wall_ms + dur_ms as i64;

        self.action = action;
        self.mode = Some(ScheduleMode::Duration);
        self.force = effective_force;
        self.total_ms = dur_ms;
        self.remaining_ms = dur_ms;
        self.target_epoch_ms = Some(target_epoch_ms);
        self.mono_deadline = Some(now_mono + Duration::from_millis(dur_ms));
        self.last_mono = now_mono;
        self.last_wall_ms = now_wall_ms;
        self.notice = None;
        self.last_receipt = None;
        self.last_error = None;

        self.status = if duration_seconds <= self.preferences.warning_seconds {
            TimerStatus::PreWarning
        } else {
            TimerStatus::Scheduled
        };

        let _ = self.store.save_session(&PersistedSession {
            action,
            mode: "duration".to_string(),
            target_epoch_ms,
            force: effective_force,
            saved_at_epoch_ms: now_wall_ms,
        });

        Ok(self.snapshot())
    }

    pub fn schedule_exact_time(
        &mut self,
        action: PowerAction,
        hour: u32,
        minute: u32,
        force: Option<bool>,
    ) -> Result<TimerSnapshot, String> {
        if hour > 23 || minute > 59 {
            return Err("Invalid time: hour must be 0-23 and minute 0-59".to_string());
        }
        let now_local = Local::now();
        let today = now_local.date_naive();
        let naive_target = today
            .and_hms_opt(hour, minute, 0)
            .ok_or_else(|| "Invalid local time".to_string())?;

        let mut target_local = Local
            .from_local_datetime(&naive_target)
            .single()
            .ok_or_else(|| "Ambiguous local time".to_string())?;

        if target_local <= now_local {
            target_local = target_local + chrono::Duration::days(1);
        }

        let target_epoch_ms = target_local.timestamp_millis();
        self.schedule_exact_epoch_at(
            action,
            target_epoch_ms,
            force,
            Instant::now(),
            Utc::now().timestamp_millis(),
        )
    }

    pub fn schedule_exact_epoch_at(
        &mut self,
        action: PowerAction,
        target_epoch_ms: i64,
        force: Option<bool>,
        now_mono: Instant,
        now_wall_ms: i64,
    ) -> Result<TimerSnapshot, String> {
        if target_epoch_ms <= now_wall_ms {
            return Err("Target time must be in the future".to_string());
        }
        let delta_ms = (target_epoch_ms - now_wall_ms) as u64;
        if delta_ms > MAX_DURATION_SECONDS * 1000 {
            return Err("Target time cannot exceed 24 hours from now".to_string());
        }
        if self.status == TimerStatus::Executing {
            return Err("Cannot schedule while a power action is executing".to_string());
        }
        if self.is_active() {
            return Err(
                "An active schedule is already running. Cancel it before scheduling a new one."
                    .to_string(),
            );
        }

        let effective_force = force.unwrap_or(self.preferences.force_shutdown);
        self.action = action;
        self.mode = Some(ScheduleMode::ExactTime);
        self.force = effective_force;
        self.total_ms = delta_ms;
        self.remaining_ms = delta_ms;
        self.target_epoch_ms = Some(target_epoch_ms);
        self.mono_deadline = Some(now_mono + Duration::from_millis(delta_ms));
        self.last_mono = now_mono;
        self.last_wall_ms = now_wall_ms;
        self.notice = None;
        self.last_receipt = None;
        self.last_error = None;

        self.status = if delta_ms <= self.preferences.warning_seconds * 1000 {
            TimerStatus::PreWarning
        } else {
            TimerStatus::Scheduled
        };

        let _ = self.store.save_session(&PersistedSession {
            action,
            mode: "exact_time".to_string(),
            target_epoch_ms,
            force: effective_force,
            saved_at_epoch_ms: now_wall_ms,
        });

        Ok(self.snapshot())
    }

    pub fn add_time(&mut self, extra_seconds: u64) -> Result<TimerSnapshot, String> {
        self.add_time_at(extra_seconds, Instant::now(), Utc::now().timestamp_millis())
    }

    pub fn add_time_at(
        &mut self,
        extra_seconds: u64,
        now_mono: Instant,
        now_wall_ms: i64,
    ) -> Result<TimerSnapshot, String> {
        if !self.is_active() {
            return Err("No active timer to extend".to_string());
        }
        if extra_seconds == 0 {
            return Err("Extra duration must be positive".to_string());
        }
        let add_ms = extra_seconds * 1000;
        let new_remaining = (self.remaining_ms + add_ms).min(MAX_DURATION_SECONDS * 1000);
        self.remaining_ms = new_remaining;
        self.total_ms = self.total_ms.max(new_remaining);
        self.mono_deadline = Some(now_mono + Duration::from_millis(new_remaining));
        let new_target = now_wall_ms + new_remaining as i64;
        self.target_epoch_ms = Some(new_target);
        self.last_mono = now_mono;
        self.last_wall_ms = now_wall_ms;

        if new_remaining > self.preferences.warning_seconds * 1000 {
            self.status = TimerStatus::Scheduled;
        }

        let _ = self.store.save_session(&PersistedSession {
            action: self.action,
            mode: match self.mode {
                Some(ScheduleMode::ExactTime) => "exact_time".to_string(),
                _ => "duration".to_string(),
            },
            target_epoch_ms: new_target,
            force: self.force,
            saved_at_epoch_ms: now_wall_ms,
        });

        Ok(self.snapshot())
    }

    pub fn cancel(&mut self) -> Result<TimerSnapshot, String> {
        if self.status == TimerStatus::Executing {
            return Err("Cannot cancel while power action is already executing".to_string());
        }
        self.status = TimerStatus::Idle;
        self.mode = None;
        self.remaining_ms = 0;
        self.total_ms = 0;
        self.target_epoch_ms = None;
        self.mono_deadline = None;
        self.notice = Some(Notice {
            kind: NoticeKind::Cancelled,
            detail: None,
            at_epoch_ms: Utc::now().timestamp_millis(),
        });
        self.store.clear_session();
        Ok(self.snapshot())
    }

    pub fn tick_with_resume(&mut self, os_resumed: bool) -> TickEffect {
        self.tick_with_now(Instant::now(), Utc::now().timestamp_millis(), os_resumed)
    }

    /// Deterministic tick method used by both the 250ms background ticker and unit tests.
    /// `os_resumed` is supplied by Win32 PowerRegisterSuspendResumeNotification + unbiased-clock/stall check
    /// so S0ix/S3/S4/stalls are cleanly separated from pure NTP/manual wall-clock jumps.
    pub fn tick_with_now(
        &mut self,
        now_mono: Instant,
        now_wall_ms: i64,
        os_resumed: bool,
    ) -> TickEffect {
        if !self.is_active() {
            self.last_mono = now_mono;
            self.last_wall_ms = now_wall_ms;
            return TickEffect::None;
        }

        let mono_delta_ms = now_mono.saturating_duration_since(self.last_mono).as_millis() as i64;
        let wall_delta_ms = now_wall_ms - self.last_wall_ms;
        let drift_ms = wall_delta_ms - mono_delta_ms;

        self.last_mono = now_mono;
        self.last_wall_ms = now_wall_ms;

        // Detect pure wall-clock jump (NTP/manual adjustment)
        let significant_jump = drift_ms.abs() > CLOCK_JUMP_THRESHOLD_MS;

        match self.mode {
            Some(ScheduleMode::Duration) => {
                if os_resumed {
                    // Real OS sleep/hibernate (S0ix/S3/S4) or process/OS stall (evaluated OUTSIDE significant_jump)
                    self.notice = Some(Notice {
                        kind: NoticeKind::SleepResumeDetected,
                        detail: Some(format!("+{}s", wall_delta_ms.max(0) / 1000)),
                        at_epoch_ms: now_wall_ms,
                    });
                    let grace_ms = RESUME_GRACE_SECONDS * 1000;
                    let remaining_wall_i64 = self
                        .target_epoch_ms
                        .map(|t| t - now_wall_ms)
                        .unwrap_or(0);
                    let remaining_mono_ms = self
                        .mono_deadline
                        .map(|d| d.saturating_duration_since(now_mono).as_millis() as u64)
                        .unwrap_or(0);
                    // Grant full 30s grace if woke past deadline OR with < 30s remaining (prevents sub-second wake ambush!)
                    let needs_grace = remaining_wall_i64 < grace_ms as i64
                        || remaining_mono_ms == 0;
                    if needs_grace {
                        // Safe 30s grace window for BOTH Scheduled and PreWarning — never ambush execute
                        self.remaining_ms = grace_ms;
                        self.mono_deadline = Some(now_mono + Duration::from_millis(grace_ms));
                        self.target_epoch_ms = Some(now_wall_ms + grace_ms as i64);
                        self.status = TimerStatus::PreWarning;
                        return TickEffect::EnteredPreWarning;
                    } else if let Some(target) = self.target_epoch_ms {
                        // Resumed before deadline with >= 30s left: keep remaining time synced with wall target
                        let remaining_wall_ms = (target - now_wall_ms)
                            .clamp(0, (MAX_DURATION_SECONDS * 1000) as i64)
                            as u64;
                        self.mono_deadline =
                            Some(now_mono + Duration::from_millis(remaining_wall_ms));
                    }
                } else if significant_jump {
                    // Pure NTP or manual clock jump (forward OR backward): keep monotonic countdown authoritative
                    self.notice = Some(Notice {
                        kind: NoticeKind::ClockAdjusted,
                        detail: Some(format!("{}s", drift_ms / 1000)),
                        at_epoch_ms: now_wall_ms,
                    });
                    if let Some(deadline) = self.mono_deadline {
                        let rem = deadline.saturating_duration_since(now_mono).as_millis() as u64;
                        self.target_epoch_ms = Some(now_wall_ms + rem as i64);
                    }
                }

                let rem_ms = self
                    .mono_deadline
                    .map(|d| d.saturating_duration_since(now_mono).as_millis() as u64)
                    .unwrap_or(0);
                self.remaining_ms = rem_ms;
            }
            Some(ScheduleMode::ExactTime) => {
                let target = self.target_epoch_ms.unwrap_or(now_wall_ms);
                if os_resumed {
                    // Evaluated OUTSIDE significant_jump so S0ix (drift_ms == 0) is always handled safely
                    let grace_ms = RESUME_GRACE_SECONDS * 1000;
                    if target - now_wall_ms < grace_ms as i64 {
                        self.remaining_ms = grace_ms;
                        self.target_epoch_ms = Some(now_wall_ms + grace_ms as i64);
                        self.mono_deadline = Some(now_mono + Duration::from_millis(grace_ms));
                        self.status = TimerStatus::PreWarning;
                        self.notice = Some(Notice {
                            kind: NoticeKind::SleepResumeDetected,
                            detail: Some("grace_30s".to_string()),
                            at_epoch_ms: now_wall_ms,
                        });
                        return TickEffect::EnteredPreWarning;
                    }
                    self.notice = Some(Notice {
                        kind: NoticeKind::SleepResumeDetected,
                        detail: Some(format!("+{}s", wall_delta_ms.max(0) / 1000)),
                        at_epoch_ms: now_wall_ms,
                    });
                } else if significant_jump {
                    if now_wall_ms >= target {
                        // Pure forward clock jump past ExactTime target -> 30s safe grace warning
                        let grace_ms = RESUME_GRACE_SECONDS * 1000;
                        self.remaining_ms = grace_ms;
                        self.target_epoch_ms = Some(now_wall_ms + grace_ms as i64);
                        self.mono_deadline = Some(now_mono + Duration::from_millis(grace_ms));
                        self.status = TimerStatus::PreWarning;
                        self.notice = Some(Notice {
                            kind: NoticeKind::ClockAdjusted,
                            detail: Some("grace_30s".to_string()),
                            at_epoch_ms: now_wall_ms,
                        });
                        return TickEffect::EnteredPreWarning;
                    }
                    self.notice = Some(Notice {
                        kind: NoticeKind::ClockAdjusted,
                        detail: Some(format!("{}s", drift_ms / 1000)),
                        at_epoch_ms: now_wall_ms,
                    });
                }
                self.remaining_ms = (target - now_wall_ms).max(0) as u64;
            }
            None => return TickEffect::None,
        }

        if self.remaining_ms == 0 {
            self.exec_generation = self.exec_generation.wrapping_add(1);
            let generation = self.exec_generation;
            self.status = TimerStatus::Executing;
            self.store.clear_session();
            return TickEffect::TriggerExecution {
                generation,
                action: self.action,
                force: self.force,
            };
        }

        let warn_ms = self.preferences.warning_seconds * 1000;
        if self.status == TimerStatus::Scheduled && self.remaining_ms <= warn_ms {
            self.status = TimerStatus::PreWarning;
            return TickEffect::EnteredPreWarning;
        }

        TickEffect::StateChanged
    }

    pub fn complete_execution(
        &mut self,
        generation: u64,
        result: Result<ExecutionReceipt, ExecutionError>,
    ) -> Option<TimerSnapshot> {
        if self.status != TimerStatus::Executing || generation != self.exec_generation {
            return None;
        }
        let now_wall = Utc::now().timestamp_millis();
        self.mode = None;
        self.target_epoch_ms = None;
        self.mono_deadline = None;
        self.remaining_ms = 0;

        match result {
            Ok(receipt) => {
                self.status = TimerStatus::Executed;
                self.last_receipt = Some(receipt.clone());
                self.last_error = None;
                self.notice = Some(Notice {
                    kind: NoticeKind::ExecutionVerified,
                    detail: Some(format!("{} (exit {})", receipt.command, receipt.exit_code)),
                    at_epoch_ms: now_wall,
                });
            }
            Err(err) => {
                self.status = TimerStatus::Failed;
                self.last_receipt = None;
                self.last_error = Some(err.clone());
                self.notice = Some(Notice {
                    kind: NoticeKind::ExecutionFailed,
                    detail: Some(err.message),
                    at_epoch_ms: now_wall,
                });
            }
        }
        Some(self.snapshot())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_store() -> (PersistenceStore, PathBuf) {
        let id = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "countdown_timer_test_{}_{}",
            std::process::id(),
            id
        ));
        let _ = std::fs::remove_dir_all(&dir);
        (PersistenceStore::new(dir.clone()), dir)
    }

    #[test]
    fn t01_schedule_duration_defaults_to_non_forced() {
        let (store, dir) = temp_store();
        let mut engine = TimerEngine::new(store);
        let snap = engine.schedule_duration(PowerAction::Shutdown, 600, None).unwrap();
        assert_eq!(snap.status, TimerStatus::Scheduled);
        assert!(!snap.force);
        assert_eq!(snap.remaining_ms, 600_000);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn t02_add_time_extends_and_exits_prewarning() {
        let (store, dir) = temp_store();
        let mut engine = TimerEngine::new(store);
        let base_mono = Instant::now();
        let base_wall = 1_700_000_000_000i64;
        let snap = engine
            .schedule_duration_at(PowerAction::Shutdown, 30, None, base_mono, base_wall)
            .unwrap();
        assert_eq!(snap.status, TimerStatus::PreWarning);

        let snap2 = engine.add_time_at(300, base_mono, base_wall).unwrap();
        assert_eq!(snap2.status, TimerStatus::Scheduled);
        assert_eq!(snap2.remaining_ms, 330_000);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn t03_exact_time_rejects_past_and_accepts_future() {
        let (store, dir) = temp_store();
        let mut engine = TimerEngine::new(store);
        let base_mono = Instant::now();
        let base_wall = 1_700_000_000_000i64;

        assert!(engine
            .schedule_exact_epoch_at(PowerAction::Sleep, base_wall - 1000, None, base_mono, base_wall)
            .is_err());

        let snap = engine
            .schedule_exact_epoch_at(
                PowerAction::Sleep,
                base_wall + 120_000,
                None,
                base_mono,
                base_wall,
            )
            .unwrap();
        assert_eq!(snap.status, TimerStatus::Scheduled);
        assert_eq!(snap.mode, Some(ScheduleMode::ExactTime));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn t04_t05_t06_prewarning_and_verified_execution_outcomes() {
        let (store, dir) = temp_store();
        let mut engine = TimerEngine::new(store);
        let base_mono = Instant::now();
        let base_wall = 1_700_000_000_000i64;
        engine
            .schedule_duration_at(PowerAction::Restart, 120, None, base_mono, base_wall)
            .unwrap();

        // Advance 70s -> 50s left (<= 60s warning threshold)
        let eff = engine.tick_with_now(
            base_mono + Duration::from_secs(70),
            base_wall + 70_000,
            false,
        );
        assert_eq!(eff, TickEffect::EnteredPreWarning);
        assert_eq!(engine.snapshot().status, TimerStatus::PreWarning);

        // Advance to 120s -> triggers execution (generation 1)
        let eff2 = engine.tick_with_now(
            base_mono + Duration::from_secs(120),
            base_wall + 120_000,
            false,
        );
        assert_eq!(
            eff2,
            TickEffect::TriggerExecution {
                generation: 1,
                action: PowerAction::Restart,
                force: false
            }
        );
        assert_eq!(engine.snapshot().status, TimerStatus::Executing);

        // Failed OS execution MUST NOT report Executed
        let fail_snap = engine
            .complete_execution(
                1,
                Err(ExecutionError {
                    action: PowerAction::Restart,
                    force: false,
                    command: "shutdown.exe /r /t 0".to_string(),
                    exit_code: Some(5),
                    message: "Access is denied".to_string(),
                }),
            )
            .expect("matching generation 1 must complete");
        assert_eq!(fail_snap.status, TimerStatus::Failed);
        assert!(fail_snap.last_receipt.is_none());
        assert_eq!(fail_snap.last_error.unwrap().exit_code, Some(5));

        // Second execution (generation 2): Verified OS execution success reports Executed with receipt
        let t2_mono = base_mono + Duration::from_secs(200);
        let t2_wall = base_wall + 200_000;
        engine
            .schedule_duration_at(PowerAction::Restart, 10, None, t2_mono, t2_wall)
            .unwrap();
        let eff3 = engine.tick_with_now(t2_mono + Duration::from_secs(10), t2_wall + 10_000, false);
        assert_eq!(
            eff3,
            TickEffect::TriggerExecution {
                generation: 2,
                action: PowerAction::Restart,
                force: false
            }
        );
        let ok_snap = engine
            .complete_execution(
                2,
                Ok(ExecutionReceipt {
                    action: PowerAction::Restart,
                    force: false,
                    command: "shutdown.exe /r /t 0".to_string(),
                    exit_code: 0,
                    stdout: String::new(),
                    stderr: String::new(),
                    verified_at_epoch_ms: t2_wall + 10_100,
                }),
            )
            .expect("matching generation 2 must complete");
        assert_eq!(ok_snap.status, TimerStatus::Executed);
        assert_eq!(ok_snap.last_receipt.unwrap().exit_code, 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn t08_clock_jump_preserves_duration_monotonic_remaining() {
        let (store, dir) = temp_store();
        let mut engine = TimerEngine::new(store);
        let base_mono = Instant::now();
        let base_wall = 1_700_000_000_000i64;
        engine
            .schedule_duration_at(PowerAction::Shutdown, 600, None, base_mono, base_wall)
            .unwrap();

        // System clock jumps backwards by 20s while monotonic advances 1s (no OS sleep)
        let _ = engine.tick_with_now(
            base_mono + Duration::from_secs(1),
            base_wall - 19_000,
            false,
        );
        let snap = engine.snapshot();
        assert_eq!(snap.status, TimerStatus::Scheduled);
        assert_eq!(snap.remaining_ms, 599_000);
        assert_eq!(snap.notice.unwrap().kind, NoticeKind::ClockAdjusted);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn t09_sleep_resume_past_deadline_grants_30s_grace_prewarning() {
        let (store, dir) = temp_store();
        let mut engine = TimerEngine::new(store);
        let base_mono = Instant::now();
        let base_wall = 1_700_000_000_000i64;
        engine
            .schedule_exact_epoch_at(
                PowerAction::Shutdown,
                base_wall + 300_000,
                None,
                base_mono,
                base_wall,
            )
            .unwrap();

        // Machine sleeps/hibernates for 10 minutes (600s wall jump, 1s mono, os_resumed = true)
        let eff = engine.tick_with_now(
            base_mono + Duration::from_secs(1),
            base_wall + 600_000,
            true,
        );
        assert_eq!(eff, TickEffect::EnteredPreWarning);
        let snap = engine.snapshot();
        assert_eq!(snap.status, TimerStatus::PreWarning);
        assert_eq!(snap.remaining_ms, 30_000);
        assert_eq!(snap.notice.unwrap().kind, NoticeKind::SleepResumeDetected);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn t10_t11_cancel_and_unexpected_termination_recovery() {
        let (store, dir) = temp_store();
        let mut engine = TimerEngine::new(store);
        engine.schedule_duration(PowerAction::Shutdown, 300, None).unwrap();
        // Simulate unexpected termination by dropping engine without calling cancel()
        drop(engine);

        // Restarting with same store must detect stale session, stay Idle, and emit recovery notice
        let recovered = TimerEngine::new(PersistenceStore::new(dir.clone()));
        let snap = recovered.snapshot();
        assert_eq!(snap.status, TimerStatus::Idle);
        assert_eq!(
            snap.notice.unwrap().kind,
            NoticeKind::RecoveredFromUnexpectedExit
        );

        // Normal cancel clears session cleanly
        let mut engine2 = TimerEngine::new(PersistenceStore::new(dir.clone()));
        engine2.schedule_duration(PowerAction::Sleep, 300, None).unwrap();
        let cancelled = engine2.cancel().unwrap();
        assert_eq!(cancelled.status, TimerStatus::Idle);
        assert_eq!(cancelled.notice.unwrap().kind, NoticeKind::Cancelled);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn t15_rejects_conflicting_second_schedule_while_active() {
        let (store, dir) = temp_store();
        let mut engine = TimerEngine::new(store);
        let base_mono = Instant::now();
        let base_wall = 1_700_000_000_000i64;

        engine
            .schedule_duration_at(PowerAction::Shutdown, 600, None, base_mono, base_wall)
            .unwrap();

        // Attempting a second duration or exact-time schedule MUST be rejected
        assert!(engine
            .schedule_duration_at(PowerAction::Restart, 300, None, base_mono, base_wall)
            .is_err());
        assert!(engine
            .schedule_exact_epoch_at(
                PowerAction::Sleep,
                base_wall + 120_000,
                None,
                base_mono,
                base_wall
            )
            .is_err());

        // Original schedule must remain intact
        let snap = engine.snapshot();
        assert_eq!(snap.status, TimerStatus::Scheduled);
        assert_eq!(snap.action, PowerAction::Shutdown);
        assert_eq!(snap.remaining_ms, 600_000);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn t19_hibernate_resume_before_deadline_resyncs_and_restart_recovers_safely() {
        let (store, dir) = temp_store();
        let mut engine = TimerEngine::new(store);
        let base_mono = Instant::now();
        let base_wall = 1_700_000_000_000i64;

        // 10-minute shutdown scheduled
        engine
            .schedule_duration_at(PowerAction::Shutdown, 600, None, base_mono, base_wall)
            .unwrap();

        // Simulate 4-minute Hibernate (wall jumps +240s, monotonic advances 1s, os_resumed = true)
        let eff = engine.tick_with_now(
            base_mono + Duration::from_secs(1),
            base_wall + 240_000,
            true,
        );
        assert_eq!(eff, TickEffect::StateChanged);
        let snap = engine.snapshot();
        assert_eq!(snap.status, TimerStatus::Scheduled);
        assert_eq!(snap.remaining_ms, 360_000); // Resynced to exact 6m remaining
        assert_eq!(snap.notice.unwrap().kind, NoticeKind::SleepResumeDetected);

        // Simulate 5m30s more Hibernate (total 9m30s -> 30s left <= 60s warning threshold)
        let eff2 = engine.tick_with_now(
            base_mono + Duration::from_secs(2),
            base_wall + 570_000,
            true,
        );
        assert_eq!(eff2, TickEffect::EnteredPreWarning);
        assert_eq!(engine.snapshot().status, TimerStatus::PreWarning);
        assert_eq!(engine.snapshot().remaining_ms, 30_000);

        // Simulate abrupt OS Restart while schedule active (engine dropped without cancel)
        drop(engine);
        let rebooted = TimerEngine::new(PersistenceStore::new(dir.clone()));
        let reboot_snap = rebooted.snapshot();
        assert_eq!(reboot_snap.status, TimerStatus::Idle);
        assert_eq!(
            reboot_snap.notice.unwrap().kind,
            NoticeKind::RecoveredFromUnexpectedExit
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn t24_s0ix_hibernate_vs_forward_ntp_safety() {
        use crate::power::{
            detect_ticker_resume_or_stall, query_unbiased_interrupt_ms, SuspendResumeWatcher,
        };

        // Live OS API smoke verification on Windows host
        let watcher = SuspendResumeWatcher::register().expect("Win32 suspend watcher must register");
        assert!(!watcher.take_resumed());
        drop(watcher);
        assert!(query_unbiased_interrupt_ms().is_some());

        // Ticker predicate: separates S0ix, Hibernate, and OS/thread stall from pure NTP
        assert!(!detect_ticker_resume_or_stall(false, 250, Some(250))); // Normal / pure NTP
        assert!(detect_ticker_resume_or_stall(true, 1_000, Some(1_000))); // Hibernate S4 (PBT_APMRESUMEAUTOMATIC)
        assert!(detect_ticker_resume_or_stall(false, 700_000, Some(250))); // S0ix unbiased gap
        assert!(detect_ticker_resume_or_stall(false, 700_000, Some(700_000))); // OS/thread stall

        let base_mono = Instant::now();
        let base_wall = 1_700_000_000_000i64;

        // (a1) Duration Scheduled -> S0ix/stall wake past deadline (drift_ms == 0) -> 30s PreWarning grace
        {
            let (store, dir) = temp_store();
            let mut engine = TimerEngine::new(store);
            engine
                .schedule_duration_at(PowerAction::Shutdown, 600, None, base_mono, base_wall)
                .unwrap();
            let resumed = detect_ticker_resume_or_stall(false, 700_000, Some(250));
            let eff = engine.tick_with_now(
                base_mono + Duration::from_secs(700),
                base_wall + 700_000,
                resumed,
            );
            assert_eq!(eff, TickEffect::EnteredPreWarning);
            let snap = engine.snapshot();
            assert_eq!(snap.status, TimerStatus::PreWarning);
            assert_eq!(snap.remaining_ms, 30_000);
            assert_eq!(snap.notice.unwrap().kind, NoticeKind::SleepResumeDetected);
            let _ = std::fs::remove_dir_all(dir);
        }

        // (a2) Duration ALREADY in PreWarning -> S0ix/stall past deadline -> fresh 30s grace
        {
            let (store, dir) = temp_store();
            let mut engine = TimerEngine::new(store);
            engine
                .schedule_duration_at(PowerAction::Shutdown, 45, None, base_mono, base_wall)
                .unwrap();
            assert_eq!(engine.snapshot().status, TimerStatus::PreWarning);
            let resumed = detect_ticker_resume_or_stall(false, 90_000, Some(90_000)); // OS stall
            let eff = engine.tick_with_now(
                base_mono + Duration::from_secs(90),
                base_wall + 90_000,
                resumed,
            );
            assert_eq!(eff, TickEffect::EnteredPreWarning);
            assert_eq!(engine.snapshot().status, TimerStatus::PreWarning);
            assert_eq!(engine.snapshot().remaining_ms, 30_000);
            let _ = std::fs::remove_dir_all(dir);
        }

        // (a3) ExactTime Scheduled & PreWarning -> S0ix past deadline (drift_ms == 0) -> 30s grace
        for initial_secs in [600i64, 45i64] {
            let (store, dir) = temp_store();
            let mut engine = TimerEngine::new(store);
            engine
                .schedule_exact_epoch_at(
                    PowerAction::Shutdown,
                    base_wall + initial_secs * 1000,
                    None,
                    base_mono,
                    base_wall,
                )
                .unwrap();
            let eff = engine.tick_with_now(
                base_mono + Duration::from_secs(700),
                base_wall + 700_000,
                true,
            );
            assert_eq!(eff, TickEffect::EnteredPreWarning);
            assert_eq!(engine.snapshot().status, TimerStatus::PreWarning);
            assert_eq!(engine.snapshot().remaining_ms, 30_000);
            assert_eq!(
                engine.snapshot().notice.unwrap().kind,
                NoticeKind::SleepResumeDetected
            );
            let _ = std::fs::remove_dir_all(dir);
        }

        // (b) S0ix wake BEFORE deadline (drift_ms == 0, os_resumed = true) emits SleepResumeDetected
        {
            let (store, dir) = temp_store();
            let mut engine = TimerEngine::new(store);
            engine
                .schedule_duration_at(PowerAction::Shutdown, 600, None, base_mono, base_wall)
                .unwrap();
            let eff = engine.tick_with_now(
                base_mono + Duration::from_secs(240),
                base_wall + 240_000,
                true,
            );
            assert_eq!(eff, TickEffect::StateChanged);
            let snap = engine.snapshot();
            assert_eq!(snap.status, TimerStatus::Scheduled);
            assert_eq!(snap.remaining_ms, 360_000);
            assert_eq!(snap.notice.unwrap().kind, NoticeKind::SleepResumeDetected);
            let _ = std::fs::remove_dir_all(dir);
        }

        // (b2) S0ix wake 50ms BEFORE deadline -> MUST still grant full 30s grace (no sub-second ambush!)
        {
            let (store, dir) = temp_store();
            let mut engine = TimerEngine::new(store);
            engine
                .schedule_duration_at(PowerAction::Shutdown, 600, None, base_mono, base_wall)
                .unwrap();
            let eff = engine.tick_with_now(
                base_mono + Duration::from_millis(599_950),
                base_wall + 599_950,
                true,
            );
            assert_eq!(eff, TickEffect::EnteredPreWarning);
            assert_eq!(engine.snapshot().status, TimerStatus::PreWarning);
            assert_eq!(engine.snapshot().remaining_ms, 30_000);
            let _ = std::fs::remove_dir_all(dir);
        }

        // (d) Pure forward NTP +605s (os_resumed = false, mono = 250ms):
        //     Duration preserves monotonic remaining (ClockAdjusted);
        //     ExactTime past target grants 30s grace (ClockAdjusted).
        {
            let (store, dir) = temp_store();
            let mut engine = TimerEngine::new(store);
            engine
                .schedule_duration_at(PowerAction::Shutdown, 600, None, base_mono, base_wall)
                .unwrap();
            let resumed = detect_ticker_resume_or_stall(false, 250, Some(250));
            assert!(!resumed);
            let eff = engine.tick_with_now(
                base_mono + Duration::from_millis(250),
                base_wall + 605_250,
                resumed,
            );
            assert_eq!(eff, TickEffect::StateChanged);
            let snap = engine.snapshot();
            assert_eq!(snap.status, TimerStatus::Scheduled);
            assert_eq!(snap.remaining_ms, 599_750);
            assert_eq!(snap.notice.unwrap().kind, NoticeKind::ClockAdjusted);
            let _ = std::fs::remove_dir_all(dir);
        }
        {
            let (store, dir) = temp_store();
            let mut engine = TimerEngine::new(store);
            engine
                .schedule_exact_epoch_at(
                    PowerAction::Shutdown,
                    base_wall + 300_000,
                    None,
                    base_mono,
                    base_wall,
                )
                .unwrap();
            let eff = engine.tick_with_now(
                base_mono + Duration::from_millis(250),
                base_wall + 605_250,
                false,
            );
            assert_eq!(eff, TickEffect::EnteredPreWarning);
            let snap = engine.snapshot();
            assert_eq!(snap.status, TimerStatus::PreWarning);
            assert_eq!(snap.remaining_ms, 30_000);
            assert_eq!(snap.notice.unwrap().kind, NoticeKind::ClockAdjusted);
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn t26_executing_guards_generation_cancel_and_exit() {
        let (store, dir) = temp_store();
        let mut engine = TimerEngine::new(store);
        let base_mono = Instant::now();
        let base_wall = 1_700_000_000_000i64;

        engine
            .schedule_duration_at(PowerAction::Sleep, 10, Some(false), base_mono, base_wall)
            .unwrap();
        let eff = engine.tick_with_now(base_mono + Duration::from_secs(10), base_wall + 10_000, false);
        let gen1 = match eff {
            TickEffect::TriggerExecution { generation, .. } => generation,
            other => panic!("Expected TriggerExecution, got {:?}", other),
        };
        assert_eq!(engine.status(), TimerStatus::Executing);
        assert!(engine.is_busy());

        // 1. cancel() MUST reject while Executing
        assert!(engine.cancel().is_err());
        assert_eq!(engine.status(), TimerStatus::Executing);

        // 2. update_preferences MUST NOT mutate active/executing snapshot.force
        let mut prefs = engine.preferences().clone();
        prefs.force_shutdown = true;
        let updated = engine.update_preferences(prefs).unwrap();
        assert!(!updated.force, "Executing snapshot.force must stay immutable");
        assert!(updated.preferences.force_shutdown);

        // 3. Stale generation worker MUST return None and leave current state intact
        let stale_res = engine.complete_execution(
            gen1 + 99,
            Ok(ExecutionReceipt {
                action: PowerAction::Sleep,
                force: false,
                command: "stale".to_string(),
                exit_code: 0,
                stdout: String::new(),
                stderr: String::new(),
                verified_at_epoch_ms: base_wall + 11_000,
            }),
        );
        assert!(stale_res.is_none());
        assert_eq!(engine.status(), TimerStatus::Executing);

        // 4. Matching generation completes cleanly; duplicate completion returns None
        let ok = engine
            .complete_execution(
                gen1,
                Ok(ExecutionReceipt {
                    action: PowerAction::Sleep,
                    force: false,
                    command: "PowrProf.dll::SetSuspendState(hibernate=0, force=0, wakeup_disabled=0)".to_string(),
                    exit_code: 0,
                    stdout: String::new(),
                    stderr: String::new(),
                    verified_at_epoch_ms: base_wall + 12_000,
                }),
            )
            .expect("matching generation must succeed");
        assert_eq!(ok.status, TimerStatus::Executed);
        assert!(engine
            .complete_execution(
                gen1,
                Err(ExecutionError {
                    action: PowerAction::Sleep,
                    force: false,
                    command: "dup".to_string(),
                    exit_code: Some(1),
                    message: "dup".to_string(),
                }),
            )
            .is_none());

        // 5. After starting a new schedule, old gen1 worker STILL cannot clobber it
        engine
            .schedule_duration_at(PowerAction::Shutdown, 300, Some(false), base_mono, base_wall)
            .unwrap();
        assert!(engine
            .complete_execution(
                gen1,
                Ok(ExecutionReceipt {
                    action: PowerAction::Sleep,
                    force: false,
                    command: "late".to_string(),
                    exit_code: 0,
                    stdout: String::new(),
                    stderr: String::new(),
                    verified_at_epoch_ms: base_wall + 20_000,
                }),
            )
            .is_none());
        assert_eq!(engine.status(), TimerStatus::Scheduled);
        assert_eq!(engine.snapshot().action, PowerAction::Shutdown);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn t27_durable_write_corrupt_session_and_unsanitized_prefs_recovery() {
        let dir = std::env::temp_dir().join(format!(
            "ct_t27_{}",
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();

        // 1. Atomic overwrite via MoveFileExW + sync_all leaves valid JSON with no stale .tmp
        let store = PersistenceStore::new(dir.clone());
        let mut p1 = Preferences::default();
        p1.warning_seconds = 30;
        store.save_preferences(&p1).unwrap();
        let mut p2 = p1.clone();
        p2.warning_seconds = 90;
        store.save_preferences(&p2).unwrap();
        assert_eq!(store.load_preferences().warning_seconds, 90);
        assert!(!dir.join("preferences.json.tmp").exists());

        // 2. Corrupt session.json + out-of-range preferences.json on startup
        std::fs::write(dir.join("session.json"), "{truncated_corrupt_json").unwrap();
        std::fs::write(
            dir.join("preferences.json"),
            r#"{"warning_seconds":0,"force_shutdown":false,"minimize_to_tray":true,"theme":"bad","language":"zz"}"#,
        )
        .unwrap();

        let engine = TimerEngine::new(PersistenceStore::new(dir.clone()));
        let snap = engine.snapshot();
        assert_eq!(snap.status, TimerStatus::Idle);
        assert_eq!(
            snap.notice.as_ref().map(|n| &n.kind),
            Some(&NoticeKind::RecoveredFromUnexpectedExit),
            "Corrupt session.json MUST emit RecoveredFromUnexpectedExit notice"
        );
        assert!(!dir.join("session.json").exists(), "Corrupt session.json must be removed");
        assert_eq!(snap.preferences.warning_seconds, 10, "warning_seconds=0 must clamp to 10");
        assert_eq!(snap.preferences.theme, "dark");
        assert_eq!(snap.preferences.language, "vi");
        let _ = std::fs::remove_dir_all(dir);
    }
}

export type PowerAction = "shutdown" | "sleep" | "restart";
export type ScheduleMode = "duration" | "exact_time";
export type TimerStatus =
  | "idle"
  | "scheduled"
  | "pre_warning"
  | "executing"
  | "executed"
  | "failed";

export type NoticeKind =
  | "clock_adjusted"
  | "sleep_resume_detected"
  | "recovered_from_unexpected_exit"
  | "execution_verified"
  | "execution_failed"
  | "cancelled";

export interface Notice {
  kind: NoticeKind;
  detail: string | null;
  at_epoch_ms: number;
}

export interface ExecutionReceipt {
  action: PowerAction;
  force: boolean;
  command: string;
  exit_code: number;
  stdout: string;
  stderr: string;
  verified_at_epoch_ms: number;
}

export interface ExecutionError {
  action: PowerAction;
  force: boolean;
  command: string;
  exit_code: number | null;
  message: string;
}

export interface Preferences {
  theme: "light" | "dark";
  language: "vi" | "en";
  warning_seconds: number;
  force_shutdown: boolean;
  minimize_to_tray: boolean;
}

export interface TimerSnapshot {
  status: TimerStatus;
  action: PowerAction;
  mode: ScheduleMode | null;
  force: boolean;
  remaining_ms: number;
  total_ms: number;
  target_epoch_ms: number | null;
  warning_seconds: number;
  notice: Notice | null;
  last_receipt: ExecutionReceipt | null;
  last_error: ExecutionError | null;
  preferences: Preferences;
}

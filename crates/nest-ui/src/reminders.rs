// SPDX-License-Identifier: GPL-3.0-or-later
use nest_core::model::{Household, RecordId};
use nest_core::{ReminderOffset, Settings};
use std::collections::BTreeSet;

const HORIZON_MS: i64 = 365 * 24 * 60 * 60 * 1000;
const MAX_PENDING: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReminderRequest {
    pub id: String,
    pub event_id: RecordId,
    pub trigger_ms: i64,
    pub title: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReminderStatus {
    #[default]
    Ready,
    PermissionDenied,
    Unsupported,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ReminderError {
    #[error("notification scheduler failed: {0}")]
    Native(String),
}

pub trait ReminderScheduler {
    fn request_permission(&mut self) -> ReminderStatus;
    fn cancel_all(&mut self) -> Result<(), ReminderError>;
    fn schedule(&mut self, request: &ReminderRequest) -> Result<(), ReminderError>;
}

#[derive(Debug, Default)]
pub struct PlatformScheduler;

impl ReminderScheduler for PlatformScheduler {
    fn request_permission(&mut self) -> ReminderStatus {
        ReminderStatus::Ready
    }

    fn cancel_all(&mut self) -> Result<(), ReminderError> {
        Ok(())
    }

    fn schedule(&mut self, _request: &ReminderRequest) -> Result<(), ReminderError> {
        Ok(())
    }
}

#[cfg(target_os = "android")]
#[allow(unsafe_code)]
pub struct AndroidScheduler {
    bridge: jni::refs::Global<jni::objects::JObject<'static>>,
}

#[cfg(target_os = "android")]
#[allow(unsafe_code)]
impl AndroidScheduler {
    pub fn new(app: slint::android::AndroidApp) -> Result<Self, String> {
        let vm = jni::JavaVM::singleton().map_err(|error| error.to_string())?;
        let bridge = vm
            .attach_current_thread(|env| {
                let activity_ptr = app.activity_as_ptr().cast();
                let activity = unsafe {
                    env.as_cast_raw::<jni::refs::Global<jni::objects::JObject>>(&activity_ptr)?
                };
                let loader = env
                    .call_method(
                        activity.as_ref(),
                        jni::jni_str!("getClassLoader"),
                        jni::jni_sig!("()Ljava/lang/ClassLoader;"),
                        &[],
                    )?
                    .l()?;
                let class_name = env.new_string("com.nunoenes.nest.ReminderBridge")?;
                let class_name = class_name.into();
                let class = env
                    .call_method(
                        &loader,
                        jni::jni_str!("loadClass"),
                        jni::jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
                        &[jni::objects::JValue::Object(&class_name)],
                    )?
                    .l()?;
                env.new_global_ref(class)
            })
            .map_err(|error| error.to_string())?;
        Ok(Self { bridge })
    }

    fn call<R>(
        &self,
        f: impl for<'local> FnOnce(
            &mut jni::Env<'local>,
            jni::objects::JClass<'local>,
        ) -> Result<R, jni::errors::Error>,
    ) -> Result<R, jni::errors::Error> {
        let vm = jni::JavaVM::singleton()?;
        let bridge = self.bridge.as_obj();
        vm.attach_current_thread(|env| {
            let bridge = env.new_local_ref(bridge)?;
            let class = env.cast_local::<jni::objects::JClass>(bridge)?;
            f(env, class)
        })
    }
}

#[cfg(target_os = "android")]
#[allow(unsafe_code)]
impl ReminderScheduler for AndroidScheduler {
    fn request_permission(&mut self) -> ReminderStatus {
        let result = self.call(|env, class| {
            env.call_static_method(
                class,
                jni::jni_str!("permissionStatus"),
                jni::jni_sig!("()I"),
                &[],
            )?
            .i()
        });
        match result {
            Ok(0) => ReminderStatus::Ready,
            Ok(1) => ReminderStatus::PermissionDenied,
            Ok(_) | Err(_) => ReminderStatus::Unsupported,
        }
    }

    fn cancel_all(&mut self) -> Result<(), ReminderError> {
        self.call(|env, class| {
            env.call_static_method(class, jni::jni_str!("cancelAll"), jni::jni_sig!("()V"), &[])?;
            Ok(())
        })
        .map_err(|error| ReminderError::Native(error.to_string()))
    }

    fn schedule(&mut self, request: &ReminderRequest) -> Result<(), ReminderError> {
        self.call(|env, class| {
            let id = env.new_string(&request.id)?;
            let title = env.new_string(&request.title)?;
            let id = id.into();
            let title = title.into();
            env.call_static_method(
                class,
                jni::jni_str!("schedule"),
                jni::jni_sig!("(Ljava/lang/String;JLjava/lang/String;)V"),
                &[
                    jni::objects::JValue::Object(&id),
                    jni::objects::JValue::Long(request.trigger_ms),
                    jni::objects::JValue::Object(&title),
                ],
            )?;
            Ok(())
        })
        .map_err(|error| ReminderError::Native(error.to_string()))
    }
}

#[cfg(target_os = "ios")]
#[allow(unsafe_code)]
mod ios {
    use super::{ReminderError, ReminderRequest, ReminderScheduler, ReminderStatus};
    use std::ffi::CString;

    unsafe extern "C" {
        fn nest_reminders_permission_status() -> i32;
        fn nest_reminders_schedule(
            identifier: *const std::ffi::c_char,
            trigger_ms: i64,
            title: *const std::ffi::c_char,
        ) -> i32;
        fn nest_reminders_cancel_all();
    }

    pub struct IosScheduler;

    impl IosScheduler {
        pub fn new() -> Self {
            Self
        }
    }

    impl ReminderScheduler for IosScheduler {
        fn request_permission(&mut self) -> ReminderStatus {
            let status = unsafe { nest_reminders_permission_status() };
            if status == 0 {
                ReminderStatus::Ready
            } else {
                ReminderStatus::PermissionDenied
            }
        }

        fn cancel_all(&mut self) -> Result<(), ReminderError> {
            unsafe { nest_reminders_cancel_all() };
            Ok(())
        }

        fn schedule(&mut self, request: &ReminderRequest) -> Result<(), ReminderError> {
            let identifier = CString::new(request.id.as_str())
                .map_err(|error| ReminderError::Native(error.to_string()))?;
            let title = CString::new(request.title.as_str())
                .map_err(|error| ReminderError::Native(error.to_string()))?;
            let result = unsafe {
                nest_reminders_schedule(identifier.as_ptr(), request.trigger_ms, title.as_ptr())
            };
            if result == 0 {
                Ok(())
            } else {
                Err(ReminderError::Native(
                    "iOS notification scheduling failed".to_string(),
                ))
            }
        }
    }
}

#[cfg(target_os = "ios")]
pub use ios::IosScheduler;

pub fn reconcile_reminders(
    household: &Household,
    settings: &mut Settings,
    now_ms: u64,
    scheduler: &mut dyn ReminderScheduler,
) -> Result<ReminderStatus, ReminderError> {
    let live_events: Vec<_> = household.live_events();
    let live_ids: BTreeSet<_> = live_events.iter().map(|(id, _)| *id).collect();
    settings.reminders.retain(|id, _| live_ids.contains(id));

    let now = i64::try_from(now_ms).unwrap_or(i64::MAX);
    let horizon = now.saturating_add(HORIZON_MS);
    let mut desired = Vec::new();

    for (event_id, event) in live_events {
        let Some(offset_ms) = settings.reminder(event_id).and_then(offset_milliseconds) else {
            continue;
        };
        if event.all_day {
            continue;
        }

        let occurrences = match event.recurrence {
            Some(rule) => nest_core::recurrence::occurrences_between(
                event.start_ms,
                &event.zone,
                &rule,
                now,
                horizon,
            )
            .map_err(|error| ReminderError::Native(error.to_string()))?,
            None => vec![event.start_ms],
        };
        for occurrence_ms in occurrences {
            let trigger_ms = occurrence_ms.saturating_sub(offset_ms);
            if trigger_ms <= now || occurrence_ms > horizon {
                continue;
            }
            desired.push(ReminderRequest {
                id: format!("nest-event-{}-{occurrence_ms}", event_id.0),
                event_id,
                trigger_ms,
                title: event.title.clone(),
            });
        }
    }

    desired.sort_by(|a, b| (a.trigger_ms, &a.id).cmp(&(b.trigger_ms, &b.id)));
    desired.truncate(MAX_PENDING);
    scheduler.cancel_all()?;
    if desired.is_empty() {
        return Ok(ReminderStatus::Ready);
    }
    let status = scheduler.request_permission();
    if status != ReminderStatus::Ready {
        return Ok(status);
    }
    for request in &desired {
        scheduler.schedule(request)?;
    }
    Ok(ReminderStatus::Ready)
}

fn offset_milliseconds(offset: ReminderOffset) -> Option<i64> {
    match offset {
        ReminderOffset::Disabled => None,
        ReminderOffset::AtStart => Some(0),
        ReminderOffset::Minutes5 => Some(5 * 60 * 1000),
        ReminderOffset::Minutes15 => Some(15 * 60 * 1000),
        ReminderOffset::Hour1 => Some(60 * 60 * 1000),
        ReminderOffset::Day1 => Some(24 * 60 * 60 * 1000),
    }
}

#[cfg(test)]
#[derive(Debug, Default)]
struct RecordingScheduler {
    scheduled: Vec<ReminderRequest>,
    operations: Vec<Operation>,
    fail: bool,
    status: ReminderStatus,
}

#[cfg(test)]
#[derive(Debug)]
enum Operation {
    CancelAll,
    Schedule,
}

#[cfg(test)]
impl ReminderScheduler for RecordingScheduler {
    fn request_permission(&mut self) -> ReminderStatus {
        self.status
    }

    fn cancel_all(&mut self) -> Result<(), ReminderError> {
        self.operations.push(Operation::CancelAll);
        if self.fail {
            return Err(ReminderError::Native("test failure".to_string()));
        }
        Ok(())
    }

    fn schedule(&mut self, request: &ReminderRequest) -> Result<(), ReminderError> {
        self.operations.push(Operation::Schedule);
        if self.fail {
            return Err(ReminderError::Native("test failure".to_string()));
        }
        self.scheduled.push(request.clone());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nest_core::model::EventDraft;

    #[test]
    fn future_timed_event_schedules_one_request() {
        let now: i64 = 1_700_000_000_000;
        let id = RecordId(1);
        let household = household_with(id, event(now + 3_600_000, false, None));
        let mut settings = settings_with(id, ReminderOffset::Minutes15);
        let mut scheduler = RecordingScheduler::default();

        reconcile_reminders(&household, &mut settings, now as u64, &mut scheduler).unwrap();

        assert_eq!(scheduler.scheduled.len(), 1);
        assert_eq!(scheduler.scheduled[0].trigger_ms, now + 2_700_000);
    }

    #[test]
    fn disabled_and_all_day_events_schedule_nothing() {
        let now: i64 = 1_700_000_000_000;
        let disabled_id = RecordId(1);
        let all_day_id = RecordId(2);
        let household = household_with(disabled_id, event(now + 3_600_000, false, None));
        let mut household = household;
        household
            .upsert_event(
                &mut nest_core::clock::Clock::new(nest_core::clock::DeviceId(1), None),
                now as u64,
                all_day_id,
                event(now + 7_200_000, true, None),
            )
            .unwrap();
        let mut settings = settings_with(disabled_id, ReminderOffset::Disabled);
        settings.set_reminder(all_day_id, ReminderOffset::AtStart);
        let mut scheduler = RecordingScheduler::default();

        reconcile_reminders(&household, &mut settings, now as u64, &mut scheduler).unwrap();

        assert!(scheduler.scheduled.is_empty());
    }

    #[test]
    fn past_trigger_is_skipped() {
        let now: i64 = 1_700_000_000_000;
        let id = RecordId(1);
        let household = household_with(id, event(now + 5 * 60_000, false, None));
        let mut settings = settings_with(id, ReminderOffset::Minutes15);
        let mut scheduler = RecordingScheduler::default();

        reconcile_reminders(&household, &mut settings, now as u64, &mut scheduler).unwrap();

        assert!(scheduler.scheduled.is_empty());
    }

    #[test]
    fn recurring_event_expands_in_event_zone() {
        let now: i64 = 1_700_000_000_000;
        let id = RecordId(1);
        let household = household_with(
            id,
            event(
                now + 3_600_000,
                false,
                Some(nest_core::recurrence::Recurrence {
                    freq: nest_core::recurrence::Frequency::Weekly,
                    until_ms: Some(now + 22 * 86_400_000),
                }),
            ),
        );
        let mut settings = settings_with(id, ReminderOffset::AtStart);
        let mut scheduler = RecordingScheduler::default();

        reconcile_reminders(&household, &mut settings, now as u64, &mut scheduler).unwrap();

        assert_eq!(scheduler.scheduled.len(), 4);
    }

    #[test]
    fn reconciliation_cancels_before_upserting_and_is_idempotent() {
        let now: i64 = 1_700_000_000_000;
        let id = RecordId(1);
        let household = household_with(id, event(now + 3_600_000, false, None));
        let mut settings = settings_with(id, ReminderOffset::AtStart);
        let mut scheduler = RecordingScheduler::default();

        reconcile_reminders(&household, &mut settings, now as u64, &mut scheduler).unwrap();

        assert!(matches!(
            scheduler.operations.as_slice(),
            [Operation::CancelAll, Operation::Schedule]
        ));
        let first = scheduler.scheduled.clone();
        scheduler.operations.clear();
        scheduler.scheduled.clear();

        reconcile_reminders(&household, &mut settings, now as u64, &mut scheduler).unwrap();

        assert_eq!(scheduler.scheduled, first);
        assert!(matches!(
            scheduler.operations.as_slice(),
            [Operation::CancelAll, Operation::Schedule]
        ));
    }

    #[test]
    fn deleted_or_unknown_event_preferences_are_removed() {
        let now: i64 = 1_700_000_000_000;
        let live_id = RecordId(1);
        let deleted_id = RecordId(2);
        let household = household_with(live_id, event(now + 3_600_000, false, None));
        let mut settings = settings_with(live_id, ReminderOffset::AtStart);
        settings.set_reminder(deleted_id, ReminderOffset::AtStart);
        let mut scheduler = RecordingScheduler::default();

        reconcile_reminders(&household, &mut settings, now as u64, &mut scheduler).unwrap();

        assert_eq!(settings.reminder(deleted_id), None);
        assert_eq!(settings.reminder(live_id), Some(ReminderOffset::AtStart));
    }

    #[test]
    fn only_earliest_64_requests_are_scheduled() {
        let now: i64 = 1_700_000_000_000;
        let mut household = Household::default();
        let mut clock = nest_core::clock::Clock::new(nest_core::clock::DeviceId(1), None);
        let mut settings = Settings::first_run();
        for n in 1..=65 {
            let id = RecordId(n);
            household
                .upsert_event(
                    &mut clock,
                    now as u64,
                    id,
                    event(now + n as i64 * 60_000, false, None),
                )
                .unwrap();
            settings.set_reminder(id, ReminderOffset::AtStart);
        }
        let mut scheduler = RecordingScheduler::default();

        reconcile_reminders(&household, &mut settings, now as u64, &mut scheduler).unwrap();

        assert_eq!(scheduler.scheduled.len(), 64);
        assert_eq!(
            scheduler.scheduled.last().unwrap().trigger_ms,
            now + 64 * 60_000
        );
    }

    #[test]
    fn scheduler_error_is_returned() {
        let now: i64 = 1_700_000_000_000;
        let id = RecordId(1);
        let household = household_with(id, event(now + 3_600_000, false, None));
        let mut settings = settings_with(id, ReminderOffset::AtStart);
        let mut scheduler = RecordingScheduler {
            fail: true,
            ..RecordingScheduler::default()
        };

        let result = reconcile_reminders(&household, &mut settings, now as u64, &mut scheduler);

        assert!(result.is_err());
    }

    #[test]
    fn permission_denial_can_be_retried_on_foreground_reconciliation() {
        let now: i64 = 1_700_000_000_000;
        let id = RecordId(1);
        let household = household_with(id, event(now + 3_600_000, false, None));
        let mut settings = settings_with(id, ReminderOffset::AtStart);
        let mut scheduler = RecordingScheduler {
            status: ReminderStatus::PermissionDenied,
            ..RecordingScheduler::default()
        };

        assert_eq!(
            reconcile_reminders(&household, &mut settings, now as u64, &mut scheduler).unwrap(),
            ReminderStatus::PermissionDenied
        );
        assert!(matches!(
            scheduler.operations.as_slice(),
            [Operation::CancelAll]
        ));
        scheduler.status = ReminderStatus::Ready;
        assert_eq!(
            reconcile_reminders(&household, &mut settings, now as u64, &mut scheduler).unwrap(),
            ReminderStatus::Ready
        );
        assert_eq!(scheduler.scheduled.len(), 1);
    }

    fn event(
        start_ms: i64,
        all_day: bool,
        recurrence: Option<nest_core::recurrence::Recurrence>,
    ) -> EventDraft {
        EventDraft {
            title: "Dinner".to_string(),
            start_ms,
            end_ms: start_ms + 3_600_000,
            all_day,
            zone: "UTC".to_string(),
            notes: String::new(),
            location: String::new(),
            recurrence,
        }
    }

    fn household_with(id: RecordId, draft: EventDraft) -> Household {
        let mut household = Household::default();
        household
            .upsert_event(
                &mut nest_core::clock::Clock::new(nest_core::clock::DeviceId(1), None),
                1_700_000_000_000,
                id,
                draft,
            )
            .unwrap();
        household
    }

    fn settings_with(id: RecordId, offset: ReminderOffset) -> Settings {
        let mut settings = Settings::first_run();
        settings.set_reminder(id, offset);
        settings
    }
}

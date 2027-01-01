//! Ibex's clock callback returns an integer and cannot throw. Refuse at the
//! callable entries before touching it, including during template capture.
use crate::host::TurnCounters;
use ibex_value::Value;
use ibex_vm::builtins::BuiltinId;
use ibex_vm::cap_table::CapCallback;
use ibex_vm::host::HostClock;
use ibex_vm::subsystems::DateHooks;
use ibex_vm::subsystems_init::DATE_HOOKS;
use ibex_vm::Vm;
use std::sync::atomic::Ordering;
use std::sync::Arc;

fn denied(vm: &mut Vm) -> Value {
    vm.make_type_error("Reading time requires the clock grant")
}

static NO_CLOCK: DateHooks = DateHooks {
    call_builtin: |vm, id, this, args| {
        if id == BuiltinId::DateCtor {
            return Err(denied(vm));
        }
        (DATE_HOOKS.call_builtin)(vm, id, this, args)
    },
    construct: |vm, args| {
        if args.is_empty() {
            return Err(denied(vm));
        }
        (DATE_HOOKS.construct)(vm, args)
    },
    ..DATE_HOOKS
};

/// The VM helper reports elapsed milliseconds on a system clock and epoch
/// milliseconds on a fixed clock. Preserve that distinction under a marked clock.
pub(crate) fn now(
    allowed: bool,
    system: impl Fn() -> bool + 'static,
    counters: Arc<TurnCounters>,
) -> CapCallback {
    if !allowed {
        return Box::new(|vm, _, _| Err(denied(vm)));
    }
    Box::new(move |vm, _, _| {
        let ms = if system() {
            counters.clock_reads.fetch_add(1, Ordering::Relaxed);
            vm.start_instant.elapsed().as_secs_f64() * 1000.0
        } else {
            // Date's callback counts this read and sees advances during a suspended call.
            vm.host_env_mut().clock.now_ms() as f64
        };
        Ok(Value::from_f64(ms))
    })
}

/// All realms of one authored test read the same instant and time zone.
#[cfg(feature = "test-zone")]
#[derive(Clone, Debug)]
pub struct TestClock(Arc<TestTime>);

#[cfg(feature = "test-zone")]
#[derive(Debug)]
struct TestTime {
    epoch_ms: std::sync::atomic::AtomicI64,
    zone: tz::TimeZoneRef<'static>,
}

#[cfg(feature = "test-zone")]
impl TestClock {
    /// Start at Unix time zero until the session supplies its first reading.
    pub fn new(zone: tz::TimeZoneRef<'static>) -> Self {
        Self(Arc::new(TestTime {
            epoch_ms: 0.into(),
            zone,
        }))
    }

    pub fn set(&self, epoch_ms: i64) {
        self.0.epoch_ms.store(epoch_ms, Ordering::Relaxed);
    }
}

#[cfg(feature = "test-zone")]
impl PartialEq for TestClock {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Clock {
    System,
    Fixed(i64),
    #[cfg(feature = "test-zone")]
    Test(TestClock),
}

impl Clock {
    /// The Unix time now in milliseconds, unless the system gives it.
    pub(crate) fn fixed(&self) -> Option<i64> {
        match self {
            Self::Fixed(ms) => Some(*ms),
            #[cfg(feature = "test-zone")]
            Self::Test(test) => Some(test.0.epoch_ms.load(Ordering::Relaxed)),
            Self::System => None,
        }
    }
}

pub(crate) fn bind(vm: &mut Vm, allowed: bool, clock: &Clock, counters: Arc<TurnCounters>) {
    // A reset restores the template's functions but keeps the shell's subsystem hooks.
    vm.subsystems.date = Some(if allowed { &DATE_HOOKS } else { &NO_CLOCK });
    #[cfg(any(
        feature = "test-zone",
        target_vendor = "apple",
        target_os = "android",
        target_os = "linux"
    ))]
    {
        vm.host_env_mut().time_zone = if allowed {
            zone::bind(clock, counters.clone())
        } else {
            None
        };
    }
    vm.host_env_mut().clock = if allowed {
        let clock = clock.clone();
        HostClock::Callback(Arc::new(move || {
            counters.clock_reads.fetch_add(1, Ordering::Relaxed);
            clock.fixed().unwrap_or_else(|| HostClock::System.now_ms())
        }))
    } else {
        HostClock::Fixed(0)
    };
}

#[cfg(any(
    feature = "test-zone",
    target_vendor = "apple",
    target_os = "android",
    target_os = "linux"
))]
mod zone {
    use super::*;
    use ibex_vm::host::TimeZone;

    /// A local field of an explicit date can depend on device settings even when
    /// the module never calls Date.now(). Mark that read before template capture.
    #[derive(Debug)]
    struct Zone<T> {
        counters: Arc<TurnCounters>,
        rules: T,
    }

    pub(super) fn bind(
        clock: &Clock,
        counters: Arc<TurnCounters>,
    ) -> Option<ibex_vm::host::HostTimeZone> {
        let zone: Arc<dyn TimeZone> = match clock {
            #[cfg(feature = "test-zone")]
            Clock::Test(test) => Arc::new(Zone {
                counters,
                rules: test.clone(),
            }),
            #[cfg(any(target_vendor = "apple", target_os = "android", target_os = "linux"))]
            Clock::System => Arc::new(Zone {
                counters,
                rules: Device,
            }),
            _ => return None,
        };
        Some(ibex_vm::host::HostTimeZone::new(zone))
    }

    trait Rules: std::fmt::Debug + Send + Sync {
        fn offset(&self, utc_ms: i64) -> i32;
    }

    #[cfg(feature = "test-zone")]
    impl Rules for TestClock {
        fn offset(&self, utc_ms: i64) -> i32 {
            self.0
                .zone
                .find_local_time_type(utc_ms.div_euclid(1000))
                .map_or(0, |local| local.ut_offset())
        }
    }

    #[cfg(any(target_vendor = "apple", target_os = "android", target_os = "linux"))]
    #[derive(Debug)]
    struct Device;

    #[cfg(any(target_vendor = "apple", target_os = "android", target_os = "linux"))]
    impl Rules for Device {
        fn offset(&self, utc_ms: i64) -> i32 {
            let seconds = match utc_ms.div_euclid(1000).try_into() {
                Ok(seconds) => seconds,
                Err(_) => return 0,
            };
            let mut local = std::mem::MaybeUninit::<libc::tm>::uninit();
            // SAFETY: localtime_r initializes the record on success. Only copy the
            // numeric offset, since a zone change can invalidate the name pointer.
            unsafe {
                if libc::localtime_r(&seconds, local.as_mut_ptr()).is_null() {
                    return 0;
                }
                local.assume_init().tm_gmtoff as i32
            }
        }
    }

    impl<T: Rules> TimeZone for Zone<T> {
        fn offset_seconds(&self, utc_ms: i64) -> i32 {
            self.counters.clock_reads.fetch_add(1, Ordering::Relaxed);
            self.rules.offset(utc_ms)
        }

        fn local_offset_seconds(&self, wall_ms: i64) -> i32 {
            self.counters.clock_reads.fetch_add(1, Ordering::Relaxed);
            // ECMA-262 UTC(t) uses the earlier offset in a repeated or skipped
            // hour. Start before the transition and check which instants map back.
            let before = self.rules.offset(wall_ms.saturating_sub(86_400_000));
            let at = |seconds: i32| {
                self.rules
                    .offset(wall_ms.saturating_sub(i64::from(seconds) * 1000))
            };
            let after = at(before);
            if after != before && at(after) == after {
                after
            } else {
                before
            }
        }

        fn display_name(&self, utc_ms: i64) -> String {
            let minutes = self.offset_seconds(utc_ms) / 60;
            let sign = if minutes < 0 { '-' } else { '+' };
            let abs = minutes.abs();
            format!("GMT{sign}{:02}:{:02}", abs / 60, abs % 60)
        }

        // Named zones belong to the separately linked Intl catalogue.
        fn name(&self) -> &str {
            "local"
        }

        fn lookup(&self, _: &str) -> Option<Arc<dyn TimeZone>> {
            None
        }
    }
}

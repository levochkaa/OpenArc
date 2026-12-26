//! The clock the interface times its motion and waits by. The app's is the system's. A windowless check
//! ([`crate::ui_check`]) moves it by hand, together with GPUI's timers, so an animation takes no real time and every
//! run draws the same frames.

#[cfg(not(feature = "ui-check"))]
pub use std::time::Instant;

#[cfg(feature = "ui-check")]
pub use held::{Instant, advance};

#[cfg(feature = "ui-check")]
mod held {
    use std::{
        ops::{Add, AddAssign, Sub, SubAssign},
        sync::{
            LazyLock,
            atomic::{AtomicU64, Ordering},
        },
        time::{Duration, Instant as SystemInstant},
    };

    static START: LazyLock<SystemInstant> = LazyLock::new(SystemInstant::now);
    static PASSED: AtomicU64 = AtomicU64::new(0);

    /// Moves the clock on.
    pub fn advance(by: Duration) {
        PASSED.fetch_add(by.as_nanos() as u64, Ordering::Relaxed);
    }

    /// [`std::time::Instant`] on the check's clock.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct Instant(SystemInstant);

    impl Instant {
        pub fn now() -> Self {
            Self(*START + Duration::from_nanos(PASSED.load(Ordering::Relaxed)))
        }

        pub fn elapsed(&self) -> Duration {
            Self::now() - *self
        }

        pub fn duration_since(&self, earlier: Self) -> Duration {
            self.0.duration_since(earlier.0)
        }

        pub fn saturating_duration_since(&self, earlier: Self) -> Duration {
            self.0.saturating_duration_since(earlier.0)
        }

        pub fn checked_duration_since(&self, earlier: Self) -> Option<Duration> {
            self.0.checked_duration_since(earlier.0)
        }

        pub fn checked_add(&self, by: Duration) -> Option<Self> {
            self.0.checked_add(by).map(Self)
        }

        pub fn checked_sub(&self, by: Duration) -> Option<Self> {
            self.0.checked_sub(by).map(Self)
        }
    }

    impl Add<Duration> for Instant {
        type Output = Self;

        fn add(self, by: Duration) -> Self {
            Self(self.0 + by)
        }
    }

    impl AddAssign<Duration> for Instant {
        fn add_assign(&mut self, by: Duration) {
            self.0 += by;
        }
    }

    impl Sub<Duration> for Instant {
        type Output = Self;

        fn sub(self, by: Duration) -> Self {
            Self(self.0 - by)
        }
    }

    impl SubAssign<Duration> for Instant {
        fn sub_assign(&mut self, by: Duration) {
            self.0 -= by;
        }
    }

    impl Sub for Instant {
        type Output = Duration;

        fn sub(self, earlier: Self) -> Duration {
            self.0 - earlier.0
        }
    }
}

/// A file of the interface that takes the system's clock would make the windowless check wait and flicker.
#[cfg(test)]
#[test]
fn the_interface_takes_its_time_from_this_clock() {
    fn sources(directory: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(directory).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                found.push(path);
            }
        }
    }
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![source.join("session.rs")];
    for part in ["agent", "session", "ui"] {
        sources(&source.join(part), &mut files);
    }
    let takes_the_systems = |text: &str| {
        text.contains("std::time::Instant")
            || text.split("use std::").skip(1).any(|statement| {
                let statement = statement.split(';').next().unwrap_or_default();
                statement.split(|c: char| !c.is_alphanumeric()).any(|word| word == "Instant")
            })
    };
    assert!(takes_the_systems("use std::{\n    time::{Duration, Instant},\n};"));
    let wrong: Vec<_> =
        files.iter().filter(|path| std::fs::read_to_string(path).is_ok_and(|text| takes_the_systems(&text))).collect();
    assert!(wrong.is_empty(), "take crate::clock::Instant in {wrong:?}");
}

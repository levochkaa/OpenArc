pub(super) const MEMORY_LIMIT: usize = 256 << 20;

#[derive(Clone, Copy)]
pub(super) struct Isolation {
    pub(super) container: u32,
    pub(super) less_privileged: u32,
    pub(super) capabilities: u32,
    pub(super) child_policy: u32,
    pub(super) same_package: bool,
    pub(super) in_job: bool,
    pub(super) limit_flags_match: bool,
    pub(super) process_limit: u32,
    pub(super) memory_limit: usize,
}

impl Isolation {
    pub(super) fn check(self) -> Result<(), &'static str> {
        if self.container != 1 {
            return Err("not an AppContainer");
        }
        if self.less_privileged != 1 {
            return Err("not a less privileged AppContainer");
        }
        if self.capabilities != 0 {
            return Err("unexpected capabilities");
        }
        // PROCESS_MITIGATION_CHILD_PROCESS_POLICY.NoChildProcessCreation, with no exceptions.
        if self.child_policy != 1 {
            return Err("unexpected child process policy");
        }
        if !self.same_package {
            return Err("wrong package SID");
        }
        if !self.in_job {
            return Err("outside the private job");
        }
        if !self.limit_flags_match || self.process_limit != 1 || self.memory_limit != MEMORY_LIMIT {
            return Err("unexpected job limits");
        }
        Ok(())
    }
}

#[test]
fn require_every_constraint_before_resume() {
    let ok = Isolation {
        container: 1,
        less_privileged: 1,
        capabilities: 0,
        child_policy: 1,
        same_package: true,
        in_job: true,
        limit_flags_match: true,
        process_limit: 1,
        memory_limit: 256 << 20,
    };
    ok.check().unwrap();
    for invalid in [
        Isolation { container: 0, ..ok },
        Isolation { less_privileged: 0, ..ok },
        Isolation { less_privileged: 2, ..ok },
        Isolation { capabilities: 1, ..ok },
        Isolation { child_policy: 0, ..ok },
        Isolation { child_policy: 5, ..ok },
        Isolation { same_package: false, ..ok },
        Isolation { in_job: false, ..ok },
        Isolation { limit_flags_match: false, ..ok },
        Isolation { process_limit: 0, ..ok },
        Isolation { process_limit: 2, ..ok },
        Isolation { memory_limit: 0, ..ok },
        Isolation { memory_limit: (256 << 20) + 1, ..ok },
    ] {
        assert!(invalid.check().is_err());
    }
}

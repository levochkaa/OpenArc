//! Windows launch experiment, deliberately outside the browser and the QuickJS host.
//! See docs/windows-plugin-sandbox.md before running the ignored test.

#[cfg(windows)]
#[path = "windows_plugin_sandbox/probe.rs"]
mod probe;

#[derive(Clone, Copy)]
struct Isolation {
    container: u32,
    less_privileged: u32,
    capabilities: u32,
    child_policy: u32,
    same_package: bool,
    in_job: bool,
}

impl Isolation {
    fn check(self) -> Result<(), &'static str> {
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
    ] {
        assert!(invalid.check().is_err());
    }
}

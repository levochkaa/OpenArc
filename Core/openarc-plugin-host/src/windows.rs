//! Build diagnostic only. A working interpreter says nothing about process isolation.

use std::ffi::{OsStr, OsString};
use std::process::ExitCode;

use rquickjs::{Context, Runtime, context::intrinsic::Eval};

pub(super) fn run(mut args: impl Iterator<Item = OsString>) -> ExitCode {
    if args.next().as_deref() != Some(OsStr::new("--self-test")) || args.next().is_some() {
        eprintln!("Windows plugin execution is disabled. Only --self-test is available.");
        return ExitCode::from(2);
    }
    if matches!(evaluate_constant(), Ok(42)) {
        println!("QuickJS self-test passed. Windows plugin execution remains disabled.");
        ExitCode::SUCCESS
    } else {
        eprintln!("QuickJS self-test failed.");
        ExitCode::FAILURE
    }
}

fn evaluate_constant() -> rquickjs::Result<i32> {
    let runtime = Runtime::new()?;
    runtime.set_memory_limit(16 << 20);
    runtime.set_max_stack_size(1 << 20);
    let context = Context::custom::<Eval>(&runtime)?;
    context.with(|ctx| ctx.eval("6 * 7"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_test_runs_only_the_compiled_in_expression() {
        assert_eq!(run([OsString::from("--self-test")].into_iter()), ExitCode::SUCCESS);
        for args in [
            &[][..],
            &["--main", "main.js"],
            &["--linux-entry", "main.js"],
            &["--probe-linux-v1"],
            &["--self-test", "--self-test"],
            &["--self-test", "--main", "main.js"],
            &["--main", "main.js", "--self-test"],
            &["--self-test", "--memory-mb", "16"],
            &["--self-test=42"],
        ] {
            assert_eq!(run(args.iter().map(OsString::from)), ExitCode::from(2));
        }
    }
}

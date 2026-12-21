//! Build diagnostic only. A working interpreter says nothing about process isolation.

use std::ffi::{OsStr, OsString};
use std::process::ExitCode;

use rquickjs::{Context, Runtime};

pub(super) fn run(mut args: impl Iterator<Item = OsString>) -> ExitCode {
    if args.next().as_deref() != Some(OsStr::new("--self-test")) || args.next().is_some() {
        eprintln!("Windows plugin execution is disabled. Only --self-test is available.");
        return ExitCode::from(2);
    }
    if matches!(sdk_round_trip(), Ok(true)) && crate::repl::self_test() {
        println!("QuickJS SDK and REPL self-test passed. Windows plugin execution remains disabled.");
        ExitCode::SUCCESS
    } else {
        eprintln!("QuickJS self-test failed.");
        ExitCode::FAILURE
    }
}

fn sdk_round_trip() -> rquickjs::Result<bool> {
    let runtime = Runtime::new()?;
    runtime.set_memory_limit(16 << 20);
    runtime.set_max_stack_size(1 << 20);
    let context = Context::full(&runtime)?;
    context.with(|ctx| {
        // Use the actual SDK and command dispatcher with a fixed in-memory sink.
        ctx.eval::<(), _>(include_str!("prelude.js"))?;
        ctx.eval::<(), _>(
            r#"
            globalThis.__host_send = line => globalThis.response = line;
            definePlugin({ commands: { check: async () => 6 * 7 } });
            __openarc_receive('{"call":1,"command":"check"}');
        "#,
        )?;
        if ctx.drain_jobs().is_err() {
            return Ok(false);
        }
        let line = ctx.eval::<String, _>("response")?;
        Ok(serde_json::from_str::<serde_json::Value>(&line).ok() == Some(serde_json::json!({"reply":1,"result":42})))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_test_runs_only_the_compiled_in_checks() {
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

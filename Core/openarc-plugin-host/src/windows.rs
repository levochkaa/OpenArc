//! Windows accepts external code only through the browser's LPAC launch protocol.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::process::ExitCode;
#[cfg(not(target_os = "linux"))]
use std::{fs::File, io::Write};

use rquickjs::{Context, Runtime};

pub(super) fn run(mut args: impl Iterator<Item = OsString>) -> ExitCode {
    let Some(arg) = args.next() else { return ExitCode::from(2) };
    if args.next().is_some() {
        return ExitCode::from(2);
    }
    #[cfg(windows)]
    if arg == OsStr::new("--windows-lpac-v1") {
        return match launch(&mut io::stdin().lock()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("QuickJS host: {error}");
                ExitCode::from(2)
            }
        };
    }
    if arg != OsStr::new("--self-test") {
        return ExitCode::from(2);
    }
    if matches!(sdk_round_trip(), Ok(true)) && crate::repl::self_test() {
        println!("QuickJS SDK and REPL self-test passed.");
        ExitCode::SUCCESS
    } else {
        eprintln!("QuickJS self-test failed.");
        ExitCode::FAILURE
    }
}

#[cfg(windows)]
fn launch(bootstrap: &mut impl Read) -> io::Result<()> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, RawHandle};
    use windows_sys::Win32::{
        Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, GetHandleInformation, HANDLE_FLAG_INHERIT},
        Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType},
        System::Threading::GetCurrentProcess,
    };

    crate::token::verify_current_process()?;
    // Only the bootstrap pipe is inherited. The browser duplicates two private, non-inheritable
    // pipe ends into this process and sends their process-local values over the bootstrap pipe.
    let handles = read_handles(bootstrap)?;
    let stdio = [io::stdin().as_raw_handle(), io::stdout().as_raw_handle(), io::stderr().as_raw_handle()];
    let pipe = |value: usize| -> io::Result<File> {
        let handle = value as RawHandle;
        let mut flags = 0;
        // SAFETY: These queries reject invalid handles. The output points to a local DWORD.
        if stdio.contains(&handle)
            || unsafe {
                GetHandleInformation(handle, &mut flags) == 0
                    || flags & HANDLE_FLAG_INHERIT != 0
                    || GetFileType(handle) != FILE_TYPE_PIPE
            }
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut copy = std::ptr::null_mut();
        // SAFETY: Duplicate into this process to give File a uniquely owned handle, even if the
        // bootstrap named a handle owned elsewhere. The originals close on process exit.
        unsafe {
            let process = GetCurrentProcess();
            if DuplicateHandle(process, handle, process, &mut copy, 0, 0, DUPLICATE_SAME_ACCESS) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(File::from_raw_handle(copy))
        }
    };
    serve(pipe(handles[0])?, pipe(handles[1])?)
}

fn read_handles(input: &mut impl Read) -> io::Result<[usize; 2]> {
    let mut handles = [0; 2];
    for handle in &mut handles {
        let mut bytes = [0; 8];
        input.read_exact(&mut bytes)?;
        *handle = usize::try_from(u64::from_le_bytes(bytes)).map_err(|_| io::ErrorKind::InvalidInput)?;
        if *handle == 0 || *handle == usize::MAX {
            return Err(io::ErrorKind::InvalidInput.into());
        }
    }
    if handles[0] == handles[1] {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(handles)
}

// A zero length selects the REPL. Never open a plugin path or read beyond the source into JSON.
fn read_source(input: &mut impl Read) -> io::Result<Option<String>> {
    let mut bytes = [0; 4];
    input.read_exact(&mut bytes)?;
    let len = u32::from_le_bytes(bytes) as usize;
    if len == 0 {
        return Ok(None);
    }
    if len > crate::LINE_LIMIT {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut source = vec![0; len];
    input.read_exact(&mut source)?;
    String::from_utf8(source).map(Some).map_err(|_| io::ErrorKind::InvalidData.into())
}

// Linux unit tests exercise framing separately. Running the Linux host installs process-wide seccomp.
#[cfg(not(target_os = "linux"))]
fn serve(mut reader: File, mut writer: File) -> io::Result<()> {
    writer.write_all(b"openarc-lpac-v1\n")?;
    match read_source(&mut reader)? {
        Some(source) => crate::run_plugin(reader, writer, source, 128),
        None => match crate::repl::serve(reader, writer) {
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => (),
            result => return result,
        },
    }
    Ok(())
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
            &["--agent-repl"],
            &["--windows-lpac-v1", "--main", "main.js"],
            &["--windows-lpac-v1", "--self-test"],
            &["--self-test", "--self-test"],
            &["--self-test", "--main", "main.js"],
            &["--main", "main.js", "--self-test"],
            &["--self-test", "--memory-mb", "16"],
            &["--self-test=42"],
        ] {
            assert_eq!(run(args.iter().map(OsString::from)), ExitCode::from(2));
        }
    }

    #[cfg(windows)]
    #[test]
    fn desktop_launch_refuses_before_reading_the_bootstrap() {
        let mut input = io::Cursor::new([0; 16]);
        assert_eq!(launch(&mut input).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(input.position(), 0);
    }

    #[test]
    fn requires_two_distinct_handles_and_a_complete_source() {
        let pair = |a: u64, b: u64| [a.to_le_bytes(), b.to_le_bytes()].concat();
        assert_eq!(read_handles(&mut pair(256, 12).as_slice()).unwrap(), [256, 12]);
        for malformed in [pair(0, 4), pair(1, u64::MAX), pair(4, 4), vec![1; 15]] {
            assert!(read_handles(&mut malformed.as_slice()).is_err());
        }

        assert_eq!(read_source(&mut &[0; 4][..]).unwrap(), None);
        let mut pipelined = &b"\x02\0\0\0\xc3\xa9{}\n"[..];
        assert_eq!(read_source(&mut pipelined).unwrap().as_deref(), Some("é"));
        assert_eq!(pipelined, b"{}\n");
        for malformed in [&b"\x01\0\0"[..], b"\x01\0\0\0\xff", b"\x02\0\0\0x"] {
            assert!(read_source(&mut &malformed[..]).is_err());
        }
        let limit = crate::LINE_LIMIT as u32;
        assert_eq!(
            read_source(&mut (limit + 1).to_le_bytes().as_slice()).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        let bytes = limit.to_le_bytes();
        let mut maximum = bytes.as_slice().chain(io::repeat(b'x'));
        assert_eq!(read_source(&mut maximum).unwrap().unwrap().len(), crate::LINE_LIMIT);
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn separate_pipes_exchange_real_plugin_and_repl_messages() {
        use serde_json::{Value, json};
        use std::io::{BufRead, BufReader};
        #[cfg(unix)]
        use std::os::fd::OwnedFd as Owned;
        #[cfg(windows)]
        use std::os::windows::io::OwnedHandle as Owned;

        let exchange = |source: &[u8], messages: &[Value]| {
            let (input, mut commands) = io::pipe().unwrap();
            let (replies, output) = io::pipe().unwrap();
            commands.write_all(&(source.len() as u32).to_le_bytes()).unwrap();
            commands.write_all(source).unwrap();
            for message in messages {
                writeln!(commands, "{message}").unwrap();
            }
            drop(commands);
            serve(File::from(Owned::from(input)), File::from(Owned::from(output))).unwrap();
            let mut lines = BufReader::new(replies).lines();
            assert_eq!(lines.next().unwrap().unwrap(), "openarc-lpac-v1");
            lines.map(|line| serde_json::from_str::<Value>(&line.unwrap()).unwrap()).collect::<Vec<_>>()
        };
        assert_eq!(
            exchange(b"definePlugin({commands:{check:async()=>6*7}});", &[json!({"call":1, "command":"check"})]),
            [json!({"ready":true, "commands":["check"], "views":[], "decide":[]}), json!({"reply":1,"result":42})]
        );
        assert_eq!(
            exchange(
                b"",
                &[
                    json!({"call":7, "code":"const text=page.read(); text.length"}),
                    json!({"id":1, "result":{"text":"hello"}})
                ]
            ),
            [
                json!({"ready":true}),
                json!({"id":1,"method":"read","params":{}}),
                json!({"reply":7,"result":{"text":"5"}})
            ]
        );
    }
}

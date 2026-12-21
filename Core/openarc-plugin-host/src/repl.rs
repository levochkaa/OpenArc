//! One QuickJS global environment per conversation. The channel is synchronous on purpose:
//! browser actions run in order and cannot outlive the snippet that requested them.
#[cfg(unix)]
use crate::transport::{next_message, write_message};
use rquickjs::{CatchResultExt, Context, Function, Object, Runtime, Value as JsValue};
#[cfg(any(unix, test))]
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    io,
    rc::Rc,
    time::{Duration, Instant},
};

#[cfg(unix)]
use std::{fs::File, io::BufReader};

const CPU_WINDOW: Duration = Duration::from_secs(3);
const OUTPUT_LIMIT: usize = 256 * 1024;

#[cfg(unix)]
struct Channel {
    input: BufReader<File>,
    output: File,
    sequence: u64,
}

#[cfg(unix)]
impl Channel {
    fn receive(&mut self) -> io::Result<Value> {
        let line = next_message(&mut self.input)?.ok_or(io::ErrorKind::UnexpectedEof)?;
        Ok(serde_json::from_str(&line)?)
    }

    fn call(&mut self, method: String, params: String) -> io::Result<String> {
        let params: Value = serde_json::from_str(&params)?;
        if !params.is_object() || params.to_string().len() > OUTPUT_LIMIT || method.len() > 64 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.sequence += 1;
        let request = json!({"id": self.sequence, "method": method, "params": params});
        write_message(&mut self.output, &request.to_string())?;
        let response = self.receive()?;
        if response["id"] != self.sequence {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(response.to_string())
    }
}

struct Session {
    context: Context,
    deadline: Rc<Cell<Instant>>,
    output: Rc<RefCell<String>>,
}

impl Session {
    fn new(mut call: impl FnMut(String, String) -> io::Result<String> + 'static) -> rquickjs::Result<Self> {
        let runtime = Runtime::new()?;
        runtime.set_memory_limit(64 << 20);
        runtime.set_max_stack_size(1 << 20);
        let deadline = Rc::new(Cell::new(Instant::now() + CPU_WINDOW));
        let interrupt_at = deadline.clone();
        runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= interrupt_at.get())));
        let context = Context::full(&runtime)?;
        let output = Rc::new(RefCell::new(String::new()));
        context.with(|ctx| {
            let deadline = deadline.clone();
            let request = Function::new(
                ctx.clone(),
                rquickjs::function::MutFn::new(move |method: String, params: String| {
                    let start = Instant::now();
                    let answer = call(method, params);
                    // Waiting for the browser doesn't consume the JavaScript time budget.
                    deadline.set(deadline.get() + start.elapsed());
                    answer.unwrap_or_else(|_| r#"{"error":"Invalid or oversized browser request."}"#.into())
                }),
            )?;
            let buffer = output.clone();
            let print = Function::new(ctx.clone(), move |line: String| {
                let mut out = buffer.borrow_mut();
                if out.len() + line.len() + 1 > OUTPUT_LIMIT {
                    return false;
                }
                if !out.is_empty() {
                    out.push('\n')
                }
                out.push_str(&line);
                true
            })?;
            let install: Function = ctx.eval(include_str!("repl.js"))?;
            install.call::<_, ()>((request, print))
        })?;
        Ok(Self { context, deadline, output })
    }

    fn eval(&self, code: &str) -> Result<String, String> {
        self.deadline.set(Instant::now() + CPU_WINDOW);
        self.output.borrow_mut().clear();
        self.context.with(|ctx| {
            let execute = || -> rquickjs::Result<()> {
                // Global script evaluation keeps let/const/function bindings across calls.
                // QuickJS wraps the completion value for top-level await in {value}.
                let result: Object = ctx.eval_promise(code)?.finish()?;
                let value: JsValue = result.get("value")?;
                if self.output.borrow().is_empty() && !value.is_undefined() {
                    let display: Function = ctx.globals().get("display")?;
                    display.call::<_, ()>((value,))?;
                }
                Ok(())
            };
            let result = execute().catch(&ctx).map_err(|e| e.to_string());
            // A detached promise must not issue browser calls in the next turn.
            ctx.drain_jobs().map_err(|e| e.to_string())?;
            result
        })?;
        Ok(self.output.take())
    }
}

#[cfg(unix)]
pub(super) fn run(channel: File) -> io::Result<()> {
    let reader = channel.try_clone()?;
    #[cfg(target_os = "linux")]
    {
        use std::{io::Write as _, os::fd::AsRawFd as _};
        // No plugin source to read. Confine before creating QuickJS or accepting any code.
        if !crate::linux::confine(reader.as_raw_fd()) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        (&channel).write_all(b"openarc-seccomp-v1\n")?;
    }
    serve(reader, channel)
}

#[cfg(unix)]
fn serve(reader: File, channel: File) -> io::Result<()> {
    let channel = Rc::new(RefCell::new(Channel { input: BufReader::new(reader), output: channel, sequence: 0 }));
    let calls = channel.clone();
    let session = Session::new(move |method, params| calls.borrow_mut().call(method, params))
        .map_err(|e| io::Error::other(e.to_string()))?;
    write_message(&mut channel.borrow_mut().output, r#"{"ready":true}"#)?;
    loop {
        let message = channel.borrow_mut().receive()?;
        let id = &message["call"];
        let code = message["code"].as_str().ok_or(io::ErrorKind::InvalidData)?;
        let reply = match session.eval(code) {
            Ok(text) => json!({"reply":id,"result":{"text":text}}),
            Err(error) => json!({"reply":id,"error":error}),
        };
        write_message(&mut channel.borrow_mut().output, &reply.to_string())?;
    }
}

/// The Windows build diagnostic takes no script, channel, environment or browser input.
#[cfg(any(windows, test))]
pub(super) fn self_test() -> bool {
    let Ok(session) = Session::new(|_, _| Err(io::ErrorKind::PermissionDenied.into())) else { return false };
    session.eval("const x = await Promise.resolve(6)").is_ok()
        && session.eval("x * 7").as_deref() == Ok("42")
        && session.eval("typeof process + '/' + typeof require").as_deref() == Ok("undefined/undefined")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn isolated() -> Session {
        Session::new(|_, _| panic!("unexpected browser call")).unwrap()
    }

    #[test]
    fn bindings_survive_await_errors_and_navigation_but_are_local_to_one_context() {
        let session = Session::new(|method, params| {
            assert_eq!(method, "navigate");
            assert_eq!(params, r#"{"url":"https://example.org"}"#);
            Ok(r#"{"result":{"title":"Example"}}"#.into())
        })
        .unwrap();
        session.eval("const titles = []; function record(t) { titles.push(t) }").unwrap();
        session.eval("let tab = await page.goto('https://example.org'); record(tab.title)").unwrap();
        assert!(session.eval("const titles = []").is_err());
        assert_eq!(session.eval("display(titles); console.log(titles.length)").unwrap(), "[\"Example\"]\n1");
        assert_eq!(isolated().eval("typeof titles").unwrap(), "undefined");
    }

    #[test]
    fn passes_arguments_as_data_and_surfaces_browser_errors() {
        let session = Session::new(|method, params| {
            if method == "eval" {
                let args: Value = serde_json::from_str(&params).unwrap();
                assert!(args["script"].as_str().unwrap().ends_with(r#"(...["a\"b"])"#));
                return Ok(r#"{"result":{"value":42}}"#.into());
            }
            assert_eq!(method, "fill");
            assert_eq!(serde_json::from_str::<Value>(&params).unwrap(), json!({"ref":"@e4","text":"A"}));
            Ok(r#"{"error":"missing element"}"#.into())
        })
        .unwrap();
        assert_eq!(session.eval(r#"page.evaluate(x=>x, 'a"b')"#).unwrap(), "42");
        assert!(session.eval("page.fill('@e4','A')").unwrap_err().contains("missing element"));
        assert_eq!(session.eval("1+1").unwrap(), "2");
    }

    #[test]
    fn select_aliases_and_mouse_gestures_use_the_existing_page_actions() {
        let mut expected = [
            ("choose", json!({"ref":"@e2","values":["Q3"]})),
            ("choose", json!({"selector":"#month","values":["Jan","Feb"]})),
            ("mouse", json!({"action":"click","x":2,"y":3})),
            ("mouse", json!({"action":"move","x":4,"y":5})),
            ("mouse", json!({"action":"drag","tab":"t1","x":4,"y":5,"toX":30,"toY":20})),
            ("mouse", json!({"action":"move","x":6,"y":7})),
            ("use", json!({"tab":"t2"})),
        ]
        .into_iter();
        let session = Session::new(move |method, params| {
            let (action, args) = expected.next().unwrap();
            assert_eq!(method, action);
            assert_eq!(serde_json::from_str::<Value>(&params).unwrap(), args);
            Ok(r#"{"result":{"tab":"t1"}}"#.into())
        })
        .unwrap();
        session.eval("page.select({ref:'e2', value:'Q3'})").unwrap();
        session.eval("page.selectOption('#month', [{label:'Jan'}, {value:'Feb'}])").unwrap();
        assert!(session.eval("page.choose('#month')").is_err());
        session.eval("const m = page.mouse; m.click(2,3); m.move(4,5); m.down()").unwrap();
        session.eval("m.move(30,20,{steps:10}); m.up()").unwrap();
        assert!(session.eval("m.up()").is_err());
        session.eval("m.move(6,7); m.down(); page.use('t2')").unwrap();
        assert!(session.eval("m.up()").is_err());
    }

    #[test]
    fn no_ambient_io_or_unbounded_output() {
        let session = isolated();
        assert_eq!(
            session
                .eval("[typeof fetch,typeof process,typeof require,typeof document,typeof request].join(',')")
                .unwrap(),
            "undefined,undefined,undefined,undefined,undefined"
        );
        assert!(session.eval("display('x'.repeat(300000))").is_err());
        assert!(session.eval("await new Promise(() => {})").is_err());
        assert_eq!(session.eval("3+4").unwrap(), "7");
    }

    #[cfg(unix)]
    #[test]
    fn real_channel_handles_calls_and_eof() {
        use std::os::fd::OwnedFd;
        use std::os::unix::net::UnixStream;
        let (a, b) = UnixStream::pair().unwrap();
        a.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
        let worker = std::thread::spawn(move || {
            let channel = File::from(OwnedFd::from(b));
            serve(channel.try_clone().unwrap(), channel)
        });
        let mut ch = Channel {
            input: BufReader::new(File::from(OwnedFd::from(a.try_clone().unwrap()))),
            output: File::from(OwnedFd::from(a)),
            sequence: 0,
        };
        assert_eq!(ch.receive().unwrap()["ready"], true);
        write_message(&mut ch.output, r#"{"call":7,"code":"const text = page.read(); text.length"}"#).unwrap();
        assert_eq!(ch.receive().unwrap(), json!({"id":1,"method":"read","params":{}}));
        write_message(&mut ch.output, r#"{"id":1,"result":{"text":"hello"}}"#).unwrap();
        assert_eq!(ch.receive().unwrap(), json!({"reply":7,"result":{"text":"5"}}));
        drop(ch);
        assert_eq!(worker.join().unwrap().unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
    }
}

//! `openarc repl` and the MCP tool `browser_repl` (docs/agent-access.md): JavaScript an agent runs in an interpreter
//! of its session, whose bindings stay from one command to the next. The interpreter is the plugin host without a
//! plugin (`openarc-plugin-host --agent-repl`), sandboxed and untrusted: what it asks for comes back here, where
//! each request is bound to the session's own tabs.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use super::*;

/// The most code one command runs, and the most a request of the interpreter may answer with.
const CODE_LIMIT: usize = 128 * 1024;
const RESULT_LIMIT: usize = 1024 * 1024;
const MAXIMUM: usize = 8;

/// One interpreter, owned by an agent's session, whatever document its tabs show.
pub(in crate::agent) struct Repl {
    host: crate::plugins::ReplHost,
    caller: Option<Caller>,
    busy: Cell<bool>,
    /// The last screenshot the code took, which goes back with the command's answer.
    image: RefCell<Option<Value>>,
    profile: RefCell<Option<Value>>,
}

impl Repl {
    pub(in crate::agent) fn stop(&self) {
        self.host.stop();
    }
}

/// Ends every interpreter: the socket closed, or agent access was turned off.
pub(in crate::agent) fn stop_all(service: &mut Service) {
    for (_, repl) in service.repls.drain() {
        repl.host.stop();
    }
}

fn forget(cx: &AsyncApp, name: &str, repl: &Rc<Repl>) {
    repl.host.stop();
    cx.update_global::<Agents, _>(|agents, _| {
        if agents.service.repls.get(name).is_some_and(|current| Rc::ptr_eq(current, repl)) {
            agents.service.repls.remove(name);
        }
    });
}

pub(super) async fn repl(cx: &AsyncApp, params: &Params, caller: Option<&Caller>) -> Answer {
    let name =
        session_of(params).ok_or("Set OPENARC_SESSION once for this conversation, then run openarc repl again.")?;
    let existing = cx.update(|cx| cx.global::<Agents>().service.repls.get(&name).cloned());
    if let Some(previous) = &existing {
        if previous.caller.as_ref().map(|caller| &caller.key) != caller.map(|caller| &caller.key) {
            return Err("Another caller owns this REPL. Use a different OPENARC_SESSION.".into());
        }
        if previous.busy.get() {
            return Err("This session is already running JavaScript.".into());
        }
    }
    let mut existing = existing;
    if flag(params, "reset") {
        if let Some(previous) = existing.take() {
            forget(cx, &name, &previous);
        }
        if !params.contains_key("code") {
            return Ok(json!({"text": "REPL reset. Tabs unchanged."}));
        }
    }
    let code = required(params, "code")?;
    if code.len() > CODE_LIMIT {
        return Err("Limit REPL code to 128 KiB.".into());
    }
    let interpreter = match existing {
        Some(interpreter) => interpreter,
        None => start(cx, &name, caller)?,
    };
    *interpreter.profile.borrow_mut() = params.get("profile").cloned();
    interpreter.busy.set(true);
    let outcome = interpreter.host.run(code, cx).await;
    interpreter.busy.set(false);
    *interpreter.profile.borrow_mut() = None;
    let image = interpreter.image.borrow_mut().take();
    match outcome {
        Ok(value) => {
            let mut result = value.as_object().cloned().unwrap_or_default();
            match image {
                Some(image) => result.insert("data".into(), image),
                None => result.remove("data"),
            };
            Ok(result.into())
        }
        Err(crate::plugins::ReplError::Code(message)) => Err(message),
        Err(crate::plugins::ReplError::Host) => {
            forget(cx, &name, &interpreter);
            Err("JavaScript host stopped or timed out. Its REPL was reset.".into())
        }
    }
}

/// A new interpreter for the session, answering its requests until it exits.
fn start(cx: &AsyncApp, name: &str, caller: Option<&Caller>) -> Result<Rc<Repl>, String> {
    if cx.update(|cx| cx.global::<Agents>().service.repls.len()) >= MAXIMUM {
        return Err("Eight REPLs are active. Reset an unused session first.".into());
    }
    let (host, requests) = crate::plugins::ReplHost::start()?;
    let interpreter = Rc::new(Repl {
        host,
        caller: caller.cloned(),
        busy: Cell::new(false),
        image: RefCell::new(None),
        profile: RefCell::new(None),
    });
    cx.update_global::<Agents, _>(|agents, _| agents.service.repls.insert(name.to_owned(), interpreter.clone()));
    let (name, weak) = (name.to_owned(), Rc::downgrade(&interpreter));
    cx.spawn(async move |cx| {
        while let Ok(request) = requests.recv().await {
            let Some(interpreter) = weak.upgrade() else { break };
            let current = cx.update(|cx| {
                cx.global::<Agents>().service.repls.get(&name).is_some_and(|it| Rc::ptr_eq(it, &interpreter))
            });
            if !current || !interpreter.busy.get() {
                continue;
            }
            let reply = match action(cx, &name, &interpreter, &request.method, &request.params).await {
                Ok(value) => {
                    let answer = json!({ "id": request.id, "result": value });
                    if answer.to_string().len() > RESULT_LIMIT {
                        json!({ "id": request.id, "error": "Result too large. Narrow the selection to 1 MiB." })
                    } else {
                        answer
                    }
                }
                Err(message) => json!({ "id": request.id, "error": message }),
            };
            interpreter.host.answer(&reply);
        }
    })
    .detach();
    Ok(interpreter)
}

/// What the interpreter asked for. It is untrusted: the target is bound here, and no arbitrary command or file
/// goes through.
async fn action(cx: &AsyncApp, name: &str, interpreter: &Rc<Repl>, method: &str, arguments: &str) -> Answer {
    if !interpreter.host.is_running() {
        return Err("The REPL is no longer active.".into());
    }
    let mut params: Params = serde_json::from_str(arguments).map_err(|_| "The REPL is no longer active.".to_owned())?;
    params.insert("session".into(), name.into());
    match interpreter.profile.borrow().clone() {
        Some(profile) => params.insert("profile".into(), profile),
        None => params.remove("profile"),
    };
    params.remove("path");
    params.remove("urls");
    let caller = interpreter.caller.clone();
    match method {
        "tabs" => {
            let tabs = handle(cx, method.to_owned(), params, caller).await?;
            let own = tabs.as_array().map(|tabs| {
                tabs.iter().filter(|tab| tab.get("yours").and_then(Value::as_bool) == Some(true)).cloned().collect()
            });
            return Ok(Value::Array(own.unwrap_or_default()));
        }
        "open" => {}
        "back" | "check" | "choose" | "click" | "close" | "dblclick" | "eval" | "fill" | "find" | "form"
        | "forward" | "hover" | "mouse" | "navigate" | "press" | "read" | "reload" | "screenshot" | "scroll"
        | "snapshot" | "type" | "uncheck" | "use" | "wait" => {
            let tab = target(cx, &params)?.tab.id;
            if !cx.update(|cx| cx.global::<Agents>().service.sessions.owns(name, &tab)) {
                return Err("The REPL only controls this agent's own background tabs.".into());
            }
            params.insert("tab".into(), tab.into());
        }
        _ => return Err("That action is unavailable in the REPL.".into()),
    }
    if method == "screenshot" {
        // The picture goes back with the command's answer, not into a file.
        params.insert("includeData".into(), true.into());
        params.insert("save".into(), false.into());
        let mut result = handle(cx, method.to_owned(), params, caller).await?;
        *interpreter.image.borrow_mut() = result.as_object_mut().and_then(|result| result.remove("data"));
        return Ok(result);
    }
    handle(cx, method.to_owned(), params, caller).await
}

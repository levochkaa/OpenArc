//! System notifications over the XDG notifications D-Bus interface, via
//! `notify-rust`.

use gpui_util::collections::FxHashMap;
use std::cell::RefCell;
use std::rc::Rc;

use futures::channel::{mpsc, oneshot};
use futures::{FutureExt as _, StreamExt as _};
use gpui::{
    BackgroundExecutor, ForegroundExecutor, SharedString, SystemNotification,
    SystemNotificationResponse, Task,
};

/// The XDG action key invoked when the user activates the notification body
/// rather than a specific action button.
const DEFAULT_ACTION: &str = "default";

type ResponseCallback = Rc<RefCell<Option<Box<dyn FnMut(SystemNotificationResponse)>>>>;

/// A replacement asks the task owning the live notification for its XDG id. Dropping the
/// sender instead dismisses it. This also works before the server has answered Notify.
type Replace = oneshot::Sender<oneshot::Sender<u32>>;

pub(crate) struct SystemNotificationState {
    live: RefCell<FxHashMap<SharedString, Replace>>,
    response_sender: mpsc::UnboundedSender<SystemNotificationResponse>,
    response_receiver: Option<mpsc::UnboundedReceiver<SystemNotificationResponse>>,
    callback: ResponseCallback,
    _response_task: Option<Task<()>>,
}

impl SystemNotificationState {
    pub(crate) fn new() -> Self {
        let (response_sender, response_receiver) = mpsc::unbounded();
        Self {
            live: RefCell::default(),
            response_sender,
            response_receiver: Some(response_receiver),
            callback: Rc::new(RefCell::new(None)),
            _response_task: None,
        }
    }

    pub(crate) fn show(
        &self,
        executor: &BackgroundExecutor,
        app_identity: Option<(&str, &str)>,
        notification: SystemNotification,
    ) {
        let mut builder = notify_rust::Notification::new();
        // The app's name; its icon and desktop entry by its identifier, as its package installs them.
        if let Some((identifier, name)) = app_identity {
            builder.appname(name);
            if !identifier.is_empty() {
                builder.icon(identifier);
                builder.hint(notify_rust::Hint::DesktopEntry(identifier.to_string()));
            }
        }
        if let Some(image) = notification
            .image
            .as_deref()
            .and_then(|image| image.to_str())
        {
            builder.image_path(image);
        }
        builder
            .summary(&notification.title)
            .body(&notification.body)
            .action(DEFAULT_ACTION, DEFAULT_ACTION);
        let mut action_ids = FxHashMap::default();
        for (index, action) in notification.actions.iter().enumerate() {
            let transport_id = format!("gpui-action-{index}");
            builder.action(&transport_id, &action.label);
            action_ids.insert(transport_id, action.id.clone());
        }
        let mut built = builder.finalize();
        let sender = self.response_sender.clone();
        let tag = notification.tag;
        let (previous, replace) = self.track(tag.clone());
        executor
            .spawn(async move {
                if let Some(previous) = previous
                    && let Ok(id) = previous.await
                {
                    built.id(id);
                }
                let handle = match built.show_async().await {
                    Ok(handle) => handle,
                    Err(error) => {
                        log::warn!("failed to show system notification: {error}");
                        return;
                    }
                };
                let action = handle.wait_for_action_async(|response| {
                    let transport_id = match response {
                        notify_rust::NotificationResponse::Default => DEFAULT_ACTION,
                        notify_rust::NotificationResponse::Action(id) => id.as_str(),
                        _ => return,
                    };
                    let Some(action_id) = response_action_id(transport_id, &action_ids) else {
                        log::warn!("system notification returned unknown action {transport_id:?}");
                        return;
                    };
                    sender
                        .unbounded_send(SystemNotificationResponse { tag, action_id })
                        .ok();
                });
                futures::select_biased! {
                    request = replace.fuse() => {
                        if !request.is_ok_and(|reply| reply.send(handle.id()).is_ok()) {
                            handle.close_async().await;
                        }
                    },
                    _ = action.fuse() => {}
                }
            })
            .detach();
    }

    fn track(
        &self,
        tag: SharedString,
    ) -> (
        Option<oneshot::Receiver<u32>>,
        oneshot::Receiver<oneshot::Sender<u32>>,
    ) {
        let (sender, receiver) = oneshot::channel();
        let mut live = self.live.borrow_mut();
        live.retain(|_, sender| !sender.is_canceled());
        let previous = live.insert(tag, sender).and_then(|prior| {
            let (reply, id) = oneshot::channel();
            prior.send(reply).ok()?;
            Some(id)
        });
        (previous, receiver)
    }

    pub(crate) fn dismiss(&self, tag: &str) {
        self.live.borrow_mut().remove(tag);
    }

    pub(crate) fn on_response(
        &mut self,
        executor: &ForegroundExecutor,
        callback: Box<dyn FnMut(SystemNotificationResponse)>,
    ) {
        *self.callback.borrow_mut() = Some(callback);

        // Responses arrive from per-notification tasks; this task hands
        // them to the registered callback on the main thread.
        if let Some(mut receiver) = self.response_receiver.take() {
            let callback = self.callback.clone();
            self._response_task = Some(executor.spawn(async move {
                while let Some(response) = receiver.next().await {
                    // Take the callback out for the call: it may re-enter the
                    // platform or replace itself.
                    let taken = callback.borrow_mut().take();
                    if let Some(mut taken) = taken {
                        taken(response);
                        callback.borrow_mut().get_or_insert(taken);
                    }
                }
            }));
        }
    }
}

fn response_action_id(
    transport_id: &str,
    action_ids: &FxHashMap<String, SharedString>,
) -> Option<Option<SharedString>> {
    if transport_id == DEFAULT_ACTION {
        Some(None)
    } else {
        action_ids.get(transport_id).cloned().map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_replacement_inherits_the_live_server_id() {
        let state = SystemNotificationState::new();
        let (first, mut request) = state.track("site".into());
        assert!(first.is_none());
        let (_, mut other) = state.track("other".into());
        let (previous, mut replacement) = state.track("site".into());
        request.try_recv().unwrap().unwrap().send(42).unwrap();
        assert_eq!(previous.unwrap().try_recv(), Ok(Some(42)));
        state.dismiss("site");
        assert!(replacement.try_recv().is_err());
        assert!(other.try_recv().unwrap().is_none());
        drop(other);
        assert!(state.track("other".into()).0.is_none());
    }

    #[test]
    fn caller_action_ids_do_not_collide_with_transport_action_ids() {
        let action_ids = FxHashMap::from_iter([
            ("gpui-action-0".to_string(), SharedString::from("default")),
            ("gpui-action-1".to_string(), SharedString::from("__closed")),
        ]);

        assert_eq!(response_action_id(DEFAULT_ACTION, &action_ids), Some(None));
        assert_eq!(
            response_action_id("gpui-action-0", &action_ids),
            Some(Some("default".into()))
        );
        assert_eq!(
            response_action_id("gpui-action-1", &action_ids),
            Some(Some("__closed".into()))
        );
        assert_eq!(response_action_id("unknown", &action_ids), None);
    }
}

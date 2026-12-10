//! The scripts every page runs as its documents start, shared by both web views: they report media and Picture in
//! Picture, as the Mac's WebKit layer's scripts do (`openarc_webkit_mac.m`); both web views handle `window.print()`
//! themselves. Messages reach the
//! layer as `{kind, value, page}` objects (`page`: the page the layer marked the document with, where pages share
//! one channel) through the web view's own channel: `window.webkit.messageHandlers.openArc` on
//! WebKitGTK, `window.chrome.webview` on WebView2.

use std::sync::OnceLock;

/// The property only the layer knows the name of, through which it drives a page's media.
fn token() -> &'static str {
    static TOKEN: OnceLock<String> = OnceLock::new();
    TOKEN.get_or_init(|| {
        let nanos =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos());
        format!("__openArcMedia{:x}{:x}", nanos as u64, std::process::id())
    })
}

/// The prefix of the window properties that mark a document's scripts as run, so WebView2's two paths run each
/// once.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn once_key() -> String {
    format!("{}Ran", token())
}

/// The JavaScript function that sends `{kind, value}` to the layer.
const POST: &str = "(kind, value) => { try { const channel = window.webkit && window.webkit.messageHandlers && \
                    window.webkit.messageHandlers.openArc ? window.webkit.messageHandlers.openArc : \
                    (window.chrome && window.chrome.webview); if (channel) channel.postMessage({ kind, value, \
                    page: window.__openArcPage || 0 }); } catch (e) {} }";

/// Reports the page's media to the sidebar, as the Chromium pages' observer does, and answers the sidebar's controls
/// through [`token`]; also reports Picture in Picture.
pub fn media_observer() -> String {
    format!(
        r#"(() => {{
  'use strict';
  // Once a document: a second run would find its control already defined.
  if (window.top !== window || Object.prototype.hasOwnProperty.call(window, '{token}')) return;
  const send = {POST};
  const post = (state) => send('media', state);
  const proto = HTMLMediaElement.prototype;
  const nativePlay = proto.play;
  const tracked = new Set();
  const attached = new WeakSet();
  let volume = 1;
  let last = '';
  let timer = 0;
  const actions = new Map();
  const session = navigator.mediaSession;
  if (session && typeof session.setActionHandler === 'function') {{
    const nativeSet = session.setActionHandler;
    session.setActionHandler = function (action, handler) {{
      if (handler) actions.set(action, handler); else actions.delete(action);
      return nativeSet.call(this, action, handler);
    }};
  }}
  function evaluate() {{
    let playing = false, paused = false, audible = false, video = false;
    for (const media of tracked) {{
      // Media taken out of the page goes once stopped; media never in it (`new Audio()`) stays.
      if (media.isConnected) attached.add(media);
      else if (media.paused && attached.has(media)) {{ tracked.delete(media); continue; }}
      if (!media.paused && !media.ended) {{
        playing = true;
        audible = audible || (!media.muted && media.volume > 0);
        video = video || (media instanceof HTMLVideoElement && media.videoWidth > 0);
      }} else if (!media.ended && (media.currentTime > 0 || media === document.pictureInPictureElement)) {{
        // Stopped media that can resume, a video in Picture in Picture too wherever it stopped.
        paused = true;
      }}
    }}
    const metadata = session && session.metadata;
    const state = [audible, playing, paused && !playing, video, metadata && metadata.title ? String(metadata.title) : ''];
    const key = JSON.stringify(state);
    if (key !== last) {{ last = key; post(state); }}
    clearTimeout(timer);
    timer = playing ? setTimeout(evaluate, 1000) : 0;
  }}
  function track(media) {{
    if (!(media instanceof HTMLMediaElement)) return;
    if (!tracked.has(media)) {{
      tracked.add(media);
      for (const type of ['play', 'playing', 'pause', 'ended', 'volumechange', 'emptied']) media.addEventListener(type, () => queueMicrotask(evaluate));
      if (volume !== 1) media.volume = Math.min(1, media.volume * volume);
    }}
    queueMicrotask(evaluate);
  }}
  proto.play = function () {{ track(this); return nativePlay.apply(this, arguments); }};
  addEventListener('play', (event) => track(event.target), true);
  addEventListener('playing', (event) => track(event.target), true);
  addEventListener('enterpictureinpicture', (event) => {{ track(event.target); send('pictureInPicture', true); }}, true);
  addEventListener('leavepictureinpicture', (event) => {{ track(event.target); send('pictureInPicture', false); }}, true);
  Object.defineProperty(window, '{token}', {{ value: (action, argument) => {{
    if (action === 'volume') {{
      volume = argument;
      for (const media of tracked) media.volume = Math.min(1, argument);
      return;
    }}
    const handler = actions.get(action);
    if (handler) {{ handler({{ action }}); return; }}
    for (const media of tracked) {{
      if (action === 'pause' && !media.paused) media.pause();
      if (action === 'play' && media.paused && media.currentTime > 0) nativePlay.call(media).catch(() => {{}});
    }}
  }} }});
}})();"#,
        token = token()
    )
}

/// The page's icon's address.
#[cfg_attr(windows, allow(dead_code))]
pub const FAVICON: &str = "(() => { const link = [...document.querySelectorAll('link[rel~=\"icon\" i]')].pop(); \
                           return link ? link.href : new URL('/favicon.ico', location.href).href; })()";

/// Plays, pauses, skips or sets the volume through the page's media observer.
pub fn media_control(action: &str, argument: Option<f64>) -> String {
    let action = serde_json_string(action);
    match argument {
        Some(value) => format!("window['{}'] && window['{}']({action}, {value})", token(), token()),
        None => format!("window['{}'] && window['{}']({action})", token(), token()),
    }
}

/// Puts the page's playing video into Picture in Picture, or takes it out.
#[cfg_attr(openarc_webview_gtk, allow(dead_code))]
pub fn picture_in_picture(active: bool) -> &'static str {
    if active {
        "(() => { const video = [...document.querySelectorAll('video')].find((v) => !v.paused) || \
         document.querySelector('video'); if (video && video.requestPictureInPicture) \
         video.requestPictureInPicture().catch(() => {}); })()"
    } else {
        "document.pictureInPictureElement && document.exitPictureInPicture().catch(() => {})"
    }
}

/// `text` as a JavaScript string literal.
pub fn serde_json_string(text: &str) -> String {
    let mut literal = String::with_capacity(text.len() + 2);
    literal.push('"');
    for character in text.chars() {
        match character {
            '"' => literal.push_str("\\\""),
            '\\' => literal.push_str("\\\\"),
            '\n' => literal.push_str("\\n"),
            '\r' => literal.push_str("\\r"),
            '\t' => literal.push_str("\\t"),
            '\u{2028}' => literal.push_str("\\u2028"),
            '\u{2029}' => literal.push_str("\\u2029"),
            character if (character as u32) < 0x20 => literal.push_str(&format!("\\u{:04x}", character as u32)),
            character => literal.push(character),
        }
    }
    literal.push('"');
    literal
}

/// The page shown at a `view-source:` address: the source text of the page.
#[cfg_attr(windows, allow(dead_code))]
pub fn source_page(address: &str, text: &str) -> String {
    let escape = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        "<!doctype html><meta charset=\"utf-8\"><title>{}</title><meta name=\"color-scheme\" content=\"light dark\">\
         <pre style=\"white-space: pre-wrap; word-break: break-all; font: 12px ui-monospace, monospace; margin: 8px\">\
         {}</pre>",
        escape(address),
        escape(text)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_escape_quotes_and_lines() {
        assert_eq!(serde_json_string("a\"b\n"), "\"a\\\"b\\n\"");
    }

    #[test]
    fn controls_reach_the_observer() {
        assert!(media_control("play", None).contains(token()));
        assert!(media_observer().contains(token()));
    }
}

//! The packages' end-to-end check (e2e-linux.sh): a KompozR app with the media and WebView libraries, made by
//! `kompoz new`, given them by `kompoz add` from the repository folder, packaged by `kompoz package linux` and run
//! from its .tar.gz and its AppImage. It shows a page in a WebView that asks the engine what video it plays, plays a
//! clip with the media library, says which GStreamer and WPE WebKit the process loaded, and quits:
//! "kompoz: e2e: …" lines, then "passed" or "FAILED".

#![allow(non_snake_case)]

use kompoz::media_engine::{MediaPlaybackState, create_media_playback_state};
use kompoz::prelude::*;
use std::rc::Rc;

/// The app's name: its window's title.
pub const TITLE: &str = "KompozR packages check";

/// A page whose title says what its <video> can play (MP4 with H.264 and AAC; WebM with VP9 and Opus).
const PAGE: &str = "<html><head><script>var v = document.createElement('video'); document.title = ['e2e', \
    v.canPlayType('video/mp4; codecs=\"avc1.42E01E, mp4a.40.2\"'), \
    v.canPlayType('video/webm; codecs=\"vp9, opus\"')].join('|');</script></head><body>e2e</body></html>";

fn say(what: &str) {
    kompoz::platform::system::log(&format!("kompoz: e2e: {what}"));
}

/// Waits (50 ms at a time, `ms` at most) for `done`.
async fn until(ms: u64, done: impl Fn() -> bool) -> bool {
    for _ in 0..ms / 50 {
        if done() {
            return true;
        }
        kompoz::coroutines::delay_ms(50).await;
    }
    done()
}

/// The files of the libraries the process has mapped whose names have `part`.
fn mapped(part: &str) -> Vec<String> {
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
    let mut files: Vec<String> =
        maps.lines().filter_map(|l| l.split_whitespace().nth(5)).filter(|f| f.contains(part)).map(String::from).collect();
    files.sort();
    files.dedup();
    files
}

async fn steps(state: WebViewState, player: Rc<MediaPlaybackState>) -> Result<(), String> {
    if !until(90_000, || state.page_title().is_some_and(|t| t.starts_with("e2e|"))).await {
        return Err(format!("the WebView's page didn't load: its title {:?}", state.page_title()));
    }
    let title = state.page_title().unwrap_or_default();
    say(&format!("the WebView's page: {title}"));
    let f: Vec<&str> = title.split('|').collect();
    if f.len() != 3 || f[1].is_empty() || f[2].is_empty() {
        return Err(format!("the WebView's <video> doesn't play MP4 and WebM: {title}"));
    }
    let clip = std::env::var("KOMPOZ_E2E_CLIP").map_err(|_| "no KOMPOZ_E2E_CLIP".to_string())?;
    kompoz::named_args!(player.open_uri_with_headers(format!("file://{clip}"), Vec::new()));
    until(30_000, || player.error().is_some() || player.position_ms() > 500).await;
    if let Some(e) = player.error() {
        return Err(format!("the media player: {e:?}"));
    }
    if player.position_ms() <= 500 {
        return Err(format!("the media player didn't play: at {} ms", player.position_ms()));
    }
    say(&format!("the media player played the clip ({} of {} ms)", player.position_ms(), player.duration_ms()));
    for part in ["libgstreamer-1.0.so", "libWPEWebKit-2.0.so"] {
        let files = mapped(part);
        say(&format!("loaded {part}: {}", files.join(", ")));
        if files.is_empty() {
            return Err(format!("{part} isn't loaded"));
        }
    }
    Ok(())
}

#[kompozable]
pub fn App() {
    let player = remember(|| Rc::new(create_media_playback_state()));
    let state = kompoz::named_args!(remember_web_view_state_with_html_data(PAGE));
    LaunchedEffect((), {
        match steps(state, player.clone()).await {
            Ok(()) => say("passed"),
            Err(why) => say(&format!("FAILED: {why}")),
        }
        player.dispose();
        exit_application();
    });
    WebView(state, modifier = Modifier.fill_max_size());
}

kompoz::android_app!(kompoz::platform::App::new(TITLE), App);

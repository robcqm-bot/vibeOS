//! Secure touch-first GUI web browser window for vibeOS (`/bin/browser`).
//!
//! Powered by `web::fetch` + `vibe-html`:
//! - HTTPS-first with TLS 1.3 + X.509 CA validation (111 bundled Mozilla roots)
//! - Zero JavaScript, zero cookies, zero trackers, SSRF/private-IP protection
//! - Streaming gzip decompression with bounded memory and linear-time HTML extraction
//! - Touch-scrollable reader view with one-tap bookmarks and clickable links

use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use vibe_app::{Context, WindowOptions};
use vibe_html::url::Url;
use vibe_rt::channel::Channel;
use vibe_rt::sync::Mutex;
use vibe_rt::thread;
use vibe_ui::*;

use browser::{
    BOOKMARKS, History, MAX_BOOKMARKS, compact_link_label, normalize_url, parse_bookmarks,
    serialize_bookmarks,
};

const BOOKMARKS_PATH: &str = "/data/etc/browser-bookmarks.txt";

vibe_rt::entry!(main);

#[derive(Clone)]
enum Msg {
    Go,
    Back,
    Forward,
    Reload,
    FocusUrl,
    BookmarkCurrent,
    RemoveBookmark(String),
    Home,
    Open(String),
    FetchReady,
    CancelLoad,
}

struct FetchJob {
    cancel: Arc<AtomicBool>,
    result: Arc<Mutex<Option<Result<web::Fetched, web::Error>>>>,
    record_history: bool,
    requested_url: String,
}

impl Drop for FetchJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

struct BrowserApp {
    _cx: Context<Msg>,
    url_input: WidgetId,
    back_btn: WidgetId,
    forward_btn: WidgetId,
    reload_btn: WidgetId,
    bookmark_btn: WidgetId,
    status_lbl: WidgetId,
    content_col: WidgetId,
    url_text: String,
    bookmarks: Vec<String>,
    history: History,
    fetch_rx: Option<Channel>,
    fetch_tx: Option<Arc<Channel>>,
    fetch_job: Option<FetchJob>,
    page_loaded: bool,
}

impl BrowserApp {
    fn new(ui: &mut Ui<Msg>, cx: &Context<Msg>) -> Self {
        let initial_url = vibe_rt::process::args().nth(1).unwrap_or_default();
        let (fetch_rx, fetch_tx) = match Channel::create() {
            Ok((rx, tx)) => {
                if cx
                    .watch(&rx, vibe_rt::abi::signals::READABLE, |_| Msg::FetchReady)
                    .is_ok()
                {
                    (Some(rx), Some(Arc::new(tx)))
                } else {
                    (None, None)
                }
            }
            Err(_) => (None, None),
        };
        let mut app = Self {
            _cx: cx.clone(),
            url_input: WidgetId::NONE,
            back_btn: WidgetId::NONE,
            forward_btn: WidgetId::NONE,
            reload_btn: WidgetId::NONE,
            bookmark_btn: WidgetId::NONE,
            status_lbl: WidgetId::NONE,
            content_col: WidgetId::NONE,
            url_text: initial_url.to_string(),
            bookmarks: vibe_rt::fs::read_to_string(BOOKMARKS_PATH)
                .map(|text| {
                    let mut saved = parse_bookmarks(&text);
                    saved.retain(|url| Url::parse(url).is_ok());
                    saved
                })
                .unwrap_or_default(),
            history: History::default(),
            fetch_rx,
            fetch_tx,
            fetch_job: None,
            page_loaded: false,
        };

        ui.build(|b| {
            b.column().fill().children(|b| {
                // Top navigation bar
                b.row().padding(6).spacing(4).children(|b| {
                    b.icon_button(Icon::ChevronLeft)
                        .tooltip("Back (Alt+Left)")
                        .on_click(Msg::Back)
                        .bind(&mut app.back_btn);
                    b.icon_button(Icon::ChevronRight)
                        .tooltip("Forward (Alt+Right)")
                        .on_click(Msg::Forward)
                        .bind(&mut app.forward_btn);
                    b.icon_button(Icon::Refresh)
                        .tooltip("Reload (Ctrl+R)")
                        .on_click(Msg::Reload)
                        .bind(&mut app.reload_btn);
                    b.icon_button(Icon::Home)
                        .tooltip("Home")
                        .on_click(Msg::Home);
                    b.icon_button(Icon::Star)
                        .tooltip("Save bookmark")
                        .on_click(Msg::BookmarkCurrent)
                        .bind(&mut app.bookmark_btn);
                });
                b.row().padding(8).spacing(6).children(|b| {
                    b.text_field(&app.url_text)
                        .placeholder("Search or enter an address")
                        .fill()
                        .on_submit(Msg::Go)
                        .bind(&mut app.url_input);
                    b.button("Go").primary().on_click(Msg::Go);
                });
                // Security / status strip
                b.row().padding(6).spacing(8).children(|b| {
                    b.caption("Private reader \u{2022} No scripts \u{2022} No cookies")
                        .fill()
                        .bind(&mut app.status_lbl);
                });
                b.separator();
                // Scrollable page body
                b.scroll().fill().children(|b| {
                    b.column()
                        .padding(12)
                        .spacing(10)
                        .bind(&mut app.content_col);
                });
            });
        });
        ui.on_key(|key, mods, _| browser_shortcut(key, mods));

        if !initial_url.is_empty() {
            app.navigate(ui, initial_url, true);
        } else {
            app.show_home(ui);
        }
        app.update_navigation_controls(ui);
        app
    }

    fn update_navigation_controls(&self, ui: &mut Ui<Msg>) {
        ui.set_enabled(self.back_btn, self.history.can_go_back());
        ui.set_enabled(self.forward_btn, self.history.can_go_forward());
        ui.set_enabled(self.reload_btn, !self.url_text.is_empty());
        ui.set_enabled(
            self.bookmark_btn,
            self.page_loaded && Url::parse(&self.url_text).is_ok(),
        );
    }

    fn show_home(&mut self, ui: &mut Ui<Msg>) {
        self.cancel_fetch();
        self.page_loaded = false;
        self.url_text.clear();
        ui.set_text(self.url_input, "");
        self.update_navigation_controls(ui);
        ui.set_text(
            self.status_lbl,
            "Private reader \u{2022} No scripts \u{2022} No cookies",
        );
        ui.rebuild(self.content_col, |b| {
            b.title("A quieter way to browse");
            b.caption("Search or enter a web address above. Pages open in a clean, readable view.");
            b.card().spacing(8).children(|b| {
                b.heading("Explore");
                b.caption("Choose a starting point, or search for anything.");
                for bm in BOOKMARKS {
                    let url = bm.url.to_string();
                    b.row().spacing(8).children(|b| {
                        b.button(bm.label).fill().on_click(Msg::Open(url));
                    });
                }
            });
            if !self.bookmarks.is_empty() {
                b.card().spacing(8).children(|b| {
                    b.heading("Saved pages");
                    for url in &self.bookmarks {
                        let target = url.clone();
                        let remove = url.clone();
                        let label = bookmark_title(url);
                        b.row().spacing(6).children(|b| {
                            b.button(&label).fill().on_click(Msg::Open(target));
                            b.icon_button(Icon::Close)
                                .tooltip("Remove bookmark")
                                .on_click(Msg::RemoveBookmark(remove));
                        });
                    }
                });
            }
            b.card().spacing(4).children(|b| {
                b.heading("Private by design");
                b.caption("HTTPS connections are verified before pages appear. Scripts, cookies and referrers are not sent.").wrap();
                b.caption("Some interactive sites may look different in the fast, readable page view.").wrap();
            });
        });
    }

    fn cancel_fetch(&mut self) {
        if let Some(job) = self.fetch_job.take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn save_bookmarks(&self) -> bool {
        vibe_rt::fs::create_dir_all("/data/etc").is_ok()
            && vibe_rt::fs::write_atomic(BOOKMARKS_PATH, serialize_bookmarks(&self.bookmarks))
                .is_ok()
    }

    fn bookmark_current(&mut self, ui: &mut Ui<Msg>) {
        if !self.page_loaded {
            ui.set_text(self.status_lbl, "Open a page before saving a bookmark.");
            return;
        }
        let url = self.url_text.clone();
        if Url::parse(&url).is_err() {
            ui.set_text(
                self.status_lbl,
                "Load a valid web page before saving a bookmark.",
            );
            return;
        }
        if BOOKMARKS.iter().any(|bookmark| bookmark.url == url)
            || self.bookmarks.iter().any(|saved| saved == &url)
        {
            ui.set_text(self.status_lbl, "This page is already bookmarked.");
            return;
        }
        if self.bookmarks.len() >= MAX_BOOKMARKS {
            ui.set_text(
                self.status_lbl,
                "Bookmark limit reached. Remove one from Home to save another.",
            );
            return;
        }
        self.bookmarks.push(url);
        if !self.save_bookmarks() {
            self.bookmarks.pop();
            ui.set_text(
                self.status_lbl,
                "Could not save bookmark. Check that /data is writable.",
            );
            return;
        }
        ui.set_text(self.status_lbl, "Bookmark saved.");
    }

    fn remove_bookmark(&mut self, ui: &mut Ui<Msg>, url: &str) {
        let Some(index) = self.bookmarks.iter().position(|saved| saved == url) else {
            return;
        };
        let saved = self.bookmarks.remove(index);
        if !self.save_bookmarks() {
            self.bookmarks.insert(index, saved);
            ui.set_text(
                self.status_lbl,
                "Could not update bookmarks. Check that /data is writable.",
            );
            return;
        }
        self.show_home(ui);
    }

    fn navigate(&mut self, ui: &mut Ui<Msg>, raw: &str, record_history: bool) {
        let Some(norm) = normalize_url(raw) else {
            self.cancel_fetch();
            self.page_loaded = false;
            ui.set_text(
                self.status_lbl,
                "Enter a web address or search term to get started.",
            );
            self.update_navigation_controls(ui);
            return;
        };
        self.cancel_fetch();
        self.page_loaded = false;
        self.url_text = norm.clone();
        ui.set_text(self.url_input, &norm);
        self.update_navigation_controls(ui);
        ui.set_text(self.status_lbl, "Opening page…");

        let parsed = match Url::parse(&norm) {
            Ok(u) => u,
            Err(e) => {
                self.show_error(ui, &norm, &format!("Invalid URL: {e:?}"));
                return;
            }
        };

        let mut req = web::Request::new(parsed);
        // A redirect to another origin (an https page sending you to http://, or anywhere else)
        // is shown, not followed: the user decides, and a downgrade never happens silently.
        req.follow = web::Follow::SameOrigin;
        let Some(tx) = self.fetch_tx.clone() else {
            self.show_error(ui, &norm, "Background page loading is unavailable.");
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        req.cancel = Some(cancel.clone());
        let result = Arc::new(Mutex::new(None));
        let worker_result = result.clone();
        let requested_url = norm.clone();
        ui.rebuild(self.content_col, |b| {
            b.card().spacing(8).children(|b| {
                b.title("Opening page");
                b.caption("Connecting securely and preparing a readable view…")
                    .wrap();
                b.button("Cancel").on_click(Msg::CancelLoad);
            });
        });
        let spawn = thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                let fetched = web::fetch(&req, None);
                *worker_result.lock() = Some(fetched);
                let _ = tx.write(&[1], &mut Vec::new());
            });
        match spawn {
            Ok(_) => {
                self.fetch_job = Some(FetchJob {
                    cancel,
                    result,
                    record_history,
                    requested_url,
                });
            }
            Err(e) => {
                self.show_error(ui, &norm, &format!("Could not start page loading: {e:?}"));
            }
        }
    }

    fn fetch_ready(&mut self, ui: &mut Ui<Msg>) {
        if let Some(rx) = &self.fetch_rx {
            let mut bytes = Vec::new();
            let mut handles = Vec::new();
            while rx.read(&mut bytes, &mut handles).is_ok() {}
        }
        let Some(job) = self.fetch_job.take() else {
            return;
        };
        let result = job.result.lock().take();
        let Some(result) = result else {
            self.fetch_job = Some(job);
            return;
        };
        match result {
            Ok(fetched) => {
                let final_url = format!("{}", fetched.url);
                self.url_text = final_url.clone();
                ui.set_text(self.url_input, &final_url);
                if job.record_history {
                    self.history.push(final_url.clone());
                }
                let loaded_status = if fetched.cut.is_some() || fetched.partial.is_some() {
                    "Page loaded with a partial response"
                } else {
                    "Page ready"
                };
                let connection = if final_url.starts_with("https://") {
                    "Secure connection"
                } else {
                    "Connection not secure"
                };
                self.page_loaded = matches!(&fetched.outcome, web::Outcome::Page(_));
                ui.set_text(
                    self.status_lbl,
                    &format!("{connection} \u{2022} {loaded_status}"),
                );
                self.update_navigation_controls(ui);
                match fetched.outcome {
                    web::Outcome::Page(page) => {
                        let title = page.title.unwrap_or_else(|| final_url.clone());
                        let body = page.text;
                        let links: Vec<String> = page
                            .links
                            .into_iter()
                            .take(24)
                            .map(|(_, href)| href)
                            .collect();
                        ui.rebuild(self.content_col, |b| {
                            b.title(&title);
                            // Render readable paragraphs (capped cleanly for snappy mobile layout).
                            for para in body.split("\n\n").take(60) {
                                let t = para.trim();
                                if t.is_empty() {
                                    continue;
                                }
                                if t.starts_with('#') {
                                    b.heading(t.trim_start_matches('#').trim()).wrap();
                                } else {
                                    b.label(t).wrap();
                                }
                            }
                            if !links.is_empty() {
                                b.separator();
                                b.label("Links on this page");
                                for href in &links {
                                    let target = href.clone();
                                    let label = compact_link_label(href, 46);
                                    b.button(&label).on_click(Msg::Open(target));
                                }
                            }
                        });
                    }
                    web::Outcome::NotShown => {
                        self.show_error(
                            ui,
                            &final_url,
                            &format!("Binary/unsupported content type: {}", fetched.media),
                        );
                    }
                    web::Outcome::Redirect(u) => {
                        let next = format!("{u}");
                        self.show_error(
                            ui,
                            &final_url,
                            &format!("Cross-origin redirect to {next}"),
                        );
                    }
                    web::Outcome::Bytes => {
                        self.show_error(ui, &final_url, "Response streamed as raw bytes");
                    }
                }
            }
            Err(e) => {
                self.page_loaded = false;
                self.update_navigation_controls(ui);
                self.show_error(ui, &job.requested_url, &format!("{e:?}"));
            }
        }
    }

    fn cancel_load(&mut self, ui: &mut Ui<Msg>) {
        self.cancel_fetch();
        self.page_loaded = false;
        self.update_navigation_controls(ui);
        ui.set_text(self.status_lbl, "Page loading canceled.");
        ui.rebuild(self.content_col, |b| {
            b.card().spacing(8).children(|b| {
                b.title("Loading stopped");
                b.caption(
                    "The request was canceled. You can try again or return to your saved pages.",
                );
                b.row().spacing(8).children(|b| {
                    b.button("Try again").primary().on_click(Msg::Reload);
                    b.button("Home").on_click(Msg::Home);
                });
            });
        });
    }

    fn show_error(&mut self, ui: &mut Ui<Msg>, url: &str, msg: &str) {
        self.page_loaded = false;
        self.update_navigation_controls(ui);
        ui.set_text(self.status_lbl, "Could not open this page.");
        ui.rebuild(self.content_col, |b| {
            b.card().spacing(8).children(|b| {
                b.title("This page couldn’t be opened");
                b.label(&bookmark_title(url));
                b.caption("Check the address or your network connection, then try again.")
                    .wrap();
                b.caption(msg).wrap();
                b.row().spacing(8).children(|b| {
                    b.button("Try again").primary().on_click(Msg::Reload);
                    b.button("Home").on_click(Msg::Home);
                });
            });
        });
    }
}

impl App for BrowserApp {
    type Msg = Msg;

    fn update(&mut self, ui: &mut Ui<Msg>, msg: Msg) {
        match msg {
            Msg::Go => {
                let u = ui.text(self.url_input).to_string();
                self.navigate(ui, &u, true);
            }
            Msg::Back => {
                if let Some(prev) = self.history.back() {
                    self.navigate(ui, &prev, false);
                } else {
                    self.show_home(ui);
                }
                self.update_navigation_controls(ui);
            }
            Msg::Forward => {
                if let Some(next) = self.history.forward() {
                    self.navigate(ui, &next, false);
                }
                self.update_navigation_controls(ui);
            }
            Msg::Reload => {
                let current = self.url_text.clone();
                if !current.is_empty() {
                    self.navigate(ui, &current, false);
                }
            }
            Msg::FocusUrl => {
                ui.focus(self.url_input);
                let n = ui.text(self.url_input).len();
                ui.select_text(self.url_input, 0..n);
            }
            Msg::BookmarkCurrent => self.bookmark_current(ui),
            Msg::RemoveBookmark(url) => self.remove_bookmark(ui, &url),
            Msg::Home => self.show_home(ui),
            Msg::Open(u) => self.navigate(ui, &u, true),
            Msg::FetchReady => self.fetch_ready(ui),
            Msg::CancelLoad => self.cancel_load(ui),
        }
    }
}

fn bookmark_title(raw: &str) -> String {
    let Ok(url) = Url::parse(raw) else {
        return compact_link_label(raw, 42);
    };
    let path = url.path.split('?').next().unwrap_or("/");
    if path == "/" {
        url.host
    } else {
        format!("{}{}", url.host, compact_link_label(path, 30))
    }
}

fn browser_shortcut(key: Key, mods: Modifiers) -> Option<Msg> {
    if mods.ctrl && !mods.alt && !mods.logo {
        return match key {
            Key::Char('l') => Some(Msg::FocusUrl),
            Key::Char('r') => Some(Msg::Reload),
            _ => None,
        };
    }
    match key {
        Key::Left if mods.alt && !mods.ctrl && !mods.logo => Some(Msg::Back),
        Key::Right if mods.alt && !mods.ctrl && !mods.logo => Some(Msg::Forward),
        _ => None,
    }
}

fn main() -> i32 {
    vibe_app::run(
        WindowOptions::new("Browser", 720, 640).app("Browser", Icon::Wifi),
        BrowserApp::new,
    )
}

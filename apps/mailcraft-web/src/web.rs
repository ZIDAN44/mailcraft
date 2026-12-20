//! The browser shell: the eframe web runner, the browser's `Services`, and what the page keeps
//! between visits: the cache in IndexedDB (local storage when that's unavailable), settings in
//! local storage.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use mailcraft_engine::Session;
use mailcraft_engine::model::dates::Clock;
use mailcraft_engine::store::Store;
use mailcraft_ui_egui::{MailApp, Picked, Services};
use wasm_bindgen::JsCast as _;

use crate::backend::WebBackend;

const CANVAS_ID: &str = "mailcraft_canvas";
const LOADING_ID: &str = "mailcraft_loading";
/// Where the account list and settings are kept without IndexedDB (no passwords, no mail).
const FILES_KEY: &str = "mailcraft.files";
const UI_KEY: &str = "mailcraft.ui";
/// Most bytes kept in local storage (browsers allow about 5 MB a site).
const MAX_KEPT: usize = 3 << 20;
/// Where the Simplified Chinese font is, beside the page (packaging/web/package.sh puts it there
/// from craft-fonts): too large to build into the page, so fetched only when it's wanted.
const CJK_FONT: &str = "fonts/noto-sans-cjk-sc.otf";
/// Largest font accepted.
const MAX_FONT: usize = 40 << 20;

pub fn start() {
    eframe::WebLogger::init(log::LevelFilter::Info).ok();
    keep_mailcrafts_keys();
    ask_before_leaving();
    wasm_bindgen_futures::spawn_local(async {
        let Some(document) = web_sys::window().and_then(|w| w.document()) else {
            log::error!("no document");
            return;
        };
        let Some(canvas) = document.get_element_by_id(CANVAS_ID).and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok()) else {
            log::error!("missing <canvas id=\"{CANVAS_ID}\">");
            return;
        };
        let sample = flag("sample");
        // The cache from the last visit.
        let (db, kept) = if sample {
            (None, Vec::new())
        } else {
            match crate::idb::open().await {
                Ok(db) => {
                    let kept = crate::idb::load(&db).await.unwrap_or_else(|e| {
                        log::warn!("the kept mail could not be read: {e}");
                        Vec::new()
                    });
                    (Some(db), kept)
                }
                Err(e) => {
                    log::warn!("no IndexedDB ({e}): only settings are kept");
                    (None, Vec::new())
                }
            }
        };
        // The site's profile, and who signed in there (issue #457): before anything signs in.
        let site = if sample { None } else { crate::site::read().await };
        let mut options = eframe::WebOptions::default();
        if flag("webgl")
            && let eframe::egui_wgpu::WgpuSetup::CreateNew(create) = &mut options.wgpu_options.wgpu_setup
        {
            create.instance_descriptor.backends = eframe::wgpu::Backends::GL;
        }
        let result = eframe::WebRunner::new()
            .start(
                canvas,
                options,
                Box::new(move |cc| {
                    // White letters on the title bar as full as dark ones (issue #512).
                    mailcraft_ui_egui::theme::draw_light_text_fuller(&cc.egui_ctx);
                    let (now, offset) = clock();
                    let store = if sample {
                        let s = Store::memory();
                        if let Err(e) = mailcraft_engine::sample::seed_if_empty_at(&s, now, i64::from(offset)) {
                            log::error!("the sample mailbox couldn't be made: {e}");
                        }
                        s
                    } else if !kept.is_empty() {
                        Store::memory_from(kept)
                    } else {
                        // A first visit with IndexedDB, or none: what local storage has.
                        let kept: Vec<(String, String)> =
                            cc.storage.and_then(|s| s.get_string(FILES_KEY)).and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
                        let s = Store::memory_from(kept.into_iter().map(|(p, v)| (p, v.into_bytes())).collect());
                        // Into IndexedDB from now on.
                        if let Some(db) = &db {
                            let all: Vec<_> = s.snapshot(|_| true).into_iter().map(|(p, v)| (p, Some(v))).collect();
                            if let Err(e) = crate::idb::save(db, &all) {
                                log::warn!("the mail cache wasn't kept: {e}");
                            }
                        }
                        s
                    };
                    // What changed goes to IndexedDB each frame; without it, local storage is
                    // written again only when something it keeps changed.
                    if !sample {
                        store.track_changes();
                    }
                    let mut session = Session::open(Some(store.clone()), Clock::new(now, offset));
                    session.jmap_only = true;
                    // The browser's randomness for its Message-IDs (Rust's own has none here); none
                    // given, the clock's alone, as before (never a panic).
                    let mut bits = [0u8; 8];
                    if getrandom::fill(&mut bits).is_ok() {
                        session.mix_random(u64::from_le_bytes(bits));
                    }
                    let mut backend = WebBackend::new(store.clone(), cc.egui_ctx.clone());
                    let (org, sign_in) = match site {
                        Some(s) => (Some((s.org, s.logo)), s.sign_in),
                        None => (None, None),
                    };
                    if let Some((s, _)) = &sign_in {
                        backend.sign_in_through_site(s.clone());
                    }
                    let restore = Restoring::default();
                    let services = WebServices {
                        picked: Rc::default(),
                        ctx: cc.egui_ctx.clone(),
                        font: Rc::default(),
                        restore: restore.clone(),
                        keeps: db.is_some(),
                    };
                    let mut app = MailApp::new(session, Box::new(backend), Box::new(services));
                    if sample {
                        app.ui.title_base = "MailCraft – Sample mailbox".into();
                    }
                    if let Some(v) = cc.storage.and_then(|s| s.get_string(UI_KEY)).and_then(|j| serde_json::from_str(&j).ok()) {
                        app.restore_state(&v);
                    }
                    // The site's profile over the settings; its account, of who signed in there.
                    if let Some((org, logo)) = org {
                        let site = org.top.site.clone();
                        app.set_organisation(org, logo);
                        if let (Some(site), Some((_, who))) = (site, sign_in) {
                            set_up_site_account(&mut app.session, &site, &who);
                        }
                    }
                    // A message's own window (opened from a message's pop-out).
                    if let Some(key) = param("open") {
                        app.show_message_page(&key);
                    }
                    Ok(Box::new(WebShell { app, store, sample, db, restore, bringing: None, lists: Default::default() }))
                }),
            )
            .await;
        if let Some(el) = document.get_element_by_id(LOADING_ID) {
            match result {
                Ok(()) => el.remove(),
                Err(e) => el.set_inner_html(&format!("<p>MailCraft failed to start: {e:?}</p><p>A browser with WebGPU or WebGL2 is required.</p>")),
            }
        }
    });
}

/// The account of who signed in to the site (issue #457), added the first time: from then on it
/// signs in through the site ([`WebBackend::sign_in_through_site`]).
fn set_up_site_account(session: &mut Session, site: &mailcraft_engine::policy::SiteAccount, who: &crate::site::Who) {
    let kept = session.accounts.iter().map(|a| &a.config);
    match crate::site::preset(kept, site, who) {
        crate::site::Preset::Kept(id) => log::info!("the site's account is {id}"),
        crate::site::Preset::New(config) => match session.add_account(*config, None) {
            Ok(id) => log::info!("the site's account was added as {id}"),
            Err(e) => log::warn!("the site's account couldn't be added: {e}"),
        },
    }
}

/// The keys MailCraft runs commands with are its own in the page: the browser's action for them
/// is held back before eframe hears of them (in the capture phase), which then hands them to the
/// window as ever. Ctrl+R replied and the browser reloaded the page, losing what was open; eframe
/// itself never holds back a reload (`mailcraft_ui_egui::browser_claims_key` says which keys).
fn keep_mailcrafts_keys() {
    use wasm_bindgen::closure::Closure;
    let Some(window) = web_sys::window() else { return };
    let claim = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(|e: web_sys::KeyboardEvent| {
        if mailcraft_ui_egui::browser_claims_key(&e.key(), e.ctrl_key(), e.alt_key(), e.shift_key(), e.meta_key()) {
            e.prevent_default();
        }
    });
    if let Err(e) = window.add_event_listener_with_callback_and_bool("keydown", claim.as_ref().unchecked_ref(), true) {
        log::warn!("MailCraft's keys stay the browser's: {e:?}");
    }
    // Kept for the page's life, as eframe keeps its own listeners.
    claim.forget();
}

thread_local! {
    /// Whether a message to be encrypted is open that the server has no copy of
    /// ([`mailcraft_engine::Session::unsealed_open`]), as the last frame found.
    static UNSEALED_OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The browser asks before the page goes (closed, reloaded, left) while a message to be
/// encrypted is open that the server has no copy of: its draft couldn't be encrypted. The page
/// keeps it with the rest of the cache (`unsent.json`, as it is, in IndexedDB, or in local
/// storage without it), and it opens again; but what changed last is written at the end of a
/// frame, and local storage refuses what it has no room for: the question is the last chance
/// not to lose it (GHSA-8cfv-w723-3rmf).
fn ask_before_leaving() {
    use wasm_bindgen::closure::Closure;
    let Some(window) = web_sys::window() else { return };
    let ask = Closure::<dyn FnMut(web_sys::BeforeUnloadEvent)>::new(|e: web_sys::BeforeUnloadEvent| {
        if UNSEALED_OPEN.with(std::cell::Cell::get) {
            e.prevent_default();
            // Browsers that don't take the above ask when a text is set; none shows it.
            e.set_return_value("unsaved");
        }
    });
    if let Err(e) = window.add_event_listener_with_callback("beforeunload", ask.as_ref().unchecked_ref()) {
        log::warn!("the page won't ask before it goes: {e:?}");
    }
    // Kept for the page's life, as eframe keeps its own listeners.
    ask.forget();
}

fn query() -> String {
    web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default()
}

/// A `?name=value` parameter of the page's address, decoded.
fn param(name: &str) -> Option<String> {
    let q = query();
    let raw = crate::query::value(&q, name)?;
    js_sys::decode_uri_component(raw).ok().map(String::from)
}

/// Whether the page's address has `?name` (`?sample`, `?webgl`) as a parameter of its own.
fn flag(name: &str) -> bool {
    crate::query::has(&query(), name)
}

/// Unix seconds and the local UTC offset in seconds.
fn clock() -> (i64, i32) {
    let d = js_sys::Date::new_0();
    let now = (d.get_time() / 1000.0) as i64;
    // getTimezoneOffset is minutes behind UTC.
    let offset = -(d.get_timezone_offset() as i32) * 60;
    (now, offset)
}

/// The browser's time zone (`Europe/Berlin`), from `Intl`.
fn zone() -> Option<String> {
    let options = js_sys::Intl::DateTimeFormat::new(&js_sys::Array::new(), &js_sys::Object::new()).resolved_options();
    js_sys::Reflect::get(&options, &"timeZone".into()).ok()?.as_string()
}

struct WebShell {
    app: MailApp,
    store: Store,
    sample: bool,
    /// Where the cache is kept between visits.
    db: Option<web_sys::IdbDatabase>,
    /// A backup to put in the place of what's kept (issue #83), once the window asks.
    restore: Restoring,
    /// One being brought in: nothing of this page's is kept over it meanwhile.
    bringing: Option<Bringing>,
    /// Without IndexedDB: whether the lists in local storage are behind the cache.
    lists: crate::lists_kept::Lists,
}

/// A backup whose files the browser is taking: its settings, kept once it has them all, and what
/// the browser said, once it has.
struct Bringing {
    state: serde_json::Value,
    said: Said,
}

/// What the browser said of a backup's files: nothing yet, then whether it has them.
type Said = Rc<RefCell<Option<Result<(), String>>>>;

impl WebShell {
    /// What's kept gives way to a backup's files, then ([`WebShell::brought_in`]) its settings,
    /// and the page starts again from them.
    fn bring_in(&mut self, files: &[(String, Vec<u8>)], state: serde_json::Value, ctx: &egui::Context) {
        let Some(db) = &self.db else { return };
        let said: Said = Rc::default();
        let (tell, ctx) = (said.clone(), ctx.clone());
        let then = move |r| {
            *tell.borrow_mut() = Some(r);
            ctx.request_repaint();
        };
        match crate::idb::replace(db, files, then) {
            Ok(()) => self.bringing = Some(Bringing { state, said }),
            Err(e) => self.app.session.notice(format!("The backup couldn't be brought in: {e}"), true),
        }
    }

    /// Whether a backup is still being brought in: once its files are in, its settings are put
    /// with them and the page loads anew; if they couldn't be, what's kept stays and is kept up
    /// again, and the user is told.
    fn brought_in(&mut self, frame: &mut eframe::Frame) -> bool {
        let Some(b) = &self.bringing else { return false };
        let said = b.said.borrow_mut().take();
        match said {
            None => true,
            Some(Ok(())) => {
                if let Some(storage) = frame.storage_mut() {
                    storage.remove_string(FILES_KEY);
                    if let Ok(j) = serde_json::to_string(&b.state) {
                        storage.set_string(UI_KEY, j);
                    }
                    storage.flush();
                }
                if let Some(w) = web_sys::window() {
                    let _ = w.location().reload();
                }
                true
            }
            Some(Err(e)) => {
                self.bringing = None;
                self.app.session.notice(format!("The backup couldn't be brought in: {e}"), true);
                false
            }
        }
    }
}

impl eframe::App for WebShell {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.app.ui(ui);
        UNSEALED_OPEN.with(|u| u.set(self.app.session.unsealed_open()));
        if self.brought_in(frame) {
            return;
        }
        let asked = self.restore.borrow_mut().take();
        if let Some((files, state)) = asked {
            self.bring_in(&files, state, ui.ctx());
            return;
        }
        // What changed in the cache this frame goes to IndexedDB.
        if let Some(db) = &self.db {
            let changes: Vec<_> = self.store.take_changes().into_iter().filter(|(p, _)| !p.ends_with(".bad")).collect();
            if !changes.is_empty()
                && let Err(e) = crate::idb::save(db, &changes)
            {
                log::warn!("the mail cache wasn't kept: {e}");
            }
        }
    }

    /// Keep the settings, and without IndexedDB the account and folder lists (not mail, never
    /// passwords).
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if self.sample || self.bringing.is_some() {
            return;
        }
        if let Ok(j) = serde_json::to_string(&self.app.saved_state()) {
            storage.set_string(UI_KEY, j);
        }
        if self.db.is_some() {
            storage.remove_string(FILES_KEY);
            return;
        }
        let keep = |p: &str| p.ends_with(".json") && !p.ends_with(".bad") && !p.contains("/outbox/");
        // Nothing kept here changed: what's there is still right (it was all copied, measured and
        // written again every ten seconds). A change that wasn't written still counts.
        if !self.lists.due(self.store.take_changed_paths().iter().any(|p| keep(p))) {
            return;
        }
        let mut files: Vec<(String, String)> =
            self.store.snapshot(keep).into_iter().filter_map(|(p, v)| Some((p, String::from_utf8(v).ok()?))).collect();
        // Folder contents only while there's room; they come back with the next sync.
        let size = |f: &[(String, String)]| f.iter().map(|(p, v)| p.len() + v.len()).sum::<usize>();
        if size(&files) > MAX_KEPT {
            files.retain(|(p, _)| !p.ends_with("/state.json"));
        }
        if size(&files) > MAX_KEPT {
            // Too much to keep as it is: nothing to try again until it changes.
            self.lists.written(true);
        } else if let Ok(j) = serde_json::to_string(&files) {
            storage.set_string(FILES_KEY, j.clone());
            // Local storage refuses what it has no room for without a word: read back, and
            // written again at the next save if it isn't there.
            self.lists.written(storage.get_string(FILES_KEY).as_deref() == Some(j.as_str()));
        }
    }

    fn auto_save_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(10)
    }
}

/// Files chosen in the picker: (purpose, name, bytes).
type PickedFiles = Rc<RefCell<Vec<(Picked, String, Vec<u8>)>>>;
/// A backup's files and settings the window asked to bring in.
type Restoring = Rc<RefCell<Option<(Vec<(String, Vec<u8>)>, serde_json::Value)>>>;

struct WebServices {
    picked: PickedFiles,
    ctx: egui::Context,
    font: Rc<RefCell<FontFetch>>,
    restore: Restoring,
    /// Whether this page keeps anything between visits (not the sample, nor without IndexedDB).
    keeps: bool,
}

/// The Simplified Chinese font, fetched once when wanted.
#[derive(Default)]
enum FontFetch {
    #[default]
    NotWanted,
    Fetching,
    Here(Vec<u8>),
    /// Not beside the page (a build without craft-fonts), or the fetch failed: not asked again.
    Missing,
}

impl Services for WebServices {
    fn clock(&self) -> (i64, i32) {
        clock()
    }
    fn zone(&self) -> Option<String> {
        zone()
    }
    fn pick_files(&mut self) -> Vec<PathBuf> {
        Vec::new()
    }
    fn save_path(&mut self, _suggested: &str) -> Option<PathBuf> {
        None
    }
    fn open_path(&mut self, _path: &Path) -> Result<(), String> {
        Err("the browser has no files to open".into())
    }
    fn open_url(&mut self, url: &str) -> Result<(), String> {
        let w = web_sys::window().ok_or("no window")?;
        // A new tab without access back to this one.
        w.open_with_url_and_target_and_features(url, "_blank", "noopener,noreferrer").map(|_| ()).map_err(|e| format!("{e:?}"))
    }
    fn downloads(&self) -> bool {
        true
    }
    fn open_message_window(&mut self, key: &str) -> bool {
        let Some(w) = web_sys::window() else { return false };
        let path = w.location().pathname().unwrap_or_else(|_| "/".into());
        // The same mailbox (the sample stays the sample) in a window of its own, message-sized and
        // a little in from this one's corner, as web mail opens one (not a tab, not maximised).
        let sample = if flag("sample") { "sample&" } else { "" };
        let url = format!("{path}?{sample}open={}", String::from(js_sys::encode_uri_component(key)));
        let at = |v: Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>| v.ok().and_then(|x| x.as_f64()).unwrap_or(0.0) as i32 + 60;
        let features = format!("popup=yes,width=940,height=740,left={},top={}", at(w.screen_x()), at(w.screen_y()));
        // A blocked pop-up opens nothing: then the message shows in a window drawn in the page.
        matches!(w.open_with_url_and_target_and_features(&url, "_blank", &features), Ok(Some(_)))
    }
    fn close_page(&mut self) {
        if let Some(w) = web_sys::window() {
            let _ = w.close();
        }
    }
    fn download(&mut self, name: &str, bytes: &[u8]) {
        if let Err(e) = download(name, bytes) {
            log::error!("download of {name} failed: {e}");
        }
    }
    fn random_bytes(&mut self) -> Option<[u8; 28]> {
        let mut bytes = [0u8; 28];
        getrandom::fill(&mut bytes).ok().map(|()| bytes)
    }
    fn restore(&mut self, files: Vec<(String, Vec<u8>)>, state: serde_json::Value) -> Result<(), String> {
        if !self.keeps {
            return Err("this page keeps nothing between visits (the sample mailbox, or a browser without its storage), so there's nowhere to bring a backup in".into());
        }
        *self.restore.borrow_mut() = Some((files, state));
        self.ctx.request_repaint();
        Ok(())
    }
    fn pick_later(&mut self, purpose: &Picked) -> bool {
        let (picked, ctx, purpose) = (self.picked.clone(), self.ctx.clone(), purpose.clone());
        let dialog = match purpose {
            Picked::Backup => rfd::AsyncFileDialog::new().add_filter("MailCraft backup", &["mailcraft-backup"]),
            Picked::Rules | Picked::Categories => rfd::AsyncFileDialog::new().add_filter("MailCraft file", &["json"]),
            Picked::Picture | Picked::ContactPicture => {
                rfd::AsyncFileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "gif", "webp", "bmp"])
            }
            Picked::Certificate(_) => rfd::AsyncFileDialog::new().add_filter("Certificate with its key", &["p12", "pfx"]),
            Picked::Attach => rfd::AsyncFileDialog::new(),
        };
        wasm_bindgen_futures::spawn_local(async move {
            let Some(files) = dialog.pick_files().await else { return };
            for f in files {
                let bytes = f.read().await;
                picked.borrow_mut().push((purpose.clone(), f.file_name(), bytes));
            }
            ctx.request_repaint();
        });
        true
    }
    fn take_picked(&mut self) -> Vec<(Picked, String, Vec<u8>)> {
        std::mem::take(&mut self.picked.borrow_mut())
    }
    fn cjk_font(&mut self, lang: &str) -> Option<(Vec<u8>, u32)> {
        match &*self.font.borrow() {
            FontFetch::Here(bytes) if lang == "zh-hans" => Some((bytes.clone(), 0)),
            _ => None,
        }
    }
    fn want_font(&mut self, lang: &str) {
        if lang != "zh-hans" || !matches!(*self.font.borrow(), FontFetch::NotWanted) {
            return;
        }
        *self.font.borrow_mut() = FontFetch::Fetching;
        let (font, ctx) = (self.font.clone(), self.ctx.clone());
        wasm_bindgen_futures::spawn_local(async move {
            use mailcraft_jmap::Http as _;
            let got = crate::fetch::Fetch::default().send(mailcraft_jmap::Request::get(CJK_FONT, MAX_FONT)).await;
            *font.borrow_mut() = match got {
                // A font file starts with its version tag (OpenType's 'OTTO' or TrueType's 0x00010000);
                // a page served in its place (a host's "not found" page) isn't one.
                Ok(r) if r.status == 200 && (r.body.starts_with(b"OTTO") || r.body.starts_with(&[0, 1, 0, 0])) => FontFetch::Here(r.body),
                Ok(r) => {
                    log::warn!("{CJK_FONT}: HTTP {}, or not a font: Simplified Chinese can't be drawn", r.status);
                    FontFetch::Missing
                }
                Err(e) => {
                    log::warn!("{CJK_FONT}: {e}");
                    FontFetch::Missing
                }
            };
            ctx.request_repaint();
        });
    }
    fn font_pending(&self) -> bool {
        matches!(*self.font.borrow(), FontFetch::Fetching)
    }
}

/// Hand bytes to the browser as a download.
fn download(name: &str, bytes: &[u8]) -> Result<(), String> {
    let err = |e: wasm_bindgen::JsValue| format!("{e:?}");
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let props = web_sys::BlobPropertyBag::new();
    props.set_type("application/octet-stream");
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &props).map_err(err)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(err)?;
    let document = web_sys::window().and_then(|w| w.document()).ok_or("no document")?;
    let a = document.create_element("a").map_err(err)?.dyn_into::<web_sys::HtmlAnchorElement>().map_err(|_| "not a link".to_string())?;
    a.set_href(&url);
    a.set_download(name);
    a.click();
    web_sys::Url::revoke_object_url(&url).map_err(err)
}

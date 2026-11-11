# M3 spike findings: app architecture

Spike branch: `m3-spike` (local only), worktree `/home/ben/source/burrow-m3-spike`,
commit `5b7da52`. The code is throwaway, but every snippet below was built and
run as written. Screenshots and logs are in `docs/m3-spike/` on that branch.

**How it was verified.** Host: `cargo test --workspace` (all pass, including the
new watcher, settings, i18n and sort tests) and `cargo clippy --workspace
--all-targets -- -D warnings` (clean). GUI: nothing ran on the host session.
Every windowed run used container `burrow-m3-spike` (now removed) through
`tools/xvfb/spike.sh NAME` (scripted probes, `BURROW_SPIKE=NAME burrow`, on a
fresh sample vault in `/tmp/vault`) and `tools/xvfb/spike-keys.sh` (real
xdotool keys). `--fidelity` (r1, long-5000: all PASS) and `--release --bench`
(all PASS) still work after the editor changes.

**Versions.** Rust 2024; relm4 0.11.0 (`libadwaita`, `gnome_49`); gtk4 0.11.5,
libadwaita 0.9.2, glib/gio 0.22.10 (from Cargo.lock); container runtime GTK
4.24.1, libadwaita 1.10.0, GLib 2.90.1, gettext 1.0. New crates:

```toml
# crates/burrow-core/Cargo.toml
notify = "8.2.2"                  # latest stable; 9.0 is still rc.8
notify-debouncer-full = "0.7.0"   # latest stable, needs notify ^8.2; 0.8 is rc
# crates/burrow/Cargo.toml
gettext-rs = { version = "0.8.0", features = ["gettext-system"] }
[dev-dependencies]
tempfile = "3"
```

No `async-channel`: relm4 already re-exports a `Send` channel (`relm4::channel`,
flume) with an async `recv`, which is all the watcher bridge needs.

---

## 1. Multi-window Relm4 app

### Decision

- **Don't use `RelmApp::run`.** It launches one root component in `startup`,
  detaches it (it lives until the process ends) and adds its window. That fits
  a single-window app, not one where windows come and go and the first one may
  be the welcome window.
- **Drive the `adw::Application` directly.** Take `relm4::main_adw_application()`,
  connect `startup` and `activate` yourself, and call `run_with_args(&[argv0])`.
- **Launch each window with `Component::builder().launch(init).detach()`.** Add
  it with `main_application().add_window(..)`. The returned `Controller` is
  owned by the vault service, keyed by `WinId`.
- **Dropping a controller shuts its component down.** Relm4 runs `shutdown`,
  then drops the model and widgets.
- **The vault service is `#[derive(Clone)] struct Vault(Rc<RefCell<Inner>>)`.**
  Main-thread only, passed to each window in its `Init`. The app-level `App`
  (settings, welcome controller, `Option<Vault>`) sits in a `thread_local!`,
  so actions can reach it.
- **Closing goes through one path.** `close-request` sends `WinMsg::Close` and
  returns `Stop`. `update` saves, calls `root.destroy()`, then
  `vault.window_closed(id)`. That removes the controller and drops it from an
  idle, because we're inside that component's own `update`.
- **Ctrl+Q is `app.quit`.** It calls `App::quit`, which destroys the welcome
  window if there is one and sends `Close` to every vault window. The app ends
  by itself when the last window goes (GtkApplication releases its hold). A
  window whose save fails (FILE-04) just doesn't destroy itself, so the quit
  stops there.
- **Single instance comes free.** A second `burrow` activates the first over
  D-Bus. The `activate` handler presents the active window if there is one.
  Verified: the second process exited 0, and the first logged the activate.
- **Dev modes.** `main` sends plain `burrow` (no arguments) to `app::run()`, and
  any argument to the dev parser and `DevWindow` as before. The dev path now
  calls `allow_multiple_instances(true)`. Without it, `burrow --bench` while
  Burrow runs would only activate the running instance and exit (it's the
  same app ID). Verified: `--bench` ran normally next to a running app.

### Code (spike paths)

`crates/burrow/src/main.rs`:
```rust
fn main() {
    i18n::init();
    if std::env::args().len() == 1 {
        app::run();
        return;
    }
    let args = match dev::args::parse(std::env::args().skip(1)) { /* as before */ };
    let app = RelmApp::new(APP_ID).with_args(Vec::new());
    // A dev run must never hand itself to a running Burrow over D-Bus.
    app.allow_multiple_instances(true);
    relm4::set_global_css(include_str!("style.css"));
    app.run::<dev::window::DevWindow>(args);
}
```

`crates/burrow/src/app/mod.rs`:
```rust
pub fn run() {
    let app = relm4::main_adw_application();
    app.set_application_id(Some(crate::APP_ID));
    app.connect_startup(|app| {
        relm4::set_global_css(include_str!("../style.css"));
        App::install(Rc::new(App {
            settings: crate::settings::new(),
            vault: Default::default(),
            welcome: Default::default(),
        }));
        let quit = gio::SimpleAction::new("quit", None);
        quit.connect_activate(|_, _| App::get().quit());
        app.add_action(&quit);
        for (action, accels) in [
            ("app.quit", &["<Control>q"][..]),
            ("win.new-window", &["<Control><Shift>n"]),
            ("win.show-syntax", &["<Control>m"]),
            ("win.toggle-sidebar", &["F9"]),
            ("win.back", &["<Alt>Left"]),
            ("win.forward", &["<Alt>Right"]),
            ("window.close", &["<Control>w"]),
            // NOT F2: see gotcha G-B below.
        ] {
            app.set_accels_for_action(action, accels);
        }
    });
    app.connect_activate(|app| {
        if let Some(w) = app.active_window() { w.present(); return; } // second `burrow`
        App::get().start();
    });
    // Only argv[0]: GApplication must not parse Burrow's own options.
    let argv0: Vec<String> = std::env::args().take(1).collect();
    app.run_with_args(&argv0);
}
```

`crates/burrow/src/app/vault.rs` (the core of the service):
```rust
pub type WinId = u32;
struct WinEntry { ctl: Controller<NoteWindow>, note: Option<PathBuf> }
struct Inner {
    root: PathBuf,
    windows: BTreeMap<WinId, WinEntry>,
    next_id: WinId,
    tree: TreeStore,                       // shared sidebar model (§5)
    written: HashMap<PathBuf, u64>,        // own-write hashes (§4)
    _watcher: Option<VaultWatcher>,
}
#[derive(Clone)]
pub struct Vault(Rc<RefCell<Inner>>);

impl Vault {
    pub fn window_with(&self, note: &Path) -> Option<WinId> {
        self.0.borrow().windows.iter()
            .find(|(_, e)| e.note.as_deref() == Some(note)).map(|(id, _)| *id)
    }
    /// Message a window. Never `emit` (it unwraps, and panics once the
    /// window has shut down).
    pub fn send(&self, id: WinId, msg: WinMsg) {
        if let Some(e) = self.0.borrow().windows.get(&id) {
            e.ctl.sender().send(msg).ok();
        }
    }
    /// WIN-01: focus the window that has the note.
    pub fn present(&self, id: WinId) {
        let w = self.0.borrow().windows.get(&id).map(|e| e.ctl.widget().clone());
        if let Some(w) = w { w.present(); }        // borrow dropped first
    }
    pub fn new_window(&self, note: Option<PathBuf>) -> WinId {
        if let Some(id) = note.as_deref().and_then(|n| self.window_with(n)) {
            self.present(id);
            return id;
        }
        let id = { let mut b = self.0.borrow_mut(); b.next_id += 1; b.next_id - 1 };
        // No borrow held: init runs now and may call back into the vault.
        let ctl = NoteWindow::builder()
            .launch(WinInit { id, vault: self.clone(), note: note.clone() })
            .detach();
        let window = ctl.widget().clone();
        relm4::main_application().add_window(&window);
        self.0.borrow_mut().windows.insert(id, WinEntry { ctl, note });
        window.present();
        id
    }
    /// A window asks to show `note`; if another window has it, that one is
    /// presented instead and `false` comes back (the asking window keeps its note).
    pub fn claim(&self, id: WinId, note: &Path) -> bool {
        match self.window_with(note) {
            Some(other) if other != id => { self.present(other); false }
            _ => {
                if let Some(e) = self.0.borrow_mut().windows.get_mut(&id) {
                    e.note = Some(note.to_path_buf());
                }
                true
            }
        }
    }
    pub fn window_closed(&self, id: WinId) {
        let entry = self.0.borrow_mut().windows.remove(&id);
        if let Some(e) = entry {
            gtk::glib::idle_add_local_once(move || drop(e)); // not inside its own update
        }
    }
    pub fn close_all(&self) {
        let ids: Vec<WinId> = self.0.borrow().windows.keys().copied().collect();
        for id in ids { self.send(id, WinMsg::Close); }
    }
}
```

The welcome window becomes a vault window like this. The vault's first window
must exist before the welcome window goes, or the app has zero windows and
quits:
```rust
pub fn open_vault(&self, path: &Path) {
    crate::settings::remember_vault(&self.settings, &path.to_string_lossy());
    let vault = Vault::open(path);                   // scans, starts the watcher
    *self.vault.borrow_mut() = Some(vault.clone());
    vault.new_window(first_note(path));              // state.json restore in M3
    if let Some(ctl) = self.welcome.borrow_mut().take() {
        ctl.widget().destroy();                      // controller drops here
    }
}
```
`WelcomeMsg::Chosen(p)` calls `open_vault` from `idle_add_local_once`, because it
destroys the component whose `update` is running.

Window side (`app/window.rs`), the close path:
```rust
let s = sender.clone();
root.connect_close_request(move |_| { s.input(WinMsg::Close); glib::Propagation::Stop });
// update:
WinMsg::Close => {
    self.save();                 // FILE-02; on failure (FILE-04) show the dialog and return
    root.destroy();
    self.vault.window_closed(self.id);
}
```

### Verified (`spike.sh multi`, `spike.sh welcome`, the swap probe)

```
spike windows: 2 app windows [...]; vault windows [1, 2]
spike: window 2 asks for a.md, which window 1 has
spike: window 2: a.md is open elsewhere, presented that window
spike watch: batch on main loop 222 ms after the write: [Renamed { from: "a.md", to: "Renamed.md" }]
spike: window 1 follows its note to Renamed.md          <- vault -> WinMsg::Renamed to window 1
spike: window 2 note changed on disk                    <- vault -> WinMsg::ChangedOnDisk to window 2
spike: window 1 raw = Some(false) / window 2 raw = Some(true)   <- Ctrl+M is per window
spike: Ctrl+Q
spike: window 1 saved and closed
spike: Projects/Plan.md changed on disk since load: not saving (conflict)
spike: window 2 saved and closed
spike: app exited
--- welcome
spike windows: 1 app windows; vault windows []          (shot: m3-welcome.png, error banner)
spike: window 1 shows a.md
spike windows: 1 app windows; vault windows [1]; welcome controller kept: false; last-vault = /tmp/vault
--- closing one window
spike swap: after closing window 2: [window, view, buffer] alive = [false, false, false]; app windows = 1
```
Real keys (xdotool): Ctrl+Q closed both windows and the app exited.

### Gotchas

- **Re-entrancy is the main risk of `Rc<RefCell<Inner>>`.** `launch()` runs the
  component's `init` synchronously, and `present()` can emit focus signals
  synchronously. So:
  - never hold a `Vault` borrow across `launch`, `present`, `destroy` or any
    other GTK call that can run window code
  - sending messages is always safe, because they're queued.

  Make every `Vault` method borrow briefly, and clone what it needs out first.
- **`ComponentController::emit` unwraps.** A window that has shut down panics
  the caller. Use `ctl.sender().send(msg).ok()`.
- **The vault can read a window's state synchronously** through
  `with_window(id, |ctl| ctl.model()...)`. The spike does this to save and
  restore tree expansion around a rename. It's safe only from top-level
  callbacks (the watcher future, timeouts), never from inside a window's
  `update`, where `model()` would hit `BorrowMutError`.
- **`AdwBanner` has no `error` style class in libadwaita 1.10.** The welcome
  banner rendered grey (`docs/m3-spike/m3-welcome.png`). E1 and VLT-04's
  error banners need a small CSS rule using named colours (`@error_bg_color`,
  `@error_fg_color`), which keeps to THEME-01.
- **Relm4's tokio `RUNTIME` is lazy**, so commands still work without
  `RelmApp::run`. The spike used no commands, so this is unexercised.
- **An `AdwNavigationPage` needs a non-empty title** (Adwaita warning). Set it
  to the note's title.

---

## 2. GSettings in dev builds

### Decision

- **Schema:** `data/tech.benpaulsen.Burrow.gschema.xml` (below).
- **Build:** `crates/burrow/build.rs` copies it alone into
  `$OUT_DIR/schemas`, runs `glib-compile-schemas --strict` there, and exports
  the folder as `BURROW_SCHEMA_DIR`.
- **Runtime:** `settings::new()` uses that folder when its `gschemas.compiled`
  exists, layered over the default source, else the installed schema. It
  works for host `cargo test`/`cargo run` and in the container (its own
  `target-container` OUT_DIR) with nothing installed.
- **A flatpak or meson build** compiles in a sandbox path that doesn't exist
  at runtime, so it falls back to the installed schema automatically.

`data/tech.benpaulsen.Burrow.gschema.xml`:
```xml
<schemalist gettext-domain="burrow">
  <enum id="tech.benpaulsen.Burrow.LineWidth">
    <value nick="narrow" value="0"/><value nick="medium" value="1"/>
    <value nick="wide" value="2"/><value nick="full" value="3"/>
  </enum>
  <schema id="tech.benpaulsen.Burrow" path="/tech/benpaulsen/Burrow/">
    <key name="last-vault" type="s"><default>''</default>...</key>
    <key name="recent-vaults" type="as"><default>[]</default>...</key>
    <key name="use-system-font" type="b"><default>true</default>...</key>
    <key name="editor-font" type="s"><default>''</default>...</key>
    <key name="line-width" enum="tech.benpaulsen.Burrow.LineWidth"><default>'medium'</default>...</key>
    <key name="spell-check" type="b"><default>true</default>...</key>
    <key name="show-markdown-syntax" type="b"><default>false</default>
      <summary>Show Markdown syntax in new windows</summary>
      <description>What a new window starts with. Ctrl+M toggles it per window and is not saved here.</description>
    </key>
  </schema>
</schemalist>
```

`crates/burrow/build.rs`:
```rust
fn main() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let schema = data.join("tech.benpaulsen.Burrow.gschema.xml");
    println!("cargo:rerun-if-changed={}", schema.display());
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("schemas");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::copy(&schema, out.join("tech.benpaulsen.Burrow.gschema.xml")).unwrap();
    match Command::new("glib-compile-schemas").arg("--strict").arg(&out).status() {
        Ok(s) if s.success() => {}
        Ok(s) => panic!("glib-compile-schemas failed: {s}"),       // malformed schema = bug
        Err(e) => println!("cargo:warning=glib-compile-schemas not run ({e}); using the installed schema"),
    }
    println!("cargo:rustc-env=BURROW_SCHEMA_DIR={}", out.display());
}
```

`crates/burrow/src/settings.rs`:
```rust
fn schema() -> Option<gio::SettingsSchema> {
    let default = gio::SettingsSchemaSource::default();
    let dev = option_env!("BURROW_SCHEMA_DIR")
        .filter(|d| std::path::Path::new(d).join("gschemas.compiled").exists())
        .and_then(|d| gio::SettingsSchemaSource::from_directory(d, default.as_ref(), false).ok());
    dev.or(default)?.lookup(SCHEMA_ID, true)
}
pub fn new() -> gio::Settings {
    let schema = schema().unwrap_or_else(|| panic!("GSettings schema {SCHEMA_ID} not found"));
    gio::Settings::new_full(&schema, None::<&gio::SettingsBackend>, None)
}
#[cfg(test)]
pub fn in_memory() -> gio::Settings {
    gio::Settings::new_full(&schema().expect("schema"), Some(&gio::memory_settings_backend_new()), None)
}
pub fn line_width(s: &gio::Settings) -> LineWidth {   // = editor::view::LineWidth
    match s.enum_("line-width") { 0 => LineWidth::Narrow, 2 => LineWidth::Wide, 3 => LineWidth::Full, _ => LineWidth::Medium }
}
pub fn remember_vault(s: &gio::Settings, vault: &str) {  // VLT-05 recent order, cap 10
    let mut recent: Vec<String> = s.strv("recent-vaults").iter().map(|g| g.to_string())
        .filter(|v| v != vault).collect();
    recent.insert(0, vault.to_string());
    recent.truncate(10);
    let recent: Vec<&str> = recent.iter().map(String::as_str).collect();
    s.set_strv("recent-vaults", recent.as_slice()).ok();
    s.set_string("last-vault", vault).ok();
}
```

### Verified

- **Host tests** (`settings::tests`): the defaults, `remember_vault` ordering,
  the enum read through `enum_` and `string`, the refusal of an invalid enum
  nick, and two `in_memory()` instances not sharing state.
- **The schema is found in the container with nothing installed.** The app
  reads `show-markdown-syntax` and writes `last-vault` there.
- **Two processes.** In the container,
  `GSETTINGS_SCHEMA_DIR=<OUT_DIR>/schemas gsettings …` ran under one D-Bus
  session:
  - two concurrent `set line-width` (wide, narrow): dconf-service serialises
    them and the last writer wins (`'narrow'`)
  - a third process running `gsettings monitor` received both changes
  - `set line-width huge` is refused (exit 1).

### Answers and gotchas

- **Is the memory backend needed for tests?** Yes, for any test that writes.
  Otherwise `cargo test` writes Ben's real dconf, and in CI without a session
  bus dconf just warns. Use `Settings::new_full(.., Some(&memory_settings_backend_new()), ..)`
  per test. `GSETTINGS_BACKEND=memory` also works, but it's process-wide and
  must be set before GIO first loads its backends (setting env vars in Rust
  2024 is `unsafe`). Prefer the explicit backend.
- **Two writers:** dconf serialises them, the last write wins, and every
  process gets `changed::KEY`. Burrow is single-instance, so the realistic
  second writer is `gsettings` or dconf-editor. Connect `changed::line-width`
  and the other keys and apply them live. Don't cache values.
- **The container's dconf persists in `/root/.config/dconf/user` across
  runs.** The welcome probe's `last-vault` was still set on the next run.
  Probes should pass `BURROW_VAULT` (spike) or reset the keys first.
- **An invalid enum write** logs a GLib-GIO warning as well as returning
  `Err`. It would abort under `G_DEBUG=fatal-warnings`.
- **Debian splits `glib-compile-schemas` into `libglib2.0-bin`**, so the build
  only warns when it's missing.

---

## 3. i18n scaffolding

### Decision

- **gettext-rs 0.8.0 with `gettext-system`.** On `*-linux-gnu` that links
  glibc's built-in libintl; gettext-sys's build script returns early, so it
  doesn't build GNU gettext and needs no package. `nm -D` shows
  `gettext@GLIBC_2.2.5`, and `ldd` shows no libintl.
- **Extraction uses xgettext's native Rust parser** (`--language=Rust`, gettext
  0.24+; host and container have 1.0).
- **Strings with placeholders use named `{name}` slots** filled by a helper,
  because `format!` can't take a translated format string.

`crates/burrow/src/i18n.rs`:
```rust
pub const DOMAIN: &str = "burrow";
fn locale_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("BURROW_LOCALEDIR") { return d.into(); }
    option_env!("BURROW_LOCALEDIR").unwrap_or("/usr/share/locale").into()
}
pub fn init() {
    // SAFETY: first thing in main, before any thread exists.
    unsafe { gettextrs::setlocale(LocaleCategory::LcAll, ""); }
    let _ = gettextrs::bindtextdomain(DOMAIN, locale_dir());
    let _ = gettextrs::bind_textdomain_codeset(DOMAIN, "UTF-8");
    let _ = gettextrs::textdomain(DOMAIN);
}
pub fn gettext(msgid: &str) -> String { gettextrs::gettext(msgid) }
/// gettext_f("“{name}” moved to trash", &[("name", &title)])
pub fn gettext_f(msgid: &str, args: &[(&str, &str)]) -> String { fill(gettextrs::gettext(msgid), args) }
pub fn ngettext_f(msgid: &str, plural: &str, n: u32, args: &[(&str, &str)]) -> String {
    fill(gettextrs::ngettext(msgid, plural, n), args)
}
fn fill(mut s: String, args: &[(&str, &str)]) -> String {
    for (k, v) in args { s = s.replace(&format!("{{{k}}}"), v); }
    s
}
```

`po/LINGUAS` (comment only) and `po/POTFILES`: one path per line, `#`
comments. Leave `i18n.rs` out, or its test strings get extracted.

`tools/update-pot.sh`:
```sh
#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
grep -v '^#' po/POTFILES | grep . > /tmp/burrow-potfiles.$$
xgettext --language=Rust --from-code=UTF-8 --add-comments=Translators \
  --keyword=gettext --keyword=gettext_f --keyword=ngettext_f:1,2 \
  --package-name=burrow --files-from=/tmp/burrow-potfiles.$$ --output=po/burrow.pot
rm -f /tmp/burrow-potfiles.$$
```

### Verified

- **Extraction:** `po/burrow.pot` came out with 15 messages. It includes the
  multi-line welcome description (wrapped correctly) and strings reached
  through the path-qualified `crate::i18n::gettext_f(`. Placeholder strings
  are flagged `#, rust-format`, so `msgfmt --check` will reject a translation
  that drops or renames `{path}`.
- **Translation at runtime:** in the container, a throwaway `xx.po` (every
  msgstr prefixed `⟦xx⟧`) went through `msgfmt --check` into
  `/tmp/l10n/xx/LC_MESSAGES/burrow.mo`. Running
  `LANG=en_US.UTF-8 LANGUAGE=xx BURROW_LOCALEDIR=/tmp/l10n` translated the
  window, banner and buttons (`docs/m3-spike/m3-welcome-xx.png`). The
  catalogue was then deleted.
- **Unit test:** untranslated strings pass through `gettext_f`/`ngettext_f`
  with placeholders filled.

### Gotchas

- **glibc ignores `LANGUAGE` when the locale is `C` or `C.UTF-8`.** Measured
  with `TEXTDOMAINDIR=… LANGUAGE=xx LC_ALL=C gettext -d burrow …`: no
  translation under C or C.UTF-8, translated under en_US.UTF-8. Test with
  `LANG=en_US.UTF-8 LANGUAGE=xx`. The container already sets en_US.UTF-8.
- **`--language=C` on Rust warns "unterminated character constant"** at every
  lifetime (`'_`, `'static`) and can swallow strings after it. Use
  `--language=Rust`.
- **`gettextrs::setlocale` is `unsafe` in 0.8.** Call it first in `main`.
  GTK's init calls setlocale again later, which is fine.
- **Ellipses and curly quotes go straight into msgids** (UTF-8 source,
  `--from-code=UTF-8`).
- **The schema's `gettext-domain="burrow"`** is there for completeness.
  Translating gschema summaries is optional (GNOME apps often skip it).

---

## 4. Recursive file watching

### Decision

- **Where it lives:** `burrow_core::watch`, GTK-free.
- **What it does:** notify 8.2.2 and notify-debouncer-full 0.7.0, a 200 ms
  debounce, the Linux `NoCache` file-id cache (renames are paired by inotify
  cookies), and `Config::with_follow_symlinks(false)` (VLT-01).
- **What it emits:** raw events are classified into four vault-relative
  shapes. Dot-paths are dropped and `Access`/`Metadata` noise is filtered out.
- **Delivery to the main loop:** the debouncer thread sends each batch over
  `relm4::channel` to a `relm4::spawn_local` future that holds a `Weak` to the
  vault.
- **Latency:** about 200 ms (the debounce) to the debouncer thread, and 218 to
  225 ms on the GTK main loop, against VLT-08's 1 s. The worst case over 16
  scenarios was 200 ms on the debouncer thread.
- **Starting a watch is cheap:** 11 ms for 500 folders and 5,000 notes (one
  inotify watch per folder, walked on the calling thread).

```rust
pub enum Change {
    /// Exists now; content may differ. Unknown path = added; known = compare hash.
    /// A folder must be rescanned (files made in it before its watch existed aren't reported).
    Present { path: PathBuf, is_dir: bool },
    Removed(PathBuf),              // a folder's children go with it, no events for them
    Renamed { from: PathBuf, to: PathBuf },   // both ends inside the vault; children implied
    Rescan,                        // overflow / errors / unknown kinds
}
```

`crates/burrow-core/src/watch.rs` (classification core):
```rust
let config = notify::Config::default().with_follow_symlinks(false);
let mut debouncer = new_debouncer_opt::<_, notify::RecommendedWatcher, _>(
    DEBOUNCE, None,
    move |result: DebounceEventResult| {
        let changes = match result {
            Ok(events) => classify(&root_owned, &events),
            Err(_) => vec![Change::Rescan],
        };
        if !changes.is_empty() { on_changes(changes); }
    },
    NoCache, config)?;
debouncer.watch(root, RecursiveMode::Recursive)?;

pub fn classify(root: &Path, events: &[DebouncedEvent]) -> Vec<Change> {
    let mut out = Vec::new();
    for e in events {
        if e.need_rescan() { out.push(Change::Rescan); continue; }
        let first = e.paths.first().map(PathBuf::as_path);
        let present = |p: &Path, out: &mut Vec<Change>| {
            if let Some(rel) = relative(root, p) { out.push(Change::Present { is_dir: p.is_dir(), path: rel }); }
        };
        match e.kind {
            EventKind::Create(_) | EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Any) =>
                if let Some(p) = first { present(p, &mut out) },
            // A rename over a path with pending events (even a read) arrives as
            // Remove(Any) tagged "override", then the Create: not a removal.
            EventKind::Remove(_) if e.attrs.info() == Some("override") => {}
            EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(RenameMode::From)) =>
                if let Some(rel) = first.and_then(|p| relative(root, p)) { out.push(Change::Removed(rel)); },
            EventKind::Modify(ModifyKind::Name(RenameMode::To)) =>
                if let Some(p) = first { present(p, &mut out) },
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)) if e.paths.len() == 2 =>
                match (relative(root, &e.paths[0]), relative(root, &e.paths[1])) {
                    (Some(from), Some(to)) => out.push(Change::Renamed { from, to }),
                    (Some(from), None) => out.push(Change::Removed(from)),     // hidden (dot-name)
                    (None, Some(_)) => present(&e.paths[1], &mut out),        // e.g. .burrow-*.tmp -> note
                    (None, None) => {}
                },
            EventKind::Modify(ModifyKind::Name(_)) => if let Some(p) = first {
                if p.exists() { present(p, &mut out) }
                else if let Some(rel) = relative(root, p) { out.push(Change::Removed(rel)) }
            },
            EventKind::Access(_) | EventKind::Modify(ModifyKind::Metadata(_)) => {}
            EventKind::Any | EventKind::Other | EventKind::Modify(ModifyKind::Other) => out.push(Change::Rescan),
        }
    }
    out.dedup();
    // Removed then Present in one batch = replaced.
    let present: Vec<PathBuf> = out.iter().filter_map(|c| match c {
        Change::Present { path, .. } => Some(path.clone()), _ => None }).collect();
    out.retain(|c| !matches!(c, Change::Removed(p) if present.contains(p)));
    out
}
// relative(): strip_prefix(root); None for the root itself and any component starting with '.'
```

The bridge to the main loop (`app/vault.rs`):
```rust
fn start_watching(&self) {
    let (tx, rx) = relm4::channel::<Vec<Change>>();
    let root = self.root();
    match VaultWatcher::start(&root, move |batch| { tx.send(batch).ok(); }) {
        Ok(w) => self.0.borrow_mut()._watcher = Some(w),
        Err(e) => eprintln!("burrow: can't watch {}: {e}", root.display()),
    }
    let weak = Rc::downgrade(&self.0);
    relm4::spawn_local(async move {
        while let Some(batch) = rx.recv().await {
            let Some(inner) = weak.upgrade() else { break };
            Vault(inner).apply(batch);
        }
    });
}
```
Dropping the vault drops the `VaultWatcher`, which stops the debouncer and
drops `tx`, so the future ends.

### Exact shapes (`crates/burrow-core/tests/watch.rs`, all asserted)

| Action | Debounced raw events | `Change`s |
|---|---|---|
| create `a.md` | `Create(File)`, `Access(Open)`, `Access(Close(Write))` | `Present a.md` |
| append in place / `echo >` | `Access(Open)`, `Modify(Data(Any))`, `Access(Close(Write))` | `Present a.md` |
| `rm a.md` | `Remove(File)` | `Removed a.md` |
| `mv a.md b.md` | `Modify(Name(Both)) [a.md, b.md]` | `Renamed a.md→b.md` |
| `mv f1/a.md f2/a.md` | `Modify(Name(Both)) [f1/a.md, f2/a.md]` | `Renamed` |
| `mv f1 g1` (folder) | `Modify(Name(Both)) [f1, g1]`, nothing for children | `Renamed f1→g1` |
| mv out of vault | `Modify(Name(From))` | `Removed` |
| mv into vault (file or folder) | `Modify(Name(To))` | `Present` (`is_dir` for folders: rescan) |
| `burrow_core::fs::write_atomic` over a note | `Create(File) a.md` (the `.burrow-PID-n.tmp` create and rename are folded in), `Access(Open) ""` (the dir fsync) | `Present a.md` |
| **read, then `write_atomic`** (autosave's pre-write check) | `Remove(Any) a.md` **info="override"**, `Create(File) a.md`, … | `Present a.md` |
| vim-style save (`a.md→a.md~`, write `a.md`, rm `a.md~`) | `Create(File) a.md`, `Remove(File) a.md~` | `Present a.md`, `Removed a.md~` |
| `.burrow/state.json`, `.a.md.swp` | (events) | nothing |
| `mv a.md .a.md` | `Name(Both) [a.md, .a.md]` | `Removed a.md` |
| `mkdir new`; 300 ms later `new/n.md` | both reported | `Present new (dir)`, `Present new/n.md` |
| **`mkdir -p a/b/c && write a/b/c/deep.md` at once** | only `Create(Folder) a` | `Present a (dir)`: **the file is never reported** |
| file created in a folder after the folder was renamed | new path (`g1/deep/b.md`) | correct |
| a folder moved in, then a file inside it | both reported | the moved-in folder is watched |
| `a→b`, then `b→c` quickly | `Name(Both) [a, c]` | one rename |
| swap: `a→t`, `b→a`, `t→b` | `Name(Both) [a, b]`, `Name(Both) [b, a]` in one batch | two renames that must be applied **simultaneously** |
| `rm -r f` | `Remove(Folder) f` only | `Removed f` |

### Own-write suppression (VLT-08)

Burrow's own saves arrive as `Present{path}` for a known path, sometimes
preceded by the `override` Remove, which is now filtered.

- **Before writing,** the saver records the hash of the text it's about to
  write (`vault.note_written(rel, &text)`).
- **On `Present` for a known path,** `apply` reads the file and compares
  hashes:
  - **equal:** ignore it
  - **different:** it's an outside change, and the window gets
    `WinMsg::ChangedOnDisk`.
- **Timing doesn't matter.** If Burrow writes v1 then v2 before the event,
  the file holds v2, which matches.

`multi` probe:
`Projects/Plan.md changed on disk: outside change` → `window 2 note changed on disk`.

### Gotchas

1. **A folder that is `Present` must be rescanned from disk** (the
   `mkdir -p` race). `TreeStore::insert` on a folder scans it, which also
   covers moved-in folders. Verified: `Projects/Sub/Deeper/deep.md` showed up
   after `mkdir -p` and a write.
2. **Folder renames and removals carry no child events.** The index, the tree
   and every window whose note is under the folder must re-prefix (the spike
   does this for windows via `strip_prefix`).
3. **Apply each batch's renames against the pre-batch paths, as a
   permutation.** The swap case delivers `a→b, b→a`. Applied one after the
   other, the window on `a` moves to `b` and then back to `a`. The spike
   doesn't handle this yet. It belongs in core, with a test.
4. **`Present` on an open note doesn't mean it changed.** Compare hashes.
   `Present` on an unknown `.md` means added. Images are `Present` too; the
   index wants them, the tree doesn't.
5. **`Access(Open)` events fire for every directory the debouncer or
   `read_dir` opens.** Burrow's own scan produces a burst at start-up. They're
   filtered.
6. **Tests are slow** (real inotify and the 200 ms debounce: about 15 s for
   the shapes test). Keep them in `burrow-core/tests/watch.rs`. The raw-shape
   printer `tests/watch_raw.rs` is `#[ignore]`d.

---

## 5. Sidebar tree

### Decision

- **The model:** a `gtk::ListView` over `gtk::SingleSelection` over
  `gtk::TreeListModel::new(root, passthrough=false, autoexpand=false, create)`.
- **The shared store:** `TreeStore`, owned by the vault and shared by every
  window. It is nested `gio::ListStore`s, one per folder, each kept sorted
  with `insert_sorted` (folders first, then natural, case-insensitive). Rows
  are `glib::BoxedAnyObject(Node { rel, name, children: Option<ListStore> })`,
  and `create` returns the folder's child store.
- **What's per window:** each window builds its own `TreeListModel` over the
  shared root, so a new file is inserted once and shows everywhere, while
  expansion and selection stay per window.
- **The split view:** `adw::NavigationSplitView`, with
  `min_sidebar_width = max_sidebar_width = 272.0` (sp; equal to px at 100 %
  text scale). It's the widget WIN-04 asks for, and it collapses into
  separate sidebar and content pages at a 600 sp breakpoint later.
- **F9 (hide sidebar) is `set_collapsed(true)` with `show_content(true)`.** The
  content header's back button is turned off, and a "Show Sidebar" toggle is
  shown in its place. F9 again restores it. `NavigationSplitView` has no
  `show-sidebar` (only `OverlaySplitView` does), and `OverlaySplitView`
  collapses into an overlay drawer, not into pages, so it can't meet WIN-04.
  Interaction with the M8 breakpoint: the breakpoint also sets `collapsed`,
  so the window must track "user hid the sidebar" separately and set the
  back button and toggle from both.

Key code (`crates/burrow/src/app/sidebar.rs`):
```rust
let model = gtk::TreeListModel::new(store.root().clone(), false, false, |item| {
    node(item).children.clone().map(|c| c.upcast::<gio::ListModel>())
});
let selection = gtk::SingleSelection::new(Some(model.clone()));
selection.set_autoselect(false);
selection.set_can_unselect(true);
// factory: setup = TreeExpander > Box(Image, Label); bind = ex.set_list_row(Some(&row)),
// icon folder-symbolic / text-x-generic-symbolic, label = node.name
let list = gtk::ListView::new(Some(selection.clone()), Some(factory));
list.add_css_class("navigation-sidebar");

// Enter / double-click: GTK's "activate". Folders toggle, notes open.
list.connect_activate(move |_, pos| {
    let Some(row) = m.row(pos) else { return };
    let Some(obj) = row.item() else { return };
    let (is_dir, rel) = { let n = node(&obj); (n.is_dir(), n.rel.clone()) };
    if is_dir { row.set_expanded(!row.is_expanded()) } else { on(SidebarEvent::Open(rel)) }
});
// Shift+Enter, F2, Delete only while focus is in the list (NAV-03).
let keys = gtk::EventControllerKey::new();
keys.set_propagation_phase(gtk::PropagationPhase::Capture); // before the list's own Enter binding
keys.connect_key_pressed(move |_, key, _, mods| {
    use gtk::gdk::{Key, ModifierType};
    let mods = mods & gtk::accelerator_get_default_mod_mask();
    let Some(rel) = sel() else { return glib::Propagation::Proceed };
    let ev = match (key, mods) {
        (Key::Return | Key::KP_Enter | Key::ISO_Enter, ModifierType::SHIFT_MASK) => SidebarEvent::OpenInNewWindow(rel),
        (Key::F2, m) if m.is_empty() => SidebarEvent::Rename(rel),
        (Key::Delete | Key::KP_Delete, m) if m.is_empty() => SidebarEvent::Trash(rel),
        _ => return glib::Propagation::Proceed,
    };
    on(ev);
    glib::Propagation::Stop
});
list.add_controller(keys);

/// Expansion is synchronous: the children's rows exist when set_expanded returns.
pub fn expand(&self, rel_dir: &Path) {
    let mut acc = PathBuf::new();
    for comp in rel_dir.components() {
        acc.push(comp);
        if let Some(row) = self.position_of(&acc).and_then(|p| self.model.row(p)) { row.set_expanded(true); }
    }
}
pub fn select(&self, rel: &Path) -> bool {
    if let Some(parent) = rel.parent() { self.expand(parent); }
    let Some(pos) = self.position_of(rel) else { return false };
    self.selection.set_selected(pos);
    self.list.scroll_to(pos, gtk::ListScrollFlags::NONE, None::<gtk::ScrollInfo>);
    true
}
// position_of = linear scan of model.row(i).item().rel; fine at sidebar sizes,
// index it if a 5,000-note vault with everything expanded is slow.
```
`TreeStore::insert` finds the parent store by walking components and uses
`insert_sorted`. `TreeStore::rename` removes the row and re-inserts the same
object under the new parent; a folder keeps its child store, and its rows'
`rel`s are re-prefixed.

### Verified (`spike.sh tree`, `spike-keys.sh`, `docs/m3-spike/m3-tree.png`)

```
|> Journal                      folders first, natural sort: Day 1, 2, 3, 10
|> Projects                     photo.png, .obsidian/, symlinked LinkedFolder/ not listed
|  a
|  b
select(Journal/Day 10.md) -> expands Journal, selected index 4
external: mv Projects Proj2 (Projects and Archive expanded) + write Journal/Day 4.md
|v Journal  ... Day 3, Day 4, Day 10      <- inserted in place, Journal stayed expanded,
|v Proj2                                     selection followed "Day 10" to index 5
|  v Archive
|      Old
|    Plan
expanded = ["Journal", "Proj2", "Proj2/Archive"]
```

Real keys (xdotool, in this order):

| Focus | Key | Result |
|---|---|---|
| tree row "b" | F2 | `Rename("b.md")` |
| tree row "b" | Delete | `Trash("b.md")` |
| editor body | F2 | the window action `win.rename-note` |
| editor body | Delete | nothing reached the tree |
| tree row "b" | Return | opened b in this window |
| tree row "a" | Shift+Return | opened a in a new window 2 |

The `multi` probe also showed that a new file inside an expanded folder
appears in both windows without collapsing anything.

### Gotchas (candidate §6.1 rows)

- **G-A. Moving a row loses its expansion.** Removing a row from (or moving it
  out of) a `ListStore` under a `TreeListModel` drops its `TreeListRow`, so
  the folder and every folder under it collapse in every window. That covers
  a rename and a move; an `items_changed` on that row does the same.
  Handling: before `TreeStore::rename`, read each window's `expanded()`,
  remap the paths under `from` to `to`, and re-`expand()` them after. Better
  for M3: each `Sidebar` keeps its own `HashSet<PathBuf>` of expanded folders
  (it's needed for state.json anyway), updated from the rows' expanded state,
  and re-applies it after any structural change.
- **G-B. Application accelerators run before the focused widget's key
  controllers,** even capture-phase ones. With `F2` set through
  `set_accels_for_action("win.rename-note", ["F2"])`, the tree never saw F2.
  Handling: keys that are both window-wide and tree-local (F2) aren't app
  accels. They're a `gtk::ShortcutController` on the window with
  `PropagationPhase::Bubble` and `NamedAction("win.rename-note")`, so the
  tree's handler runs first and stops the event. Verified with real keys
  after the change. Menu items can still show "F2" through the `accel`
  attribute on the `gio::MenuItem`.
- **The `NavigationSplitView` hide-sidebar trick:** see the decision above.
- **`BoxedAnyObject` is enough for the spike,** but rows don't update when a
  `Node` changes (no property notify). M3 should use a small `SidebarItem`
  GObject subclass with `name` and `path` properties, bound in the factory.
  Renames then only re-sort, and labels update in place for an in-folder
  rename where the position doesn't change.
- **NAV-01's "Tags" section (M4) can't sit in a `Box` under the `ListView`**
  in the same scroller without losing `ListView` recycling. Plan for a
  `FlattenListModel` (tree, then a tags section) or `ListView` section
  headers.

---

## 6. Per-note editor lifecycle

### Decision

Use **a fresh `LiveEditor` + `ScrolledWindow` + `NoteHeader` per note**, with
**no pool**:

1. Build them with an empty buffer.
2. Set the note's title in the header.
3. `toolbar.set_content(header)`.
4. **`editor.load(text)` once, after the next frame has painted** (a one-shot
   `after-paint` on the window's frame clock).
5. Drop the old `Pane` (editor, header and the note's document state).

This gives a clean undo history per visit (ED-17) and no stale editor state.
It's faster than reloading into a shown editor at every size measured, and
with the leak fixes below it frees everything.

### Measurements (release build, Xvfb container, `spike.sh swap`; µs after the swap began)

| Note | Fresh editor, load before attach: sync / first frame | **Fresh, load after first paint: sync / content frame** | Reload into the shown editor: sync / first frame |
|---|---|---|---|
| small (r1, b) | 1.2–4 ms / median 11 ms | — | — |
| 5,000 lines | 6.8–7.7 ms / 39–47 ms | 1.2 ms + 6.6 ms / **21–22 ms** | 22–24 ms / 25–27 ms |
| 1 MB | 38–47 ms / **240–290 ms** | 1.3–2.3 ms + 38–45 ms / **54–56 ms** | 83–85 ms / 86–88 ms |

- PERF-03 (1 MB first screen in 200 ms) **fails** if the fresh editor is
  loaded before it's attached, and passes comfortably if it's loaded after
  the first paint. The empty body shows for one frame (the title is already
  set).
- Frame-phase timestamps show the 200 ms is spent inside GTK's `layout` phase
  of the first frame: the first layout of a new `GtkTextView` whose buffer
  already holds a long text. The same buffer loaded into a view that has
  already been allocated costs about 2 ms of layout.

Recommended swap (`Pane::new`, from the spike's
`SPIKE_LOAD_AFTER_ALLOCATE` path):
```rust
let editor = LiveEditor::new(base_dir);          // empty buffer
let view = editor.view().clone();
view.set_line_width(settings::line_width(&settings));
let scroller = gtk::ScrolledWindow::builder()
    .hscrollbar_policy(gtk::PolicyType::Never).child(&view).build();
let header = NoteHeader::new(&scroller, &view);
header.title().set_text(&stem(&rel));
content_toolbar.set_content(Some(header.widget()));
// §6.1 G-C: load once the empty view has been laid out.
if let Some(clock) = content_toolbar.frame_clock() {
    let (ed, text) = (editor.clone(), text.clone());
    let id = Rc::new(Cell::new(None::<glib::SignalHandlerId>));
    let id2 = id.clone();
    let h = clock.connect_after_paint(move |c| {
        let Some(h) = id2.take() else { return };
        c.disconnect(h);
        ed.load(&text);          // + raw state, cursor/scroll restore, search highlight…
    });
    id.set(Some(h));
}
// The old pane drops when `self.pane` is replaced.
```
Pending work needs care: anything that touches the editor before the load
(cursor placement from history, raw mode) must run after it. Saving must not
run on a pane whose load hasn't happened yet (its empty text would hash
differently). Give `Pane` a `loaded: Cell<bool>`. A window that isn't mapped
yet (a new window's first note) has no frame clock until it's realized, so
there, load straight away or after `map`.

### Leaks found and fixed (both in the spike commit)

Before the fixes, every switched-away note stayed alive. Tracked with
`glib::WeakRef` over 40 switches: `Buffer`, `LiveView`, the `NoteHeader`
overlay and the `ScrolledWindow` were 40/40 alive. RSS grew about 0.7 MB per
switch, and `adw::StyleManager` gained one `notify::dark` and one
`notify::accent-color` handler per editor.

1. **`NoteHeader::new` leaked the whole pane.** `adj.connect_value_changed`
   captured the `gtk::Overlay` strongly. The adjustment belongs to the
   scroller inside that overlay, so it formed a cycle that GTK4 never breaks.
   Isolated by bisection: fixing only this reference freed everything.
   Fix: capture `overlay.downgrade()`. The title's focus-leave controller
   also captured the title strongly. That alone didn't leak, because GTK
   drops a widget's controllers at dispose, but it's now weak too.
2. **`LiveEditor` never disconnected its `StyleManager` handlers.** They hold
   only a `Weak<Inner>`, so each one is small, but they pile up forever. Fix:
   `Inner` keeps the `SignalHandlerId`s and disconnects them in
   `impl Drop for Inner`:
   ```rust
   style_handlers: RefCell<Vec<glib::SignalHandlerId>>,
   impl Drop for Inner {
       fn drop(&mut self) {
           let sm = adw::StyleManager::default();
           for h in self.style_handlers.take() { sm.disconnect(h); }
       }
   }
   // in new(): let h = sm.connect_notify_local(Some(prop), ...); inner.style_handlers.borrow_mut().push(h);
   ```

After the fixes, 160 switches gave:
- `Buffer`, `LiveView`, overlay and scroller: 0 of 160 alive
- `StyleManager` handlers constant at 2 and 1
- RSS flat at 119 MB from switch 40 to switch 160 (it rises from 101 MB in
  the first 40 switches, then holds: glyph and texture caches warming up, not
  a leak).

Closing a window frees it too (window, view and buffer weak refs all dead).

### What `LiveEditor` connects, and whether dropping cleans it up

| Connection | Target's lifetime | Captures | On drop |
|---|---|---|---|
| `GestureClick`, `EventControllerKey`, `EventControllerLegacy`, `EventControllerFocus` on the view | the view | `Weak<Inner>` | gone with the view |
| `copy-clipboard`, `cut-clipboard`, `move-cursor` (×2) on the view | the view | Weak | gone with the view |
| `notify::top-margin` and `notify::vadjustment` on the view | the view | Weak | gone with the view |
| `value-changed` and `changed` on the **vadjustment** (connected inside `notify::vadjustment`) | the scroller | Weak | fine with a scroller per note. If a scroller were ever reused, these would pile up on it: disconnect them, or keep the scroller per note |
| buffer `changed`, `notify::cursor-position`, `mark-set`, `undo`/`redo` (×4), `delete-range` (×2), `insert-text` | the buffer | Weak | gone with the buffer |
| `LiveView` `on_margin` and `on_width` callbacks (stored in the view's imp) | the view | Weak | gone with the view |
| idle and timeout sources (`schedule`, `schedule_position`, `schedule_chunks`, image loads) | the main context | Weak, and stop on a failed upgrade | they run at most once more, then end |
| **`adw::StyleManager` `notify::dark` / `notify::accent-color`** | the app | Weak | **must be disconnected: fixed above** |
| `NoteHeader`: overlay `get-child-position` (strong view and adjustment) | the overlay | strong refs to descendants | fine (no cycle) |
| `NoteHeader`: **adjustment `value-changed` → overlay** | the scroller | was strong | **must be weak: fixed above** |

Rules for M3 code:
- Every closure connected to an object that outlives the widget, or that the
  widget's own subtree owns, captures weakly.
- Every handler on a singleton (`StyleManager`, `gio::Settings`, the
  `Vault`'s own signals if it ever gets any) is disconnected in `Drop`.
- Keep a `WeakRef` leak probe like the spike's (`report_weaks` in
  `app/probe.rs`) as a `--dev` check or a fidelity check.

### Candidate §6.1 row

- **G-C. A fresh `GtkTextView`'s first layout is slow when its buffer
  already holds a long text.** About 200 ms for 1 MB, inside the first
  frame's layout. A view that has already been allocated, then filled, lays
  out in about 2 ms.
  - **Handling:** attach the editor empty, and `load` after the first
    `after-paint`.
  - **Caveat:** the M2 figure of "reload into a shown editor: 2 s for 1 MB"
    was measured after a full idle restyle. Here a reload came about 1 s
    after opening and took 85 ms. Either way, fresh-and-deferred is faster.

---

## Proposed module layout for M3

```
crates/burrow-core/src/
  vault/mod.rs      VaultTree scan (VLT-01 ignore rules, symlinks, 10 MB flag), natural_cmp,
                    entry kinds (note, folder, image/other for the index)
  vault/watch.rs    VaultWatcher, Change, classify(), apply_batch() that maps a batch of
                    renames as one permutation (gotcha 3), unit-tested
  vault/state.rs    serde for .burrow/settings.json and state.json (VLT-02): windows
                    {note, size, sidebar_shown}, expanded folders, auto-titled set, MRU (cap 50)
  doc.rs            NoteDoc (GTK-free): rel path, LineEnding, BOM, saved_hash, auto_titled,
                    read-only reason (FILE-01 / VLT-01 size), and decisions:
                    on_disk_change(hash, dirty) -> Ignore | ReloadSilently | Conflict,
                    pre_write_check(disk_hash) -> Write | Conflict
  fs.rs             + content_hash(&[u8]) -> u64, resolve_symlink_target (FILE-02), size check
  title.rs          + unique_name(folder, stem) (NOTE-03 collisions)

crates/burrow/src/
  main.rs           dispatch: no args -> app::run(); args -> dev (NON_UNIQUE)
  i18n.rs           init, gettext, gettext_f, ngettext_f
  settings.rs       new(), in_memory() (tests), line_width(), remember_vault()
  app/mod.rs        run(): startup (css, App::install, actions, accels), activate
  app/app.rs        App { settings, welcome: Option<Controller<Welcome>>, vault: Option<Vault> },
                    thread_local get(); start() (VLT-03/04), open_vault(), switch_vault() (VLT-05), quit()
  app/vault.rs      Vault(Rc<RefCell<Inner>>): window registry {WinId -> Controller, note},
                    new_window, claim, present, send, window_closed, close_all,
                    TreeStore, own-write hashes, MRU, watcher bridge, apply(batch)
  app/sidebar.rs    TreeStore (shared), SidebarItem GObject, Sidebar (per window): select,
                    expand, expanded set, keys -> SidebarEvent
  app/window/mod.rs NoteWindow component; actions (new-window, show-syntax, toggle-sidebar,
                    back/forward, rename-note via bubble-phase F2), main menu D4 (M3 items)
  app/window/pane.rs Pane { doc: NoteDoc, editor, header, loaded }: deferred load, autosave
                    timer (1 s), save(), banners (E1 conflict, deleted, UTF-8, too large),
                    title field commit (NOTE-01/04), auto-title (NOTE-03)
  app/welcome.rs    Welcome component (F3), missing-vault banner
  app/dialogs.rs    UnsavedChanges (FILE-04) as an AdwAlertDialog
  dev/…             unchanged (DevWindow keeps NoteHeader + LiveEditor directly)
```

Main messages:
```rust
pub enum WinMsg {
    Open(PathBuf), OpenInNewWindow(PathBuf),
    Renamed(PathBuf),            // vault: the note moved outside Burrow (follow, no banner)
    ChangedOnDisk, DeletedOnDisk,// vault: hash differs / Removed(path) for the open note
    Sidebar(SidebarEvent),       // Open | OpenInNewWindow | Rename | Trash (M4)
    Back, Forward,               // NAV-07, Alt+Left/Right
    ToggleSidebar,               // F9
    SetRaw(bool),                // Ctrl+M, per window
    RenameNote,                  // F2 at window scope: focus the title, select it
    Autosave,                    // 1 s after the last edit
    Close,                       // close-request and Ctrl+Q: save, then destroy
}
pub enum WelcomeMsg { Create, OpenExisting, Chosen(PathBuf) }
```

`Vault` is a plain service, not a component. It talks to windows only through
`send(id, WinMsg)`, plus the synchronous `with_window` for tree-state
save/restore. Windows talk to it through method calls on their cloned handle
(`claim`, `note_written`, `new_window`, `window_closed`).

## Notes for the plan and Ben's decisions file

- **F2 feasibility (decisions.md "check with spike"): feasible.** The tree's
  F2 and the window's F2 coexist once the window F2 is a bubble-phase
  shortcut (G-B). A tree F2 on another note can send `Open(rel)` then
  `RenameNote`, which is queued, so it runs after the swap.
- **`DefaultHasher` for content hashes works for in-process comparison.**
  Hashing `&[u8]` already includes the length.
- **The watcher is already wired to the main loop,** with about 220 ms
  end-to-end latency. VLT-08's 1 s budget leaves room to raise the debounce
  to 300–500 ms if editors' multi-step saves split across batches. None did
  in these tests.

use iron_sheets_app_core::webview::protocol::{self, FromHelper};
use std::io::Write;
use std::sync::{Mutex, OnceLock};

static OUT: OnceLock<Mutex<Box<dyn Write + Send>>> = OnceLock::new();

fn out(m: FromHelper) {
    if let Some(o) = OUT.get() {
        let mut o = o.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let _ = o
            .write_all(protocol::encode(&m).as_bytes())
            .and_then(|()| o.flush());
    }
}

fn protocol_out() -> Box<dyn Write + Send> {
    #[cfg(unix)]
    {
        use std::os::fd::AsFd;
        if let Ok(fd) = std::io::stdout().as_fd().try_clone_to_owned() {
            // SAFETY: dup2 on the process's own standard descriptors, before any other thread exists.
            unsafe { libc::dup2(2, 1) };
            return Box::new(std::fs::File::from(fd));
        }
    }
    Box::new(std::io::stdout())
}

pub fn run() -> ! {
    let _ = OUT.set(Mutex::new(protocol_out()));
    std::panic::set_hook(Box::new(|info| {
        out(FromHelper::Error {
            message: info.to_string(),
        });
        std::process::exit(1);
    }));
    let mut args = std::env::args_os().skip(1);
    let (mut data_dir, mut windowed, mut embed) = (None, false, false);
    while let Some(a) = args.next() {
        if a == "--data-dir" {
            data_dir = args.next().map(std::path::PathBuf::from);
        }
        windowed |= a == "--windowed";
        embed |= a == iron_sheets_app_core::webview::EMBED_ARG;
    }
    #[cfg(target_os = "linux")]
    linux::run(data_dir, windowed, embed);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (windowed, embed);
        tao_window(data_dir);
    }
}

fn fail(message: String) -> ! {
    out(FromHelper::Error { message });
    std::process::exit(1);
}

#[cfg(not(target_os = "linux"))]
fn tao_window(data_dir: Option<std::path::PathBuf>) -> ! {
    use iron_sheets_app_core::webview::protocol::{ToHelper, is_web_url};
    use std::io::BufRead;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::window::WindowBuilder;
    use wry::{NewWindowResponse, PageLoadEvent, WebContext, WebViewBuilder};

    enum Ev {
        Cmd(ToHelper),
        Eof,
        Title(String),
    }

    let event_loop = EventLoopBuilder::<Ev>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    {
        let proxy = proxy.clone();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                if let Some(m) = protocol::decode::<ToHelper>(&line) {
                    let _ = proxy.send_event(Ev::Cmd(m));
                }
            }
            let _ = proxy.send_event(Ev::Eof);
        });
    }

    let window = match WindowBuilder::new()
        .with_title("iron sheets - browser")
        .build(&event_loop)
    {
        Ok(w) => w,
        Err(e) => fail(format!("Cannot open the browser window: {e}")),
    };
    let mut context = WebContext::new(data_dir);
    let (title_proxy, popup_proxy) = (proxy.clone(), proxy.clone());
    let builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_url("about:blank")
        .with_navigation_handler(|url| is_web_url(&url) || url == "about:blank")
        .with_new_window_req_handler(move |url, _| {
            if is_web_url(&url) {
                let _ = popup_proxy.send_event(Ev::Cmd(ToHelper::Open { url }));
            }
            NewWindowResponse::Deny
        })
        .with_document_title_changed_handler(move |t| {
            let _ = title_proxy.send_event(Ev::Title(t));
        })
        .with_on_page_load_handler(|ev, url| {
            if is_web_url(&url) {
                out(FromHelper::Url { url });
            }
            out(FromHelper::Loading {
                loading: matches!(ev, PageLoadEvent::Started),
            });
        });
    let webview = match builder.build(&window) {
        Ok(w) => w,
        Err(e) => fail(format!("Cannot create the web view: {e}")),
    };
    out(FromHelper::Ready);

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let _keep = &context;
        let done = match event {
            Event::UserEvent(Ev::Cmd(cmd)) => {
                let r = match cmd {
                    ToHelper::Open { url } if is_web_url(&url) => webview.load_url(&url),
                    ToHelper::Open { url } => Err(wry::Error::Io(std::io::Error::other(format!(
                        "not a web address: {url}"
                    )))),
                    ToHelper::Back => webview.evaluate_script("history.back()"),
                    ToHelper::Forward => webview.evaluate_script("history.forward()"),
                    ToHelper::Reload => webview.reload(),
                    ToHelper::Focus => {
                        window.set_focus();
                        Ok(())
                    }
                    ToHelper::Close => return *flow = ControlFlow::Exit,
                    _ => Ok(()),
                };
                if let Err(e) = r {
                    out(FromHelper::Error {
                        message: e.to_string(),
                    });
                }
                false
            }
            Event::UserEvent(Ev::Title(t)) => {
                window.set_title(&format!("iron sheets - {t}"));
                out(FromHelper::Title { title: t });
                false
            }
            Event::UserEvent(Ev::Eof) => true,
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                out(FromHelper::Closed);
                true
            }
            _ => false,
        };
        if done {
            *flow = ControlFlow::Exit;
        }
    });
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{fail, out};
    use gtk::prelude::*;
    use gtk::{cairo, gdk, glib};
    use iron_sheets_app_core::webview;
    use iron_sheets_app_core::webview::protocol::{
        self, ALT, CTRL, FromHelper, MenuItem, SHIFT, ToHelper, is_web_url,
    };
    use std::cell::RefCell;
    use std::io::BufRead;
    use std::path::PathBuf;
    use webkit2gtk::{HitTestResultExt, OptionMenuExt, WebViewExt};
    use wry::{
        NewWindowResponse, PageLoadEvent, WebContext, WebViewBuilder, WebViewBuilderExtUnix,
        WebViewExtUnix,
    };

    const EMBED_ORIGIN: &str = "http://embed.localhost/";

    struct Shm {
        path: PathBuf,
        map: memmap2::MmapMut,
        w: i32,
        h: i32,
    }

    impl Drop for Shm {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    struct St {
        wv: wry::WebView,
        view: webkit2gtk::WebView,
        off: Option<gtk::OffscreenWindow>,
        window: Option<gtk::Window>,
        dirty: bool,
        scratch: Option<cairo::ImageSurface>,
        busy: bool,
        queued: bool,
        shm: Option<Shm>,
        menu: Option<webkit2gtk::OptionMenu>,
        cursor: &'static str,
        link: Option<String>,
        buttons: gdk::ModifierType,
        embed: bool,
    }

    thread_local! {
        static ST: RefCell<Option<St>> = const { RefCell::new(None) };
    }

    fn with(f: impl FnOnce(&mut St) + 'static) {
        ST.with(|c| match c.try_borrow_mut() {
            Ok(mut s) => {
                if let Some(s) = s.as_mut() {
                    f(s);
                }
            }
            Err(_) => {
                glib::idle_add_local_once(move || with(f));
            }
        });
    }

    fn quit() -> ! {
        ST.with(|c| c.try_borrow_mut().map(|mut s| s.take()).ok());
        std::process::exit(0);
    }

    pub fn run(data_dir: Option<PathBuf>, windowed: bool, embed: bool) -> ! {
        for (k, v) in [
            ("WEBKIT_DISABLE_DMABUF_RENDERER", "1"),
            ("GTK_OVERLAY_SCROLLING", "0"),
            ("GDK_SCALE", "1"),
            ("GDK_DPI_SCALE", "1"),
        ] {
            if std::env::var_os(k).is_none() {
                // SAFETY: no other thread exists yet.
                unsafe { std::env::set_var(k, v) };
            }
        }
        if let Err(e) = gtk::init() {
            fail(format!("Cannot start GTK: {e}"));
        }
        gdk::error_trap_push();
        std::thread::spawn(|| {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                if let Some(m) = protocol::decode::<ToHelper>(&line) {
                    glib::MainContext::default().invoke(move || with(move |s| handle(s, m)));
                }
            }
            glib::MainContext::default().invoke(|| quit());
        });

        let mut context = WebContext::new(data_dir);
        let mut builder = WebViewBuilder::new_with_web_context(&mut context)
            .with_url("about:blank")
            .with_navigation_handler(|url| is_web_url(&url) || url == "about:blank")
            .with_new_window_req_handler(move |url, _| {
                if embed {
                    out(FromHelper::Popup { url });
                } else if is_web_url(&url) {
                    glib::idle_add_local_once(move || {
                        with(move |s| handle(s, ToHelper::Open { url }));
                    });
                }
                NewWindowResponse::Deny
            })
            .with_document_title_changed_handler(|t| {
                with(move |s| {
                    if let Some(w) = &s.window {
                        w.set_title(&format!("iron sheets - {t}"));
                    }
                    out(FromHelper::Title { title: t });
                });
            })
            .with_on_page_load_handler(|ev, url| {
                let started = matches!(ev, PageLoadEvent::Started);
                if started {
                    with(|s| {
                        if s.link.take().is_some() && s.off.is_some() {
                            s.cursor = "default";
                            out(FromHelper::Cursor {
                                cursor: s.cursor.into(),
                                link: None,
                            });
                        }
                    });
                }
                if is_web_url(&url) {
                    out(FromHelper::Url { url });
                }
                out(FromHelper::Loading { loading: started });
            });
        if embed {
            builder = builder
                .with_autoplay(false)
                .with_download_started_handler(|_, _| false);
        }
        let (off, window) = if windowed {
            (None, Some(new_window()))
        } else {
            (Some(gtk::OffscreenWindow::new()), None)
        };
        let built = match (&off, &window) {
            (Some(o), _) => builder.build_gtk(o),
            (_, Some(w)) => builder.build_gtk(w),
            _ => unreachable!(),
        };
        let wv = match built {
            Ok(w) => w,
            Err(e) => fail(format!("Cannot create the web view: {e}")),
        };
        let view = wv.webview();
        connect(&view);
        if embed {
            view.connect_web_process_terminated(|_, why| {
                fail(format!("The page's process ended: {why:?}"));
            });
        }
        if let Some(o) = &off {
            view.set_size_request(800, 600);
            o.connect_damage_event(|_, _| {
                with(|s| {
                    s.dirty = true;
                    s.schedule();
                });
                false
            });
            o.show_all();
        }
        if let Some(w) = &window {
            w.show_all();
        }
        ST.with(|c| {
            *c.borrow_mut() = Some(St {
                wv,
                view,
                off,
                window,
                dirty: false,
                scratch: None,
                busy: false,
                queued: false,
                shm: None,
                menu: None,
                cursor: "default",
                link: None,
                buttons: gdk::ModifierType::empty(),
                embed,
            });
        });
        out(FromHelper::Ready);
        gtk::main();
        let _keep = context;
        quit()
    }

    fn new_window() -> gtk::Window {
        let w = gtk::Window::new(gtk::WindowType::Toplevel);
        w.set_title("iron sheets - browser");
        w.set_default_size(1000, 700);
        w.connect_delete_event(|_, _| {
            out(FromHelper::Closed);
            quit()
        });
        w
    }

    fn connect(view: &webkit2gtk::WebView) {
        view.connect_show_option_menu(|_, menu, _, rect| {
            let items = (0..menu.n_items())
                .filter_map(|i| menu.item(i))
                .map(|mut it| MenuItem {
                    label: it.label().map(|l| l.to_string()).unwrap_or_default(),
                    enabled: it.is_enabled(),
                    selected: it.is_selected(),
                    group: it.is_group_label(),
                })
                .collect();
            menu.connect_close(|_| {
                with(|s| s.menu = None);
                out(FromHelper::MenuClosed);
            });
            out(FromHelper::Menu {
                items,
                rect: [rect.x(), rect.y(), rect.width(), rect.height()],
            });
            let menu = menu.clone();
            with(move |s| s.menu = Some(menu));
            true
        });
        view.connect_mouse_target_changed(|_, hit, _| {
            let cursor = if hit.context_is_link() {
                "pointer"
            } else if hit.context_is_editable() {
                "text"
            } else {
                "default"
            };
            let link = hit
                .link_uri()
                .filter(|l| hit.context_is_link() && protocol::is_offered_link(l))
                .map(String::from);
            with(move |s| {
                if (s.cursor, &s.link) != (cursor, &link) && s.off.is_some() {
                    out(FromHelper::Cursor {
                        cursor: cursor.into(),
                        link: link.clone(),
                    });
                    (s.cursor, s.link) = (cursor, link);
                }
            });
        });
        view.connect_context_menu(|v, _, _, _| {
            v.parent().is_some_and(|p| p.is::<gtk::OffscreenWindow>())
        });
    }

    impl St {
        fn schedule(&mut self) {
            if !self.queued {
                self.queued = true;
                glib::idle_add_local_once(|| {
                    with(|s| {
                        s.queued = false;
                        s.flush();
                    });
                });
            }
        }

        fn flush(&mut self) {
            if self.busy || !self.dirty {
                return;
            }
            self.dirty = false;
            let Some(off) = self.off.clone() else { return };
            let Some(src) = off.surface() else {
                return self.move_to_window("The page has no offscreen surface".into());
            };
            let (w, h) = (off.allocated_width(), off.allocated_height());
            if w <= 0 || h <= 0 {
                return;
            }
            let new = self.shm.as_ref().is_none_or(|m| (m.w, m.h) != (w, h));
            if new {
                (self.shm, self.scratch) = (None, None);
                match shm(w, h).and_then(|m| {
                    Ok((
                        m,
                        cairo::ImageSurface::create(cairo::Format::ARgb32, w, h)
                            .map_err(|e| e.to_string())?,
                    ))
                }) {
                    Ok((m, img)) => (self.shm, self.scratch) = (Some(m), Some(img)),
                    Err(e) => {
                        return self.move_to_window(format!("Cannot share the page's pixels: {e}"));
                    }
                }
            }
            let (Some(m), Some(img)) = (&mut self.shm, &self.scratch) else {
                return;
            };
            let painted = cairo::Context::new(img).and_then(|cr| {
                cr.set_operator(cairo::Operator::Source);
                cr.set_source_surface(&src, 0.0, 0.0)?;
                cr.paint()
            });
            if let Err(e) = painted {
                return out(FromHelper::Error {
                    message: format!("Cannot paint the page: {e}"),
                });
            }
            let mut rects = Vec::new();
            let _ = img.with_data(|d| {
                rects = copy_changed(&mut m.map, d, w as usize, h as usize, img.stride() as usize);
            });
            if new {
                rects = vec![[0, 0, w as u32, h as u32]];
            }
            if rects.is_empty() {
                return;
            }
            self.busy = true;
            out(FromHelper::Frame {
                shm: m.path.to_string_lossy().into_owned(),
                w: w as u32,
                h: h as u32,
                rects,
            });
        }

        fn move_to_window(&mut self, reason: String) {
            if self.embed {
                fail(reason);
            }
            let w = new_window();
            if let Err(e) = self.wv.reparent(&w) {
                return out(FromHelper::Error {
                    message: format!("{reason}; cannot show it in a window either: {e}"),
                });
            }
            self.view.set_size_request(-1, -1);
            self.view.set_zoom_level(1.0);
            w.show_all();
            (self.off, self.window, self.shm) = (None, Some(w), None);
            out(FromHelper::Windowed { reason });
        }

        fn event(&self, ty: gdk::EventType, fill: impl FnOnce(&mut gdk::ffi::GdkEvent)) {
            let focus = ty == gdk::EventType::FocusChange;
            let target: gtk::Widget = match (&self.off, focus) {
                (Some(o), true) => o.clone().upcast(),
                _ => self.view.clone().upcast(),
            };
            let Some(win) = target.window() else { return };
            let mut ev = gdk::Event::new(ty);
            let seat = win.display().default_seat();
            let keys = focus || matches!(ty, gdk::EventType::KeyPress | gdk::EventType::KeyRelease);
            ev.set_device(
                seat.and_then(|s| if keys { s.keyboard() } else { s.pointer() })
                    .as_ref(),
            );
            // SAFETY: `ev` is a fresh event of type `ty` and `fill` writes only that type's fields; the event owns the
            // window reference it is given (freed with it).
            unsafe {
                let raw = ev.as_ptr();
                (*raw).any.window = glib::translate::ToGlibPtr::to_glib_full(&win);
                fill(&mut *raw);
            }
            if focus {
                target.send_focus_change(&ev);
            } else {
                target.event(&ev);
            }
        }

        fn key(&self, keyval: u32, down: bool, mods: u32) {
            let code = self
                .view
                .window()
                .and_then(|w| gdk::Keymap::for_display(&w.display()))
                .and_then(|k| {
                    k.entries_for_keyval(keyval)
                        .first()
                        .map(|e| e.keycode() as u16)
                });
            let ty = if down {
                gdk::EventType::KeyPress
            } else {
                gdk::EventType::KeyRelease
            };
            self.event(ty, |e| {
                e.key.time = now();
                e.key.state = state(mods).bits();
                e.key.keyval = keyval;
                e.key.hardware_keycode = code.unwrap_or(0);
            });
        }
    }

    fn handle(s: &mut St, m: ToHelper) {
        let r = match m {
            ToHelper::Open { url }
                if s.embed && is_web_url(&url) && webview::wants_origin(&url) =>
            {
                s.view.load_html(&webview::framed(&url), Some(EMBED_ORIGIN));
                Ok(())
            }
            ToHelper::Open { url } if is_web_url(&url) => s.wv.load_url(&url),
            ToHelper::Open { url } => Err(wry::Error::Io(std::io::Error::other(format!(
                "not a web address: {url}"
            )))),
            ToHelper::Back => s.wv.evaluate_script("history.back()"),
            ToHelper::Forward => s.wv.evaluate_script("history.forward()"),
            ToHelper::Reload => s.wv.reload(),
            ToHelper::Focus => {
                if let Some(w) = &s.window {
                    w.present();
                }
                Ok(())
            }
            ToHelper::Close => {
                glib::idle_add_local_once(|| quit());
                Ok(())
            }
            ToHelper::Resize { w, h, scale } => {
                if let Some(off) = &s.off {
                    let (w, h) = (w.clamp(1, 16384) as i32, h.clamp(1, 16384) as i32);
                    s.view.set_size_request(w, h);
                    off.resize(w, h);
                    s.view.set_zoom_level(if scale.is_finite() {
                        scale.clamp(0.25, 8.0).into()
                    } else {
                        1.0
                    });
                }
                Ok(())
            }
            ToHelper::FrameDone => {
                s.busy = false;
                s.flush();
                Ok(())
            }
            ToHelper::Repaint => {
                (s.busy, s.dirty, s.shm) = (false, true, None);
                s.flush();
                Ok(())
            }
            ToHelper::Move { x, y, mods } => {
                let st = state(mods) | s.buttons;
                s.event(gdk::EventType::MotionNotify, |e| {
                    (
                        e.motion.time,
                        e.motion.x,
                        e.motion.y,
                        e.motion.x_root,
                        e.motion.y_root,
                    ) = (now(), x.into(), y.into(), x.into(), y.into());
                    e.motion.state = st.bits();
                });
                Ok(())
            }
            ToHelper::Button {
                x,
                y,
                button,
                down,
                mods,
            } => {
                let mask = match button {
                    1 => gdk::ModifierType::BUTTON1_MASK,
                    2 => gdk::ModifierType::BUTTON2_MASK,
                    _ => gdk::ModifierType::BUTTON3_MASK,
                };
                let st = state(mods) | s.buttons;
                s.buttons.set(mask, down);
                let ty = if down {
                    gdk::EventType::ButtonPress
                } else {
                    gdk::EventType::ButtonRelease
                };
                s.event(ty, |e| {
                    (
                        e.button.time,
                        e.button.x,
                        e.button.y,
                        e.button.x_root,
                        e.button.y_root,
                    ) = (now(), x.into(), y.into(), x.into(), y.into());
                    e.button.state = st.bits();
                    e.button.button = button.clamp(1, 3);
                });
                Ok(())
            }
            ToHelper::Leave => {
                s.event(gdk::EventType::LeaveNotify, |e| {
                    e.crossing.time = now();
                    e.crossing.mode = gdk::ffi::GDK_CROSSING_NORMAL;
                    e.crossing.detail = gdk::ffi::GDK_NOTIFY_ANCESTOR;
                });
                Ok(())
            }
            ToHelper::Wheel { x, y, dx, dy, mods } => {
                s.event(gdk::EventType::Scroll, |e| {
                    (
                        e.scroll.time,
                        e.scroll.x,
                        e.scroll.y,
                        e.scroll.x_root,
                        e.scroll.y_root,
                    ) = (now(), x.into(), y.into(), x.into(), y.into());
                    e.scroll.state = state(mods).bits();
                    e.scroll.direction = gdk::ffi::GDK_SCROLL_SMOOTH;
                    (e.scroll.delta_x, e.scroll.delta_y) = (dx.into(), dy.into());
                });
                Ok(())
            }
            ToHelper::Key { key, down, mods } => {
                let key = if key == "Tab" && mods & SHIFT != 0 {
                    "ISO_Left_Tab"
                } else {
                    key.as_str()
                };
                if let Some(k) = keyval(key) {
                    s.key(k, down, mods);
                }
                Ok(())
            }
            ToHelper::Text { text } => {
                let mut cs = text.chars();
                match (cs.next(), cs.next()) {
                    (Some(c), None) if !c.is_control() => {
                        let k = *gdk::keys::Key::from_unicode(c);
                        s.key(k, true, 0);
                        s.key(k, false, 0);
                        Ok(())
                    }
                    _ => s.wv.evaluate_script(&format!(
                        "document.execCommand('insertText', false, {})",
                        protocol::encode(&text).trim_end()
                    )),
                }
            }
            ToHelper::FocusPage { focus } => {
                if focus {
                    s.view.grab_focus();
                }
                s.event(gdk::EventType::FocusChange, |e| {
                    e.focus_change.in_ = focus.into();
                });
                Ok(())
            }
            ToHelper::Copy { cut } => {
                let js = format!(
                    "(() => {{ const e = document.activeElement; const t = e && typeof e.selectionStart === 'number' && typeof e.value === 'string' \
                     ? e.value.substring(e.selectionStart, e.selectionEnd) : String(window.getSelection()); if ({cut}) document.execCommand('delete'); return t; }})()"
                );
                s.wv.evaluate_script_with_callback(&js, |r| {
                    if let Some(text) = protocol::decode::<String>(&r) {
                        out(FromHelper::Copied { text });
                    }
                })
            }
            ToHelper::MenuSelect { index } => {
                if let Some(menu) = s.menu.take() {
                    match index.filter(|i| *i < menu.n_items()) {
                        Some(i) => menu.activate_item(i),
                        None => menu.close(),
                    }
                }
                Ok(())
            }
        };
        if let Err(e) = r {
            out(FromHelper::Error {
                message: e.to_string(),
            });
        }
    }

    fn shm(w: i32, h: i32) -> Result<Shm, String> {
        use std::os::unix::fs::OpenOptionsExt;
        let path = protocol::shm_dir().join(format!("iron-sheets-web-{}.shm", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)
            .map_err(|e| e.to_string())?;
        file.set_len(w as u64 * h as u64 * 4)
            .map_err(|e| e.to_string())?;
        // SAFETY: the file is this process's own; the app only reads it between a frame and its `FrameDone`, and it is
        // resized only after this mapping is gone.
        let map = unsafe { memmap2::MmapMut::map_mut(&file) }.map_err(|e| e.to_string())?;
        Ok(Shm { path, map, w, h })
    }

    const BAND: usize = 16;

    pub(super) fn copy_changed(
        old: &mut [u8],
        new: &[u8],
        w: usize,
        h: usize,
        stride: usize,
    ) -> Vec<[u32; 4]> {
        let row = w * 4;
        let mut rects = Vec::new();
        for y0 in (0..h).step_by(BAND) {
            let (mut x0, mut x1) = (w, 0);
            for y in y0..(y0 + BAND).min(h) {
                let (o, n) = (
                    &mut old[y * row..(y + 1) * row],
                    &new[y * stride..y * stride + row],
                );
                if o != n {
                    let (op, np) = (o.as_chunks::<4>().0, n.as_chunks::<4>().0);
                    let first = op.iter().zip(np).position(|(a, b)| a != b).unwrap_or(0);
                    let last = op
                        .iter()
                        .zip(np)
                        .rposition(|(a, b)| a != b)
                        .unwrap_or(w - 1);
                    (x0, x1) = (x0.min(first), x1.max(last + 1));
                    o.copy_from_slice(n);
                }
            }
            if x0 < x1 {
                rects.push([
                    x0 as u32,
                    y0 as u32,
                    (x1 - x0) as u32,
                    ((y0 + BAND).min(h) - y0) as u32,
                ]);
            }
        }
        rects
    }

    fn state(mods: u32) -> gdk::ModifierType {
        let mut m = gdk::ModifierType::empty();
        m.set(gdk::ModifierType::SHIFT_MASK, mods & SHIFT != 0);
        m.set(gdk::ModifierType::CONTROL_MASK, mods & CTRL != 0);
        m.set(gdk::ModifierType::MOD1_MASK, mods & ALT != 0);
        m
    }

    fn now() -> u32 {
        (glib::monotonic_time() / 1000) as u32
    }

    fn keyval(name: &str) -> Option<u32> {
        let gdk_name = match name {
            "Enter" => "Return",
            "Backspace" => "BackSpace",
            "PageUp" => "Page_Up",
            "PageDown" => "Page_Down",
            "Space" => "space",
            "Minus" => "minus",
            "Plus" => "plus",
            "Equals" => "equal",
            "Comma" => "comma",
            "Period" => "period",
            "Slash" => "slash",
            "Backslash" => "backslash",
            "Semicolon" => "semicolon",
            "Colon" => "colon",
            "Quote" => "apostrophe",
            "Backtick" => "grave",
            "OpenBracket" => "bracketleft",
            "CloseBracket" => "bracketright",
            n => {
                let mut cs = n.chars();
                if let (Some(c), None) = (cs.next(), cs.next()) {
                    return Some(*gdk::keys::Key::from_unicode(c.to_ascii_lowercase()));
                }
                n
            }
        };
        let k = *gdk::keys::Key::from_name(gdk_name);
        (k != 0xffffff && k != 0).then_some(k)
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn only_changed_rows_are_copied_and_reported() {
            let (w, h, stride) = (3, 20, 16);
            let mut old = vec![0u8; w * h * 4];
            let mut new = vec![0u8; stride * h];
            assert!(
                super::copy_changed(&mut old, &new, w, h, stride).is_empty(),
                "nothing changed"
            );
            new[2 * stride + 4] = 7;
            new[17 * stride + 8] = 9;
            new[17 * stride + 12] = 5;
            assert_eq!(
                super::copy_changed(&mut old, &new, w, h, stride),
                vec![[1, 0, 1, 16], [2, 16, 1, 4]]
            );
            assert_eq!((old[2 * w * 4 + 4], old[17 * w * 4 + 8]), (7, 9), "copied");
            assert!(
                super::copy_changed(&mut old, &new, w, h, stride).is_empty(),
                "the copy is now the same"
            );
        }
    }
}

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod net;
mod overlay;
use eframe::egui::{self, Color32 as C, FontId, RichText, Vec2};
use net::*;
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver, Sender};

const MAX: usize = 300;

// Potong bentuk jendela menjadi persegi bulat (tidak bergantung pada transparansi).
#[cfg(windows)]
mod round {
    use std::ffi::c_void;
    #[link(name = "gdi32")] unsafe extern "system" { safe fn CreateRoundRectRgn(x1: i32, y1: i32, x2: i32, y2: i32, w: i32, h: i32) -> *mut c_void; }
    #[link(name = "user32")] unsafe extern "system" { fn SetWindowRgn(hwnd: *mut c_void, rgn: *mut c_void, redraw: i32) -> i32; }
    pub fn apply(hwnd: isize, w: i32, h: i32, r: i32) { unsafe { let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, r * 2, r * 2); SetWindowRgn(hwnd as *mut c_void, rgn, 1); } }
    pub fn clear(hwnd: isize) { unsafe { SetWindowRgn(hwnd as *mut c_void, std::ptr::null_mut(), 1); } }
}
const BG: C = C::from_rgb(14, 15, 19);
const PANEL: C = C::from_rgb(28, 29, 34);
const CARD: C = C::from_rgb(41, 42, 47);
const LINE: C = C::from_rgb(62, 63, 70);
const ORANGE: C = C::from_rgb(255, 167, 79);
const TT: C = C::from_rgb(37, 244, 238);
const YT: C = C::from_rgb(255, 40, 40);
const GREEN: C = C::from_rgb(34, 197, 94);

struct App {
    rt: tokio::runtime::Runtime,
    tx: Sender<Ev>,
    rx: Receiver<Ev>,
    tt_url: String, yt_url: String,
    tt_on: bool, yt_on: bool,
    tt_task: Option<tokio::task::JoinHandle<()>>, yt_task: Option<tokio::task::JoinHandle<()>>,
    tt_status: String, yt_status: String,
    opacity: f32, chat_size: f32, name_size: f32,
    join_q: VecDeque<Notice>, join_cur: Option<(Notice, std::time::Instant)>,
    foot_h: f32, ttwid: String,
    overlay_tx: tokio::sync::broadcast::Sender<String>, overlay_port: u16,
    ov_style: String, ov_photo: bool, ov_logo: bool, ov_notices: bool, ov_size: f32,
    hwnd: isize, last_rgn: (i32, i32, bool),
    show_images: bool, split: bool, last_forget: std::time::Instant,
    show_chat: bool, show_gift: bool, show_share: bool, show_follow: bool, show_join: bool,
    chat: VecDeque<Chat>, notices: VecDeque<Notice>, total: usize,
    stats: [(Option<u64>, Option<u64>); 2],
    hidden: [bool; 4], // 0 link, 1 statistik, 2 notifikasi
    pin: bool, settings: bool, max_flag: bool,
}

static OPACITY: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f800000);
fn fade(c: C) -> C { let o = f32::from_bits(OPACITY.load(std::sync::atomic::Ordering::Relaxed)); C::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (255.0 * o) as u8) }
// Muat font simbol/emoji bawaan Windows agar nama bersimbol tidak tampil sebagai kotak.
fn load_system_fonts(ctx: &egui::Context) {
    #[cfg(windows)]
    {
        let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into()) + "\\Fonts\\";
        let mut fonts = egui::FontDefinitions::default();
        for (name, file) in [("sistem_simbol", "seguisym.ttf"), ("sistem_emoji", "seguiemj.ttf")] {
            if let Ok(bytes) = std::fs::read(format!("{dir}{file}")) {
                fonts.font_data.insert(name.to_string(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
                for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] { if let Some(f) = fonts.families.get_mut(&fam) { f.push(name.to_string()); } }
            }
        }
        ctx.set_fonts(fonts);
    }
    #[cfg(not(windows))]
    { let _ = ctx; }
}
// Menangkap peringatan terakhir dari pustaka TikTok agar alasan gagal terhubung terlihat di layar.
static LAST_WARN: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
pub fn last_warn() -> String { LAST_WARN.lock().map(|g| g.clone()).unwrap_or_default() }
struct Capture;
impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Capture {
    fn on_event(&self, e: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        if *e.metadata().level() > tracing::Level::WARN || !e.metadata().target().starts_with("piratetok") { return; }
        struct V(String);
        impl tracing::field::Visit for V {
            fn record_debug(&mut self, f: &tracing::field::Field, v: &dyn std::fmt::Debug) {
                if !self.0.is_empty() { self.0.push_str(" | "); }
                if f.name() == "message" { self.0.push_str(&format!("{v:?}")); } else { self.0.push_str(&format!("{}={:?}", f.name(), v)); }
            }
        }
        let mut v = V(String::new());
        e.record(&mut v);
        if let Ok(mut g) = LAST_WARN.lock() { *g = v.0.replace('"', ""); }
    }
}
// Nama panjang: kecilkan huruf agar muat satu baris, lalu potong dengan "…" bila masih terlalu lebar.
fn fit_name(ui: &egui::Ui, text: &str, base: f32, max_w: f32) -> (String, f32) {
    let w = |t: &str, sz: f32| ui.fonts(|f| f.layout_no_wrap(t.to_string(), FontId::proportional(sz), C::WHITE).size().x);
    let mut size = base;
    let full = w(text, size);
    if full > max_w { size = (base * max_w / full).max(8.0); }
    if w(text, size) <= max_w { return (text.to_string(), size); }
    let mut chars: Vec<char> = text.chars().collect();
    while chars.len() > 1 && w(&(chars.iter().collect::<String>() + "…"), size) > max_w { chars.pop(); }
    (chars.iter().collect::<String>() + "…", size)
}
fn badge_text(b: &Badge) -> String { match b { Badge::Fan(n) => n.clone(), Badge::Mod => "MOD".into(), Badge::Level(l) => l.to_string(), Badge::Member => "MEMBER".into() } }
static TTWID_MANUAL: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
pub fn manual_ttwid() -> String { TTWID_MANUAL.lock().map(|g| g.clone()).unwrap_or_default() }
fn take_jump(ctx: &egui::Context, id: &str) -> bool {
    let k = egui::Id::new((id, "jump"));
    let v = ctx.data(|d| d.get_temp::<bool>(k)).unwrap_or(false);
    if v { ctx.data_mut(|d| d.insert_temp(k, false)); }
    v
}
// Tombol panah bawah: muncul hanya saat daftar tidak berada di paling bawah.
fn jump_button(ui: &mut egui::Ui, out: &egui::scroll_area::ScrollAreaOutput<()>, id: &str) {
    if out.state.offset.y + out.inner_rect.height() >= out.content_size.y - 14.0 { return; }
    let ctx = ui.ctx().clone();
    egui::Area::new(egui::Id::new((id, "jb"))).order(egui::Order::Foreground).fixed_pos(out.inner_rect.right_bottom() - Vec2::new(42.0, 42.0)).show(&ctx, |ui| {
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(30.0), egui::Sense::click());
        let resp = resp.on_hover_text("Ke yang terbaru").on_hover_cursor(egui::CursorIcon::PointingHand);
        ui.painter().circle(r.center(), 15.0, if resp.hovered() { ORANGE } else { C::from_rgb(41, 42, 47) }, egui::Stroke::new(1.5_f32, ORANGE));
        let (c, st) = (r.center(), egui::Stroke::new(2.2, if resp.hovered() { C::BLACK } else { ORANGE }));
        ui.painter().line_segment([c + Vec2::new(0.0, -6.0), c + Vec2::new(0.0, 5.0)], st);
        ui.painter().line_segment([c + Vec2::new(-5.5, 0.0), c + Vec2::new(0.0, 5.5)], st);
        ui.painter().line_segment([c + Vec2::new(5.5, 0.0), c + Vec2::new(0.0, 5.5)], st);
        if resp.clicked() { ctx.data_mut(|d| d.insert_temp(egui::Id::new((id, "jump")), true)); ctx.request_repaint(); }
    });
}
fn prefs_path() -> std::path::PathBuf { std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("pengaturan.json"))).unwrap_or_else(|| "pengaturan.json".into()) }

impl App {
    fn new() -> Self {
        let (tx, raw_rx) = channel::<Ev>();
        let (ui_tx, rx) = channel::<Ev>();
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let (overlay_tx, _) = tokio::sync::broadcast::channel::<String>(256);
        let overlay_port = overlay::start(&rt, overlay_tx.clone());
        { let otx = overlay_tx.clone();
          std::thread::spawn(move || {
              while let Ok(ev) = raw_rx.recv() {
                  match &ev { Ev::Chat(c) => App::overlay_chat(&otx, c), Ev::Notice(n) => App::overlay_notice(&otx, n), _ => {} }
                  if ui_tx.send(ev).is_err() { break; }
              }
          }); }
        if std::env::var("LIVECHAT_DEMO").as_deref() == Ok("loop") {
            let t = tx.clone();
            rt.spawn(async move { let mut i = 0u32; loop {
                tokio::time::sleep(std::time::Duration::from_millis(900)).await;
                let _ = t.send(Ev::Chat(Chat { plat: if i % 2 == 0 { Plat::TikTok } else { Plat::YouTube }, name: format!("penonton{}", i % 5), avatar: String::new(), badges: if i % 3 == 0 { vec![Badge::Mod] } else { vec![] }, parts: vec![Part::Text(format!("pesan demo nomor {i}, halo semuanya!"))] }));
                if i % 4 == 3 { let _ = t.send(Ev::Notice(Notice { name: "fan".into(), avatar: String::new(), img: String::new(), kind: NoticeKind::Gift("Rose".into(), 3) })); }
                i += 1;
            } });
        }
        if std::env::var("LIVECHAT_DEMO").as_deref() == Ok("many") {
            for i in 0..80 {
                let p = if i % 2 == 0 { Plat::TikTok } else { Plat::YouTube };
                let _ = tx.send(Ev::Chat(Chat { plat: p, name: format!("user{i}"), avatar: String::new(), badges: vec![], parts: vec![Part::Text(format!("pesan nomor {i}"))] }));
                let _ = tx.send(Ev::Notice(Notice { name: format!("fan{i}"), avatar: String::new(), img: String::new(), kind: NoticeKind::Follow }));
            }
        }
        if std::env::var("LIVECHAT_DEMO").is_ok() {
            let t = tx.clone();
            let c = |p: Plat, n: &str, b: Vec<Badge>, m: &str| Ev::Chat(Chat { plat: p, name: n.into(), avatar: String::new(), badges: b, parts: vec![Part::Text(m.into())] });
            let _ = t.send(c(Plat::YouTube, "SetiawanKusuma-y3hNamaSangatPanjangSekali", vec![Badge::Member], "nama panjang harus mengecil"));
            let _ = t.send(c(Plat::TikTok, "mario.rosales", vec![Badge::Fan("OPG".into()), Badge::Level(23)], "kanang pink akoa ya"));
            let _ = t.send(c(Plat::YouTube, "alifsayang", vec![Badge::Member], "nah bener tuh @hermesgirl, teks panjang supaya membungkus ke baris berikutnya dengan rapi"));
            let _ = t.send(c(Plat::TikTok, "abcdefu905", vec![Badge::Mod, Badge::Fan("DON".into())], "kagak, itu karena dari pikiran mu aja buk"));
            let _ = t.send(Ev::Notice(Notice { name: "harimau112".into(), avatar: String::new(), img: String::new(), kind: NoticeKind::Gift("Happy Twinkle".into(), 3) }));
            let _ = t.send(Ev::Notice(Notice { name: "kingkong26".into(), avatar: String::new(), img: String::new(), kind: NoticeKind::Follow }));
            let _ = t.send(Ev::Notice(Notice { name: "dewi".into(), avatar: String::new(), img: String::new(), kind: NoticeKind::Share }));
            for nm in ["budi99", "Sri Rusmiyati", "Victory"] { let _ = t.send(Ev::Notice(Notice { name: nm.into(), avatar: String::new(), img: String::new(), kind: NoticeKind::Join })); }
            let _ = t.send(Ev::Stats { plat: Plat::TikTok, viewers: Some(1339), likes: Some(41500) });
            let _ = t.send(Ev::Stats { plat: Plat::YouTube, viewers: Some(107145), likes: Some(96) });
        }
        Self { rt, tx, rx, tt_url: String::new(), yt_url: String::new(), tt_on: false, yt_on: false, tt_task: None, yt_task: None,
            tt_status: String::new(), yt_status: String::new(), opacity: 1.0, chat_size: 14.0, name_size: 13.0, join_q: VecDeque::new(), join_cur: None, foot_h: 44.0, ttwid: String::new(), overlay_tx, overlay_port, ov_style: "bersih".into(), ov_photo: true, ov_logo: true, ov_notices: true, ov_size: 22.0, hwnd: 0, last_rgn: (0, 0, false), show_images: true, split: false, last_forget: std::time::Instant::now(), show_chat: true, show_gift: true, show_share: true, show_follow: true, show_join: true, chat: VecDeque::new(), notices: VecDeque::new(), total: 0, stats: [(None, None); 2], hidden: [false; 4], pin: false, settings: false, max_flag: false }.with_prefs()
    }
    fn with_prefs(mut self) -> Self {
        if let Ok(t) = std::fs::read_to_string(prefs_path()) { if let Ok(v) = serde_json::from_str::<serde_json::Value>(&t) {
            let f = |k: &str, d: f32| v.get(k).and_then(|x| x.as_f64()).map(|x| x as f32).unwrap_or(d);
            let b = |k: &str, d: bool| v.get(k).and_then(|x| x.as_bool()).unwrap_or(d);
            self.opacity = f("opacity", 1.0).clamp(0.3, 1.0); self.chat_size = f("chat_size", 14.0).clamp(9.0, 28.0); self.name_size = f("name_size", 13.0).clamp(8.0, 22.0);
            self.ttwid = v.get("ttwid").and_then(|x| x.as_str()).unwrap_or("").to_string(); if let Ok(mut g) = TTWID_MANUAL.lock() { *g = self.ttwid.clone(); }
            self.ov_style = v.get("ov_style").and_then(|x| x.as_str()).unwrap_or("bersih").to_string(); self.ov_photo = b("ov_photo", true); self.ov_logo = b("ov_logo", true); self.ov_notices = b("ov_notices", true); self.ov_size = f("ov_size", 22.0).clamp(12.0, 48.0);
            self.show_images = b("show_images", true); self.split = b("split", false); self.show_chat = b("show_chat", true); self.show_gift = b("show_gift", true); self.show_share = b("show_share", true); self.show_follow = b("show_follow", true); self.show_join = b("show_join", true);
            for i in 0..3 { self.hidden[i] = b(&format!("hide{i}"), false); }
        } }
        OPACITY.store(self.opacity.to_bits(), std::sync::atomic::Ordering::Relaxed);
        self
    }
    fn save_prefs(&self) {
        let v = serde_json::json!({"opacity": self.opacity, "chat_size": self.chat_size, "name_size": self.name_size, "ttwid": self.ttwid, "ov_style": self.ov_style, "ov_photo": self.ov_photo, "ov_logo": self.ov_logo, "ov_notices": self.ov_notices, "ov_size": self.ov_size, "show_images": self.show_images, "split": self.split, "show_chat": self.show_chat, "show_gift": self.show_gift, "show_share": self.show_share, "show_follow": self.show_follow, "show_join": self.show_join, "hide0": self.hidden[0], "hide1": self.hidden[1], "hide2": self.hidden[2]});
        let _ = std::fs::write(prefs_path(), v.to_string());
    }
    fn overlay_url(&self, demo: bool) -> String {
        format!("http://127.0.0.1:{}/overlay?style={}&photo={}&logo={}&notices={}&size={:.0}{}", self.overlay_port, self.ov_style, self.ov_photo as u8, self.ov_logo as u8, self.ov_notices as u8, self.ov_size, if demo { "&demo=1" } else { "" })
    }
    fn overlay_chat(tx: &tokio::sync::broadcast::Sender<String>, c: &Chat) {
        let badges: Vec<_> = c.badges.iter().map(|b| match b {
            Badge::Mod => serde_json::json!({"t": "mod", "l": "MOD"}), Badge::Member => serde_json::json!({"t": "member", "l": "MEMBER"}),
            Badge::Fan(n) => serde_json::json!({"t": "fan", "l": n}), Badge::Level(l) => serde_json::json!({"t": "lvl", "l": l.to_string()}) }).collect();
        let parts: Vec<_> = c.parts.iter().map(|p| match p { Part::Text(t) => serde_json::json!({"t": "text", "v": t}), Part::Img(u) => serde_json::json!({"t": "img", "v": u}) }).collect();
        let v = serde_json::json!({"kind": "chat", "plat": if c.plat == Plat::TikTok { "tiktok" } else { "youtube" }, "name": c.name, "avatar": c.avatar, "badges": badges, "parts": parts});
        let _ = tx.send(v.to_string());
    }
    fn overlay_notice(tx: &tokio::sync::broadcast::Sender<String>, n: &Notice) {
        let text = match &n.kind { NoticeKind::Gift(g, c) => format!("mengirim {g} x{c}"), NoticeKind::Follow => "follower baru".to_string(), NoticeKind::Share => "membagikan live".to_string(), NoticeKind::Join => "bergabung".to_string() };
        let v = serde_json::json!({"kind": "notice", "plat": "tiktok", "name": n.name, "avatar": n.avatar, "badges": [], "text": text});
        let _ = tx.send(v.to_string());
    }
    fn drain(&mut self) {
        while let Ok(e) = self.rx.try_recv() {
            match e {
                Ev::Chat(c) => { self.total += 1; self.chat.push_back(c); if self.chat.len() > MAX { self.chat.pop_front(); } }
                Ev::Notice(n) => {
                    if matches!(n.kind, NoticeKind::Join) {
                        if self.show_join { self.join_q.push_back(n); while self.join_q.len() > 6 { self.join_q.pop_front(); } }
                    } else { self.notices.push_back(n); if self.notices.len() > MAX { self.notices.pop_front(); } }
                }
                Ev::Stats { plat, viewers, likes } => {
                    let s = &mut self.stats[(plat == Plat::TikTok) as usize];
                    if viewers.is_some() { s.0 = viewers; } if likes.is_some() { s.1 = likes; }
                }
                Ev::Status(p, on, msg) => { if p == Plat::TikTok { self.tt_on = on; self.tt_status = msg } else { self.yt_on = on; self.yt_status = msg } }
            }
        }
    }
    fn toggle(&mut self, tiktok: bool) {
        let (on, task, url) = if tiktok { (&mut self.tt_on, &mut self.tt_task, self.tt_url.clone()) } else { (&mut self.yt_on, &mut self.yt_task, self.yt_url.clone()) };
        if let Some(t) = task.take() { t.abort(); }
        if *on || task.is_none() && false { *on = false; self.stats[tiktok as usize] = (None, None); if tiktok { self.tt_status.clear() } else { self.yt_status.clear() } return; }
        if url.trim().is_empty() { let m = "Isi link live terlebih dahulu.".to_string(); if tiktok { self.tt_status = m } else { self.yt_status = m } return; }
        if tiktok { self.tt_status = "Menghubungkan…".into() } else { self.yt_status = "Menghubungkan…".into() }
        let tx = self.tx.clone();
        *task = Some(if tiktok { self.rt.spawn(run_tiktok(url, tx)) } else { self.rt.spawn(run_youtube(url, tx)) });
    }
}

fn likes(n: Option<u64>) -> String {
    match n { Some(n) if n >= 10_000 => format!("{:.1}K", n as f64 / 1000.0).replace('.', ","), other => num(other) }
}
fn num(n: Option<u64>) -> String {
    match n { None => "—".into(), Some(n) => {
        let s = n.to_string(); let mut o = String::new();
        for (i, ch) in s.chars().enumerate() { if i > 0 && (s.len() - i) % 3 == 0 { o.push('.'); } o.push(ch); } o } }
}
fn panel(fill: C) -> egui::Frame { egui::Frame::new().fill(fill).stroke(egui::Stroke::new(1.0, LINE)).corner_radius(14).inner_margin(10) }
fn chip(ui: &mut egui::Ui, text: String, bg: C, fg: C) { ui.label(RichText::new(text).size(10.0).strong().color(fg).background_color(bg)); }
fn eye(ui: &mut egui::Ui, on: bool) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(24.0, 16.0), egui::Sense::hover());
    let col = if on { ORANGE } else { C::GRAY };
    let p = ui.painter();
    p.add(egui::Shape::ellipse_filled(r.center(), Vec2::new(11.0, 6.5), col));
    p.circle_filled(r.center(), 3.6, PANEL);
    if on { p.circle_filled(r.center(), 2.0, col); } else { p.line_segment([r.left_bottom(), r.right_top()], egui::Stroke::new(2.4, col)); }
}

impl eframe::App for App {
    fn clear_color(&self, _v: &egui::Visuals) -> [f32; 4] { [0.0; 4] }
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        self.drain();
        if self.join_cur.as_ref().map_or(false, |(_, t)| t.elapsed() > std::time::Duration::from_millis(2800)) { self.join_cur = None; }
        if self.join_cur.is_none() { if let Some(n) = self.join_q.pop_front() { self.join_cur = Some((n, std::time::Instant::now())); } }
        if self.join_cur.is_some() || !self.join_q.is_empty() { ctx.request_repaint_after(std::time::Duration::from_millis(250)); }
        #[cfg(windows)]
        if self.hwnd != 0 {
            let ppp = ctx.pixels_per_point();
            if let Some(r) = ctx.input(|i| i.viewport().outer_rect.or(i.viewport().inner_rect)) {
                let cur = ((r.width() * ppp).round() as i32, (r.height() * ppp).round() as i32, self.max_flag);
                if cur != self.last_rgn && cur.0 > 50 {
                    self.last_rgn = cur;
                    if cur.2 { round::clear(self.hwnd) } else { round::apply(self.hwnd, cur.0, cur.1, (18.0 * ppp).round() as i32) }
                }
            }
        }
        if self.last_forget.elapsed() > std::time::Duration::from_secs(300) { ctx.forget_all_images(); self.last_forget = std::time::Instant::now(); }
        if self.tt_on || self.yt_on || self.tt_task.is_some() || self.yt_task.is_some() { ctx.request_repaint_after(std::time::Duration::from_millis(250)); }
        if ctx.input(|i| i.viewport().maximized) == Some(true) { self.max_flag = true; }
        let max = self.max_flag;
        let mut toggle_max = false;
        let frame = egui::Frame::new().fill(fade(BG)).stroke(egui::Stroke::new(if max { 0.0 } else { 1.0 }, LINE)).corner_radius(if max { 0 } else { 18 }).inner_margin(10);
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            // Bilah judul: area geser didaftarkan lebih dulu agar tombol di atasnya tetap bisa diklik
            let bar_rect = egui::Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), 26.0));
            let drag = ui.interact(bar_rect, ui.id().with("drag"), egui::Sense::click_and_drag());
            if drag.drag_started() { ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag); }
            if drag.double_clicked() { toggle_max = true; }
            ui.horizontal(|ui| {
                ui.set_height(26.0);
                ui.label(RichText::new("LIVE CHAT").font(FontId::proportional(15.0)).strong().italics().color(C::WHITE));
                ui.label(RichText::new("by HI OPANG").size(14.0).strong().italics().color(C::LIGHT_GRAY));
                if ui.selectable_label(self.pin, RichText::new("📌").color(if self.pin { ORANGE } else { C::GRAY })).on_hover_text("Selalu di atas").clicked() {
                    self.pin = !self.pin;
                    ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.pin { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
                }
                if ui.button("⚙").on_hover_text("Pengaturan").clicked() { self.settings = !self.settings; }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for (i, col) in [C::from_rgb(255, 95, 86), C::from_rgb(255, 189, 46), C::from_rgb(39, 201, 63)].into_iter().enumerate() {
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::click());
                        ui.painter().circle_filled(r.center(), 6.5, col);
                        if resp.clicked() { match i { 0 => ctx.send_viewport_cmd(egui::ViewportCommand::Close), 1 => toggle_max = true, _ => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)) } }
                    }
                });
            });
            ui.add_space(5.0);

            let wide = ui.available_width() >= 900.0;
            let h = (ui.available_height() - self.foot_h - 8.0).max(100.0);
            let rw = if wide && !self.hidden[2] { (ui.available_width() * 0.30).max(320.0) } else { 0.0 };
            let lw = ui.available_width() - rw - if rw > 0.0 { 8.0 } else { 0.0 };
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(Vec2::new(lw, h), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(lw);
                    if !self.hidden[0] { self.links(ui); ui.add_space(5.0); }
                    if !self.hidden[1] { self.statistic(ui); ui.add_space(5.0); }
                    if !wide && !self.hidden[2] { self.notices_ui(ui, 150.0); ui.add_space(5.0); }
                    self.chat_ui(ui);
                });
                if rw > 0.0 { ui.allocate_ui_with_layout(Vec2::new(rw, h), egui::Layout::top_down(egui::Align::Min), |ui| { ui.set_width(rw); self.notices_ui(ui, ui.available_height()); }); }
            });
            ui.add_space(5.0);
            self.foot_h = self.footer(ui);
        });

        if toggle_max { self.max_flag = !self.max_flag; ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(self.max_flag)); }
        if self.settings {
            let mut open = true; let mut changed = false;
            let max_h = (ctx.screen_rect().height() - 90.0).max(200.0);
            egui::Window::new("Pengaturan").open(&mut open).collapsible(false).resizable(false).default_width(300.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| { egui::ScrollArea::vertical().max_height(max_h).show(ui, |ui| {
                ui.label(RichText::new("TAMPILAN APLIKASI").small().color(C::GRAY));
                changed |= ui.add(egui::Slider::new(&mut self.opacity, 0.3..=1.0).text("Opasitas").custom_formatter(|v, _| format!("{:.0}%", v * 100.0))).changed();
                changed |= ui.add(egui::Slider::new(&mut self.chat_size, 9.0..=28.0).text("Ukuran tulisan chat").suffix(" px")).changed();
                changed |= ui.add(egui::Slider::new(&mut self.name_size, 8.0..=22.0).text("Ukuran username").suffix(" px")).changed();
                if ui.checkbox(&mut self.pin, "Selalu di atas").changed() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if self.pin { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal }));
                }
                changed |= ui.checkbox(&mut self.show_images, "Tampilkan foto profil & gambar").changed();
                ui.separator();
                ui.label(RichText::new("FILTER TAMPILAN").small().color(C::GRAY));
                ui.horizontal_wrapped(|ui| {
                    changed |= ui.checkbox(&mut self.show_chat, "Komentar").changed();
                    changed |= ui.checkbox(&mut self.show_gift, "Gift").changed();
                    changed |= ui.checkbox(&mut self.show_share, "Share").changed();
                    changed |= ui.checkbox(&mut self.show_follow, "Follower baru").changed();
                    changed |= ui.checkbox(&mut self.show_join, "Join Live").changed();
                });
                ui.separator();
                ui.label(RichText::new("TAMPILAN BLOK").small().color(C::GRAY));
                for (i, name) in ["Link TikTok & YouTube", "Statistic", "Notifikasi Gift, Share & Follow"].iter().enumerate() {
                    ui.horizontal(|ui| { eye(ui, !self.hidden[i]); if ui.selectable_label(false, *name).clicked() { self.hidden[i] = !self.hidden[i]; changed = true; } });
                }
                ui.label(RichText::new("Chat otomatis mengisi ruang yang kosong.").small().color(C::GRAY));
                ui.separator();
                ui.label(RichText::new("OVERLAY OBS (BROWSER SOURCE)").small().color(C::GRAY));
                if self.overlay_port == 0 {
                    ui.label(RichText::new("Server overlay gagal dijalankan (port terpakai).").small().color(YT));
                } else {
                    let url = self.overlay_url(false);
                    ui.horizontal(|ui| {
                        let mut shown = url.clone();
                        ui.add(egui::TextEdit::singleline(&mut shown).desired_width(190.0).interactive(false));
                        if ui.button("Salin").clicked() { ui.ctx().copy_text(url.clone()); }
                        if ui.button("Pratinjau").clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(self.overlay_url(true))); }
                    });
                    ui.label(RichText::new("Di OBS: Sources +, Browser, tempel link ini. Lebar 500, tinggi 800.").small().color(C::GRAY));
                    ui.horizontal_wrapped(|ui| {
                        for (id, name) in [("bersih", "Bersih"), ("gelembung", "Gelembung"), ("bubble", "Bubble"), ("cozy", "Cozy"), ("pixel", "Pixel")] {
                            if ui.selectable_value(&mut self.ov_style, id.to_string(), name).changed() { changed = true; }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        changed |= ui.checkbox(&mut self.ov_photo, "Foto profil").changed();
                        changed |= ui.checkbox(&mut self.ov_logo, "Logo platform").changed();
                        changed |= ui.checkbox(&mut self.ov_notices, "Gift/follow di overlay").changed();
                    });
                    changed |= ui.add(egui::Slider::new(&mut self.ov_size, 12.0..=48.0).text("Ukuran huruf overlay").suffix(" px")).changed();
                }
                ui.separator();
                ui.label(RichText::new("TIKTOK (OPSIONAL)").small().color(C::GRAY));
                ui.label(RichText::new("Kalau TikTok terus gagal terhubung, tempel nilai cookie ttwid dari peramban:").small().color(C::GRAY));
                if ui.add(egui::TextEdit::singleline(&mut self.ttwid).hint_text("nilai ttwid…").desired_width(280.0)).changed() {
                    if let Ok(mut g) = TTWID_MANUAL.lock() { *g = self.ttwid.trim().to_string(); }
                    changed = true;
                }
                ui.label(RichText::new("Cara: buka tiktok.com di Chrome, tekan F12, tab Application > Cookies > ttwid > salin Value.").small().color(C::GRAY));
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("UKURAN JENDELA").small().color(C::GRAY));
                    for (name, w, h) in [("Kecil", 420.0, 760.0), ("Sedang", 760.0, 700.0), ("Besar", 1100.0, 680.0)] {
                        if ui.button(name).clicked() { self.max_flag = false; ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false)); ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(w, h))); }
                    }
                });
                ui.separator();
                if ui.button("Hapus semua chat & notifikasi").clicked() { self.chat.clear(); self.notices.clear(); self.total = 0; }
                ui.label(RichText::new("Log koneksi: livechat-log.txt di folder aplikasi.").small().color(C::GRAY));
            }); });
            if changed { OPACITY.store(self.opacity.to_bits(), std::sync::atomic::Ordering::Relaxed); self.save_prefs(); }
            self.settings = open;
        }
        // Pegangan ubah ukuran jendela (tanpa bingkai bawaan Windows)
        if !max {
            use egui::ResizeDirection as D;
            let r = ctx.screen_rect(); let m = 6.0;
            if let Some(p) = ctx.input(|i| i.pointer.hover_pos()) {
                let (l, rt, t, b) = (p.x < r.left() + m, p.x > r.right() - m, p.y < r.top() + m, p.y > r.bottom() - m);
                let dir = match (l, rt, t, b) { (true, _, true, _) => Some(D::NorthWest), (_, true, true, _) => Some(D::NorthEast), (true, _, _, true) => Some(D::SouthWest), (_, true, _, true) => Some(D::SouthEast),
                    (true, ..) => Some(D::West), (_, true, ..) => Some(D::East), (_, _, true, _) => Some(D::North), (_, _, _, true) => Some(D::South), _ => None };
                if let Some(d) = dir {
                    ctx.set_cursor_icon(match d { D::North | D::South => egui::CursorIcon::ResizeVertical, D::East | D::West => egui::CursorIcon::ResizeHorizontal, D::NorthWest | D::SouthEast => egui::CursorIcon::ResizeNwSe, _ => egui::CursorIcon::ResizeNeSw });
                    if ctx.input(|i| i.pointer.primary_pressed()) { ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(d)); }
                }
            }
        }
    }
}

impl App {
    fn links(&mut self, ui: &mut egui::Ui) {
        panel(fade(PANEL)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Lebar label dan tombol dibuat tetap supaya kedua baris sejajar dan kolom isian pas selebar blok.
            let m = |t: &str, sz: f32| ui.fonts(|f| f.layout_no_wrap(t.to_string(), FontId::proportional(sz), C::WHITE).size().x);
            let lw = m("YouTube", 14.0).ceil() + 2.0;
            let bw = (m("DISCONNECT", 11.0) + 24.0).ceil();
            let sp = ui.spacing().item_spacing.x;
            for tiktok in [true, false] {
                let st = if tiktok { self.tt_status.clone() } else { self.yt_status.clone() };
                ui.horizontal(|ui| {
                    ui.add_sized([lw, 24.0], egui::Label::new(RichText::new(if tiktok { "TikTok" } else { "YouTube" }).strong().color(if tiktok { TT } else { YT })));
                    let on = if tiktok { self.tt_on } else { self.yt_on };
                    let w = (ui.available_width() - bw - sp).max(40.0);
                    let url = if tiktok { &mut self.tt_url } else { &mut self.yt_url };
                    ui.add_enabled_ui(!on, |ui| { ui.add_sized([w, 24.0], egui::TextEdit::singleline(url).desired_width(w).hint_text(if tiktok { "Masukkan link TikTok Anda di sini" } else { "Masukkan link YouTube Anda di sini" })); });
                    let b = egui::Button::new(RichText::new(if on { "DISCONNECT" } else { "CONNECT" }).strong().size(11.0).color(if on { C::BLACK } else { C::WHITE })).fill(if on { GREEN } else { CARD });
                    if ui.add_sized([bw, 24.0], b).clicked() { self.toggle(tiktok); }
                });
                if !st.is_empty() { ui.label(RichText::new(st).small().color(C::LIGHT_GRAY)); }
            }
        });
    }
    fn statistic(&mut self, ui: &mut egui::Ui) {
        panel(fade(PANEL)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| { ui.label(RichText::new("Statistic").size(15.0).strong().italics().color(C::WHITE)); ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(RichText::new("REALTIME").small().italics().color(C::GRAY)); }); });
            ui.columns(2, |cols| for (i, col) in cols.iter_mut().enumerate() {
                let (stripe, (v, l)) = (if i == 1 { C::from_rgb(0, 162, 235) } else { C::from_rgb(255, 20, 20) }, self.stats[i]);
                let (vt, lt) = (num(v), likes(l));
                let colw = col.available_width() - 12.0;
                let (wv, wl, wh) = col.fonts(|f| { let m = |t: &str| f.layout_no_wrap(t.to_string(), FontId::proportional(14.0), C::WHITE).size().x; (m(&vt), m(&lt), m("♥")) });
                let fixed = 22.0 + 12.0 + 20.0;
                let fs = if fixed + wv + wl + wh > colw { (14.0 * (colw - fixed).max(20.0) / (wv + wl + wh)).clamp(9.0, 14.0) } else { 14.0 };
                let font = FontId::proportional(fs);
                let content = fixed + (wv + wl + wh) * fs / 14.0;
                let resp = egui::Frame::new().fill(fade(CARD)).corner_radius(10).inner_margin(egui::Margin { left: 6, right: 6, top: 9, bottom: 6 }).show(col, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.add_space(((ui.available_width() - content) / 2.0).max(0.0));
                        let (r, _) = ui.allocate_exact_size(Vec2::new(22.0, 16.0), egui::Sense::hover());
                        ui.painter().add(egui::Shape::ellipse_filled(r.center(), Vec2::new(10.0, 6.0), ORANGE));
                        ui.painter().circle_filled(r.center(), 3.4, fade(CARD));
                        ui.painter().circle_filled(r.center(), 1.8, ORANGE);
                        ui.label(RichText::new(vt).font(font.clone()).strong().color(C::WHITE));
                        ui.add_space(12.0);
                        ui.label(RichText::new("♥").size(fs).color(ORANGE));
                        ui.label(RichText::new(lt).font(font.clone()).strong().color(C::WHITE));
                    });
                });
                let r = resp.response.rect;
                col.painter().rect_filled(egui::Rect::from_min_size(r.min, Vec2::new(r.width(), 4.0)), egui::CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 }, stripe);
            });
        });
    }
    fn footer(&self, ui: &mut egui::Ui) -> f32 {
        panel(fade(PANEL)).inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| { ui.spacing_mut().item_spacing.y = 0.0;
                    ui.label(RichText::new("KOMUNITAS & SOSMED").size(9.0).color(C::GRAY));
                    ui.label(RichText::new("HI OPANG").strong().color(C::WHITE)); });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let icons: [(&str, &str, egui::ImageSource<'static>); 4] = [
                        ("Instagram", "https://www.instagram.com/opaa.ng/", egui::include_image!("../icons/instagram.svg")),
                        ("TikTok", "https://www.tiktok.com/@hi.opang", egui::include_image!("../icons/tiktok.svg")),
                        ("YouTube", "https://www.youtube.com/@hiopangg", egui::include_image!("../icons/youtube.svg")),
                        ("Discord", "https://discord.com/invite/Y9pf7gtmqg", egui::include_image!("../icons/discord.svg")),
                    ];
                    for (name, url, src) in icons {
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(30.0), egui::Sense::click());
                        let resp = resp.on_hover_text(name).on_hover_cursor(egui::CursorIcon::PointingHand);
                        ui.painter().circle(r.center(), 15.0, if resp.hovered() { fade(LINE) } else { fade(CARD) }, egui::Stroke::new(1.0, LINE));
                        egui::Image::new(src).fit_to_exact_size(Vec2::splat(16.0)).paint_at(ui, egui::Rect::from_center_size(r.center(), Vec2::splat(16.0)));
                        if resp.clicked() { ui.ctx().open_url(egui::OpenUrl::new_tab(url)); }
                    }
                });
            });
        }).response.rect.height()
    }
    fn avatar(&self, ui: &mut egui::Ui, url: &str, size: f32) {
        if !self.show_images || url.is_empty() { return; }
        ui.add(egui::Image::new(url.to_string()).fit_to_exact_size(Vec2::splat(size)).corner_radius(size / 2.0).show_loading_spinner(false));
    }
    fn notices_ui(&mut self, ui: &mut egui::Ui, h: f32) {
        panel(fade(PANEL)).show(ui, |ui| {
            ui.set_width(ui.available_width()); ui.set_height((h.max(80.0) - 22.0).max(40.0));
            ui.horizontal(|ui| { ui.label(RichText::new("NOTIFIKASI GIFT, SHARE & FOLLOW").strong().size(12.0).color(C::WHITE));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(RichText::new(format!("{} NOTIFIKASI", self.notices.len())).small().color(C::GRAY)); }); });
            let jump = take_jump(ui.ctx(), "n");
            let out = egui::ScrollArea::vertical().id_salt("n").stick_to_bottom(true).auto_shrink(false).show(ui, |ui| {
                if self.notices.is_empty() { ui.label(RichText::new("Menunggu notifikasi LIVE").italics().color(C::GRAY)); }
                for n in self.notices.iter().filter(|n| match n.kind { NoticeKind::Gift(..) => self.show_gift, NoticeKind::Follow => self.show_follow, NoticeKind::Share => self.show_share, NoticeKind::Join => self.show_join }) {
                    egui::Frame::new().fill(fade(CARD)).corner_radius(8).inner_margin(5).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            self.avatar(ui, &n.avatar, 24.0);
                            ui.horizontal_wrapped(|ui| {
                                let (t, sz) = fit_name(ui, &format!("@{}", n.name), self.name_size, (ui.available_width() * 0.55).max(60.0));
                                ui.label(RichText::new(t).size(sz).strong().color(C::WHITE));
                                match &n.kind {
                                    NoticeKind::Gift(g, c) => {
                                        if self.show_images && !n.img.is_empty() { ui.add(egui::Image::new(n.img.clone()).fit_to_exact_size(Vec2::splat(24.0)).show_loading_spinner(false)); }
                                        ui.label(RichText::new(format!("Memberi {g}  {c}x")).color(ORANGE))
                                    }
                                    NoticeKind::Follow => ui.label(RichText::new("FOLLOWER BARU").color(TT)),
                                    NoticeKind::Join => ui.label(RichText::new("JOIN LIVE").color(C::from_rgb(130, 225, 170))),
                                    NoticeKind::Share => ui.label(RichText::new("SHARE LIVE").color(TT)),
                                };
                            });
                        });
                    });
                    ui.add_space(2.0);
                }
                if jump { ui.scroll_to_cursor(Some(egui::Align::BOTTOM)); }
            });
            jump_button(ui, &out, "n");
        });
    }
    fn chat_list(&self, ui: &mut egui::Ui, only: Option<Plat>, id: &str) {
        let jump = take_jump(ui.ctx(), id);
        let out = egui::ScrollArea::vertical().id_salt(id).stick_to_bottom(true).auto_shrink(false).show(ui, |ui| {
            let mut any = false;
            for m in self.chat.iter().filter(|m| self.show_chat && only.as_ref().map_or(true, |p| *p == m.plat)) {
                any = true;
                egui::Frame::new().fill(fade(CARD)).corner_radius(10).inner_margin(6).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        self.avatar(ui, &m.avatar, 30.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                if only.is_none() { let (r, _) = ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover()); ui.painter().circle_filled(r.center(), 4.0, if m.plat == Plat::TikTok { TT } else { YT }); }
                                let bw: f32 = m.badges.iter().map(|b| ui.fonts(|f| f.layout_no_wrap(badge_text(b), FontId::proportional(10.0), C::WHITE).size().x) + 8.0).sum();
                                let dot = if only.is_none() { 18.0 } else { 0.0 };
                                let (t, sz) = fit_name(ui, &format!("@{}", m.name), self.name_size, (ui.available_width() - bw - dot - 4.0).max(40.0));
                                ui.label(RichText::new(t).size(sz).strong().color(C::WHITE));
                                for b in &m.badges { match b {
                                    Badge::Fan(n) => chip(ui, n.clone(), C::from_rgb(190, 100, 40), C::WHITE),
                                    Badge::Mod => chip(ui, "MOD".into(), C::from_rgb(200, 30, 40), C::WHITE),
                                    Badge::Level(l) => chip(ui, l.to_string(), C::from_rgb(110, 60, 190), C::WHITE),
                                    Badge::Member => chip(ui, "MEMBER".into(), C::from_rgb(40, 150, 70), C::WHITE),
                                } }
                            });
                            ui.horizontal_wrapped(|ui| {
                                for p in &m.parts { match p {
                                    Part::Text(t) => { ui.label(RichText::new(t).size(self.chat_size).color(C::WHITE)); }
                                    Part::Img(u) => if self.show_images { ui.add(egui::Image::new(u.clone()).fit_to_exact_size(Vec2::splat(self.chat_size + 6.0)).show_loading_spinner(false)); },
                                } }
                            });
                        });
                    });
                });
                ui.add_space(3.0);
            }
            if !any { ui.add_space(ui.available_height() / 3.0); ui.vertical_centered(|ui| { ui.label(RichText::new("Menunggu komentar LIVE").strong().color(C::WHITE)); ui.label(RichText::new("Chat YouTube dan TikTok akan muncul di sini.").small().color(C::GRAY)); }); }
            if jump { ui.scroll_to_cursor(Some(egui::Align::BOTTOM)); }
        });
        jump_button(ui, &out, id);
    }
    fn chat_ui(&mut self, ui: &mut egui::Ui) {
        panel(fade(PANEL)).show(ui, |ui| {
            ui.set_width(ui.available_width()); ui.set_height(ui.available_height());
            ui.horizontal(|ui| {
                ui.label(RichText::new("LIVE CHAT").strong().size(16.0).italics().color(C::WHITE));
                if ui.button(if self.split { "Gabung" } else { "Pisah" }).on_hover_text("Pisahkan chat TikTok dan YouTube").clicked() { self.split = !self.split; self.save_prefs(); }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(RichText::new(format!("{} PESAN", self.total)).small().color(C::GRAY)); });
            });
            if let Some(n) = self.join_cur.as_ref().map(|(n, _)| n.clone()) {
                egui::Frame::new().fill(C::from_rgb(14, 58, 58)).stroke(egui::Stroke::new(1.0, C::from_rgb(40, 140, 130))).corner_radius(12).inner_margin(6).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        self.avatar(ui, &n.avatar, 32.0);
                        let (t, sz) = fit_name(ui, &n.name, self.name_size + 2.0, (ui.available_width() - 190.0).max(60.0));
                        ui.label(RichText::new(t).size(sz).strong().italics().color(C::WHITE));
                        ui.label(RichText::new("· TikTok baru bergabung").italics().color(TT));
                    });
                });
            }
            if self.split {
                let (tt, yt) = (self.chat.iter().filter(|m| m.plat == Plat::TikTok).count(), self.chat.iter().filter(|m| m.plat == Plat::YouTube).count());
                ui.columns(2, |cols| for (i, col) in cols.iter_mut().enumerate() {
                    let (p, name, color, n) = if i == 0 { (Plat::TikTok, "TIKTOK", TT, tt) } else { (Plat::YouTube, "YOUTUBE", YT, yt) };
                    col.horizontal(|ui| { ui.label(RichText::new(name).strong().color(color)); ui.label(RichText::new(n.to_string()).small().color(C::GRAY)); });
                    self.chat_list(col, Some(p), if i == 0 { "c0" } else { "c1" });
                });
            } else { self.chat_list(ui, None, "c"); }
        });
    }
}

fn main() -> eframe::Result {
    if let Ok(f) = std::fs::File::create(std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("livechat-log.txt"))).unwrap_or_else(|| "livechat-log.txt".into())) {
        use tracing_subscriber::prelude::*;
        let _ = tracing_subscriber::registry().with(tracing_subscriber::fmt::layer().with_ansi(false).with_writer(std::sync::Mutex::new(f)).with_filter(tracing_subscriber::filter::LevelFilter::INFO)).with(Capture).try_init();
    }
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_decorations(false).with_transparent(true).with_inner_size([1100.0, 680.0]).with_min_inner_size([360.0, 480.0]).with_title("LIVE CHAT by HI OPANG"),
        renderer: eframe::Renderer::Glow, ..Default::default()
    };
    eframe::run_native("LiveChat HI OPANG", opts, Box::new(|cc| { cc.egui_ctx.set_visuals(egui::Visuals::dark()); egui_extras::install_image_loaders(&cc.egui_ctx); load_system_fonts(&cc.egui_ctx); {
        let mut app = App::new();
        { use raw_window_handle::{HasWindowHandle, RawWindowHandle};
          if let Ok(h) = cc.window_handle() { if let RawWindowHandle::Win32(w) = h.as_raw() { app.hwnd = w.hwnd.get(); } } }
        Ok(Box::new(app)) } }))
}

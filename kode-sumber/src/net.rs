use piratetok_live_rs::structs::TikTokLiveEvent;
use piratetok_live_rs::TikTokLive;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::mpsc::Sender;
use std::time::Duration;

#[derive(Clone, PartialEq)]
pub enum Plat { TikTok, YouTube }
#[derive(Clone)]
pub enum Badge { Mod, Fan(String), Level(i32), Member }
#[derive(Clone)]
pub enum Part { Text(String), Img(String) }
#[derive(Clone)]
pub struct Chat { pub plat: Plat, pub name: String, pub avatar: String, pub badges: Vec<Badge>, pub parts: Vec<Part> }
#[derive(Clone)]
pub enum NoticeKind { Gift(String, i32), Follow, Share, Join }
#[derive(Clone)]
pub struct Notice { pub name: String, pub avatar: String, pub img: String, pub kind: NoticeKind }
pub enum Ev {
    Chat(Chat),
    Notice(Notice),
    Stats { plat: Plat, viewers: Option<u64>, likes: Option<u64> },
    Status(Plat, bool, String),
}

fn tiktok_name(url: &str) -> String {
    let s = url.trim();
    let s = s.split('@').nth(1).unwrap_or(s);
    s.split(['/', '?', '#']).next().unwrap_or("").trim().to_string()
}

pub async fn run_tiktok(url: String, tx: Sender<Ev>) {
    let user = tiktok_name(&url);
    if user.is_empty() {
        let _ = tx.send(Ev::Status(Plat::TikTok, false, "Link TikTok tidak valid.".into()));
        return;
    }
    piratetok_live_rs::http::ttwid::set_override(Some(crate::manual_ttwid()));
    let mut stream = match TikTokLive::builder(&user).connect().await {
        Ok(s) => s,
        Err(e) => { let _ = tx.send(Ev::Status(Plat::TikTok, false, format!("TikTok gagal: {e}"))); return; }
    };
    let _ = tx.send(Ev::Status(Plat::TikTok, true, "Menyambung ke live TikTok…".into()));
    tracing::info!("TikTok: stream dibuat untuk @{user}");
    let mut n_events = 0u64;
    let mut seen: std::collections::HashMap<String, u64> = Default::default();
    let mut pend: std::collections::HashMap<String, (Notice, std::time::Instant)> = Default::default();
    loop {
        // Gift beruntun yang tidak pernah "selesai" tetap ditampilkan setelah 4 detik sepi.
        let ev = match tokio::time::timeout(Duration::from_secs(1), stream.next_event()).await {
            Ok(Ok(ev)) => Some(ev), Ok(Err(_)) => break, Err(_) => None,
        };
        let due: Vec<String> = pend.iter().filter(|(_, (_, t))| t.elapsed() > Duration::from_secs(4)).map(|(k, _)| k.clone()).collect();
        for k in due { if let Some((nt, _)) = pend.remove(&k) { let _ = tx.send(Ev::Notice(nt)); } }
        let Some(ev) = ev else { continue };
        n_events += 1;
        let dbg = format!("{ev:?}");
        let name_ev = dbg.split(['(', ' ', '{']).next().unwrap_or("?").to_string();
        *seen.entry(name_ev).or_insert(0) += 1;
        if n_events == 20 || n_events % 200 == 0 { tracing::info!("TikTok: ringkasan event: {:?}", seen); }
        match ev {
            TikTokLiveEvent::Connected { room_id } => { tracing::info!("TikTok terhubung, room {room_id}"); let _ = tx.send(Ev::Status(Plat::TikTok, true, format!("TikTok terhubung (room {room_id}). Menunggu chat…"))); }
            TikTokLiveEvent::Reconnecting { attempt, max_retries, .. } => { tracing::warn!("TikTok menyambung ulang {attempt}/{max_retries}"); let _ = tx.send(Ev::Status(Plat::TikTok, true, { let r = crate::last_warn(); let r: String = r.chars().take(180).collect(); if r.is_empty() { format!("TikTok menyambung ulang ({attempt}/{max_retries})… pastikan akun sedang LIVE.") } else { format!("TikTok menyambung ulang ({attempt}/{max_retries}). Alasan: {r}") } })); }
            TikTokLiveEvent::Disconnected => { let _ = tx.send(Ev::Status(Plat::TikTok, false, { let r: String = crate::last_warn().chars().take(180).collect(); if r.is_empty() { "TikTok terputus. Pastikan akun sedang LIVE lalu klik CONNECT lagi.".to_string() } else { format!("TikTok terputus. Alasan: {r}") } })); return; }
            TikTokLiveEvent::Chat(m) => {
                let md = m.user_identity.as_ref().map_or(false, |c| c.is_moderator_of_anchor);
                let (name, badges, avatar) = who(m.user.as_ref(), md);
                let _ = tx.send(Ev::Chat(Chat { plat: Plat::TikTok, name, avatar, badges, parts: vec![Part::Text(m.comment)] }));
            }
            TikTokLiveEvent::Gift(m) => {
                let g = m.gift_details.as_ref();
                let streak = g.map_or(false, |g| g.gift_type == 1);
                let (name, _, avatar) = who(m.user.as_ref(), false);
                let gift = g.map_or("Gift".to_string(), |g| g.gift_name.clone());
                let img = g.and_then(|g| g.icon.as_ref()).and_then(|i| i.url_list.first().cloned()).unwrap_or_default();
                tracing::info!("TikTok gift: {gift} x{} streak={streak} end={}", m.repeat_count, m.repeat_end);
                let nt = Notice { name: name.clone(), avatar, img, kind: NoticeKind::Gift(gift.clone(), m.repeat_count.max(1)) };
                if streak && m.repeat_end == 0 { pend.insert(format!("{name}|{gift}"), (nt, std::time::Instant::now())); }
                else { pend.remove(&format!("{name}|{gift}")); let _ = tx.send(Ev::Notice(nt)); }
            }
            TikTokLiveEvent::Follow(m) => { let (name, _, avatar) = who(m.user.as_ref(), false); let _ = tx.send(Ev::Notice(Notice { name, avatar, img: String::new(), kind: NoticeKind::Follow })); }
            TikTokLiveEvent::Join(m) => { let (name, _, avatar) = who(m.user.as_ref(), false); let _ = tx.send(Ev::Notice(Notice { name, avatar, img: String::new(), kind: NoticeKind::Join })); }
            TikTokLiveEvent::Share(m) => { let (name, _, avatar) = who(m.user.as_ref(), false); let _ = tx.send(Ev::Notice(Notice { name, avatar, img: String::new(), kind: NoticeKind::Share })); }
            TikTokLiveEvent::RoomUserSeq(m) => { let _ = tx.send(Ev::Stats { plat: Plat::TikTok, viewers: Some(m.viewer_count.max(0) as u64), likes: None }); }
            TikTokLiveEvent::Like(m) => { let _ = tx.send(Ev::Stats { plat: Plat::TikTok, viewers: None, likes: Some(m.total_like_count.max(0) as u64) }); }
            TikTokLiveEvent::LiveEnded(_) => { let _ = tx.send(Ev::Status(Plat::TikTok, false, "Siaran TikTok berakhir.".into())); return; }
            _ => {}
        }
    }
    let _ = tx.send(Ev::Status(Plat::TikTok, false, "Koneksi TikTok terputus.".into()));
}

fn who(u: Option<&piratetok_live_rs::structs::proto::UserIdentity>, is_mod: bool) -> (String, Vec<Badge>, String) {
    let Some(u) = u else { return ("Pengguna".into(), vec![], String::new()) };
    let avatar = u.avatar_thumb.as_ref().and_then(|i| i.url_list.first().cloned()).unwrap_or_default();
    let mut b = vec![];
    if let Some(club) = u.fans_club.as_ref().and_then(|f| f.data.as_ref()) {
        if !club.club_name.is_empty() { b.push(Badge::Fan(club.club_name.clone())); }
    }
    if is_mod { b.push(Badge::Mod); }
    if let Some(p) = u.pay_grade.as_ref() { if p.level > 0 { b.push(Badge::Level(p.level as i32)); } }
    (u.nickname.clone(), b, avatar)
}

fn parse_count(s: &str) -> Option<u64> {
    let t = s.trim().to_lowercase();
    let mul = if t.contains("jt") || t.ends_with('m') { 1e6 } else if t.contains("rb") || t.contains("ribu") || t.ends_with('k') { 1e3 } else if t.ends_with('b') { 1e9 } else { 1.0 };
    let num: String = t.chars().filter(|c| c.is_ascii_digit() || *c == ',' || *c == '.').collect();
    if mul > 1.0 { num.replace(',', ".").parse::<f64>().ok().map(|v| (v * mul).round() as u64) } else { num.replace([',', '.'], "").parse().ok() }
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0 Safari/537.36")
        .timeout(Duration::from_secs(15)).build().unwrap()
}
const COOKIE: &str = "CONSENT=YES+1; SOCS=CAI";

fn video_id(url: &str) -> Option<String> {
    let u = url.trim();
    if let Some(i) = u.find("v=") { return Some(u[i + 2..].chars().take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect()); }
    for key in ["/live/", "youtu.be/"] {
        if let Some(i) = u.find(key) { return Some(u[i + key.len()..].chars().take_while(|c| c.is_alphanumeric() || *c == '-' || *c == '_').collect()); }
    }
    None
}

fn between<'a>(s: &'a str, a: &str, b: &str) -> Option<&'a str> {
    let i = s.find(a)? + a.len();
    let j = s[i..].find(b)? + i;
    Some(&s[i..j])
}

fn cont_of(v: &Value) -> Option<(String, u64)> {
    let c = v.pointer("/continuations/0")?;
    for k in ["timedContinuationData", "invalidationContinuationData", "reloadContinuationData"] {
        if let Some(d) = c.get(k) {
            let t = d.get("continuation")?.as_str()?.to_string();
            return Some((t, d.get("timeoutMs").and_then(|x| x.as_u64()).unwrap_or(2000)));
        }
    }
    None
}

pub async fn run_youtube(url: String, tx: Sender<Ev>) {
    let fail = |m: String| { let _ = tx.send(Ev::Status(Plat::YouTube, false, m)); };
    let http = client();
    let id = match video_id(&url) {
        Some(i) if !i.is_empty() => i,
        _ => {
            // Link kanal: cari siaran yang sedang LIVE.
            let page = format!("{}/live", url.trim().trim_end_matches('/').trim_end_matches("/live"));
            let html = match http.get(&page).header("Cookie", COOKIE).send().await { Ok(r) => r.text().await.unwrap_or_default(), Err(e) => return fail(format!("YouTube gagal: {e}")) };
            match between(&html, "<link rel=\"canonical\" href=\"https://www.youtube.com/watch?v=", "\"") {
                Some(i) if html.contains("\"isLiveNow\":true") => i.to_string(),
                _ => return fail("Channel ini tidak sedang LIVE.".into()),
            }
        }
    };
    // Coba halaman chat popout dulu, lalu halaman tonton biasa sebagai cadangan.
    let mut found: Option<(Value, String, String)> = None;
    for (label, page, path) in [
        ("popout", format!("https://www.youtube.com/live_chat?is_popout=1&v={id}"), "/contents/liveChatRenderer"),
        ("tonton", format!("https://www.youtube.com/watch?v={id}"), "/contents/twoColumnWatchNextResults/conversationBar/liveChatRenderer"),
    ] {
        let html = match http.get(&page).header("Cookie", COOKIE).header("Accept-Language", "en-US,en;q=0.9").send().await {
            Ok(r) => { let st = r.status(); let t = r.text().await.unwrap_or_default(); tracing::info!("YouTube {label}: HTTP {st}, {} byte", t.len()); t }
            Err(e) => { tracing::warn!("YouTube {label}: gagal {e}"); continue }
        };
        let key = between(&html, "\"INNERTUBE_API_KEY\":\"", "\"").unwrap_or("AIzaSyAO_FJ2SlqU8Q4STEHLGCilw_Y9_11qcW8").to_string();
        let ver = between(&html, "\"INNERTUBE_CONTEXT_CLIENT_VERSION\":\"", "\"").unwrap_or("2.20260101.00.00").to_string();
        let start = ["ytInitialData = ", "ytInitialData\"] = ", "var ytInitialData = "].iter().find_map(|p| html.find(p).map(|i| i + p.len()));
        tracing::info!("YouTube {label}: ytInitialData={} consent={}", start.is_some(), html.contains("consent.youtube.com"));
        let init: Option<Value> = start.and_then(|i| serde_json::Deserializer::from_str(&html[i..]).into_iter::<Value>().next()?.ok());
        if let Some(lc) = init.as_ref().and_then(|v| v.pointer(path)).cloned() {
            if cont_of(&lc).is_some() { found = Some((lc, key, ver)); break; }
            tracing::warn!("YouTube {label}: liveChatRenderer ada tapi tanpa continuation");
        } else { tracing::warn!("YouTube {label}: liveChatRenderer tidak ada"); }
    }
    let Some((lc, key, ver)) = found else { return fail("Tidak dapat membaca chat YouTube. Pastikan siaran publik sedang LIVE dan chat tidak dimatikan. (Detail ada di livechat-log.txt)".into()) };
    let Some((mut token, mut wait)) = cont_of(&lc) else { return fail("Tidak menemukan jalur chat YouTube.".into()) };
    let _ = tx.send(Ev::Status(Plat::YouTube, true, "YouTube terhubung. Menunggu chat…".into()));

    // Statistik penonton: pembaruan live yang dipakai halaman YouTube.
    let (sx, sh, sid, skey) = (tx.clone(), http.clone(), id.clone(), key.clone());
    let sver = ver.clone();
    tokio::spawn(async move {
        let mut tick = 0u32;
        loop {
            let (mut viewers, mut likes): (Option<u64>, Option<u64>) = (None, None);
            let body = json!({"context":{"client":{"clientName":"WEB","clientVersion":sver,"hl":"en"}},"videoId":sid});
            if let Ok(r) = sh.post(format!("https://www.youtube.com/youtubei/v1/updated_metadata?key={skey}&prettyPrint=false")).header("Cookie", COOKIE).json(&body).send().await {
                if let Ok(v) = r.json::<Value>().await {
                    let acts = v.pointer("/actions").and_then(|a| a.as_array()).cloned().unwrap_or_default();
                    let t = acts.iter().find_map(|a| a.pointer("/updateViewershipAction/viewCount/videoViewCountRenderer/viewCount/simpleText").and_then(|x| x.as_str()).map(String::from));
                    if let Some(t) = t.filter(|t| t.contains("watching")) { let d: String = t.chars().filter(|c| c.is_ascii_digit()).collect(); viewers = d.parse().ok(); }
                    likes = acts.iter().find_map(|a| a.get("updateToggleButtonTextAction").filter(|u| u.get("buttonId").and_then(|b| b.as_str()).map_or(false, |b| b.contains("LIKE")))
                        .and_then(|u| u.pointer("/defaultText/simpleText").and_then(|x| x.as_str())).and_then(parse_count));
                    if likes.is_none() {
                        likes = v.pointer("/frameworkUpdates/entityBatchUpdate/mutations").and_then(|m| m.as_array()).into_iter().flatten().find_map(|m| {
                            let e = m.pointer("/payload/likeCountEntity")?;
                            ["/expandedLikeCountIfIndifferent/content", "/likeCountIfIndifferent/content", "/likeCountIfLiked/content"].iter().find_map(|p| e.pointer(p).and_then(|x| x.as_str()).and_then(parse_count))
                        });
                    }
                }
            }
            // Cadangan: baca jumlah like dari halaman tonton tiap 30 detik bila belum ketemu.
            if likes.is_none() && tick % 6 == 0 {
                if let Ok(r) = sh.get(format!("https://www.youtube.com/watch?v={sid}")).header("Cookie", COOKIE).send().await {
                    let html = r.text().await.unwrap_or_default();
                    likes = between(&html, "\"likeCount\":\"", "\"").and_then(parse_count)
                        .or_else(|| between(&html, "\"expandedLikeCountIfIndifferent\":{\"content\":\"", "\"").and_then(parse_count))
                        .or_else(|| between(&html, "\"likeCountIfIndifferent\":{\"content\":\"", "\"").and_then(parse_count));
                    tracing::info!("YouTube like dari halaman tonton: {:?}", likes);
                }
            }
            if viewers.is_some() || likes.is_some() { let _ = sx.send(Ev::Stats { plat: Plat::YouTube, viewers, likes }); }
            tick += 1;
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });

    let mut seen: HashSet<String> = HashSet::new();
    let mut first = lc.get("actions").cloned();
    loop {
        let actions = if let Some(a) = first.take() { a } else {
            let body = json!({"context":{"client":{"clientName":"WEB","clientVersion":ver,"hl":"en"}},"continuation":token});
            let resp = http.post(format!("https://www.youtube.com/youtubei/v1/live_chat/get_live_chat?key={key}&prettyPrint=false")).header("Cookie", COOKIE).json(&body).send().await;
            let v: Value = match resp { Ok(r) => r.json().await.unwrap_or(Value::Null), Err(_) => { tokio::time::sleep(Duration::from_secs(5)).await; continue; } };
            let Some(c) = v.pointer("/continuationContents/liveChatContinuation") else { return fail("Siaran YouTube berakhir atau chat tidak tersedia lagi.".into()) };
            if let Some((t, w)) = cont_of(c) { token = t; wait = w; }
            c.get("actions").cloned().unwrap_or(Value::Null)
        };
        for a in actions.as_array().into_iter().flatten() {
            let Some(r) = a.pointer("/addChatItemAction/item/liveChatTextMessageRenderer") else { continue };
            let id = r.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
            if !seen.insert(id) { continue; }
            if seen.len() > 2000 { seen.clear(); }
            let name = r.pointer("/authorName/simpleText").and_then(|x| x.as_str()).unwrap_or("Pengguna").trim_start_matches('@').to_string();
            let avatar = r.pointer("/authorPhoto/thumbnails").and_then(|x| x.as_array()).and_then(|a| a.last()).and_then(|t| t.get("url")).and_then(|u| u.as_str()).unwrap_or("").to_string();
            let mut parts: Vec<Part> = vec![];
            for p in r.pointer("/message/runs").and_then(|x| x.as_array()).into_iter().flatten() {
                if let Some(t) = p.get("text").and_then(|t| t.as_str()) { parts.push(Part::Text(t.to_string())); }
                else if let Some(u) = p.pointer("/emoji/image/thumbnails/0/url").and_then(|t| t.as_str()) { parts.push(Part::Img(u.to_string())); }
                else if let Some(t) = p.pointer("/emoji/emojiId").and_then(|t| t.as_str()) { parts.push(Part::Text(t.to_string())); }
            }
            let mut badges = vec![];
            for b in r.get("authorBadges").and_then(|x| x.as_array()).into_iter().flatten() {
                let b = &b["liveChatAuthorBadgeRenderer"];
                match b.pointer("/icon/iconType").and_then(|x| x.as_str()) {
                    Some("MODERATOR") => badges.push(Badge::Mod),
                    Some(_) => {}
                    None => if b.get("customThumbnail").is_some() { badges.push(Badge::Member) },
                }
            }
            let _ = tx.send(Ev::Chat(Chat { plat: Plat::YouTube, name, avatar, badges, parts }));
        }
        tokio::time::sleep(Duration::from_millis(wait.clamp(800, 6000))).await;
    }
}

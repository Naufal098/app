// Server overlay lokal untuk OBS Browser Source: halaman /overlay + aliran /overlay-events (SSE).
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast::{error::RecvError, Receiver, Sender};

const PAGE: &str = r##"<!doctype html><html><head><meta charset="utf-8"><title>HI OPANG Overlay</title><style>
html,body{margin:0;height:100%;background:transparent;overflow:hidden;font-family:"Segoe UI",Arial,sans-serif}
#box{position:fixed;left:0;right:0;bottom:0;padding:10px;display:flex;flex-direction:column;gap:6px;justify-content:flex-end}
.m{display:flex;align-items:flex-start;gap:8px;animation:in .25s ease-out;word-break:break-word;line-height:1.3}
@keyframes in{from{opacity:0;transform:translateY(10px)}to{opacity:1;transform:none}}
.av{width:1.9em;height:1.9em;border-radius:50%;flex:none;object-fit:cover}
.lg{display:inline-block;min-width:1.4em;height:1.4em;padding:0 .3em;box-sizing:border-box;white-space:nowrap;border-radius:.35em;font-size:.55em;line-height:1.4em;text-align:center;font-weight:800;color:#fff;vertical-align:middle;margin-right:.45em}
.lg.tiktok{background:#00a2eb}.lg.youtube{background:#ff1e1e}
.nm{font-weight:800}
.bd{display:inline-block;font-size:.55em;font-weight:800;border-radius:.35em;padding:.15em .5em;margin-left:.4em;color:#fff;vertical-align:middle}
.bd.mod{background:#c81e28}.bd.member{background:#289646}.bd.fan{background:#be6428}.bd.lvl{background:#6e3cbe}
.n .tx{font-style:italic;opacity:.92}
.em{height:1.3em;vertical-align:middle}
.s-bersih .m{color:#fff;text-shadow:0 1px 3px #000,0 0 3px #000}
.s-gelembung .m{background:rgba(14,15,20,.82);color:#fff;border-radius:12px;padding:6px 12px;align-items:center}
.s-bubble .m{color:#111;align-items:flex-end}
.s-bubble .hd{display:block;font-size:.8em;text-shadow:0 1px 2px #000;margin:0 0 2px 6px}
.s-bubble .bub{display:block;width:fit-content}
.s-bubble .bub{display:inline-block;background:#fff;border-radius:16px;padding:6px 13px;box-shadow:0 2px 6px #0006}
.s-bubble .n .bub{background:#ffe9a8}
.s-cozy .m{background:#fff7ea;color:#4a3426;border:2px solid #e4cfa8;border-radius:12px;padding:6px 12px;align-items:center}
.s-pixel .m{background:#0b1030;color:#fff;border:3px double #ffd34d;padding:6px 10px;font-family:Consolas,"Courier New",monospace;align-items:center}
</style></head><body><div id="box"></div><script>
const q=new URLSearchParams(location.search),st=q.get('style')||'bersih',photo=q.get('photo')!=='0',logo=q.get('logo')!=='0',notes=q.get('notices')!=='0',max=+q.get('max')||12;
document.body.style.fontSize=(+q.get('size')||22)+'px';
const box=document.getElementById('box');box.className='s-'+st;
const hue=s=>{let h=0;for(const c of s)h=(h*31+c.charCodeAt(0))%360;return h};
function el(t,c,x){const e=document.createElement(t);if(c)e.className=c;if(x!=null)e.textContent=x;return e}
function add(e){
 if(e.kind==='notice'&&!notes)return;
 const m=el('div','m'+(e.kind==='notice'?' n':''));
 if(photo&&e.avatar){const i=el('img','av');i.src=e.avatar;i.onerror=()=>i.remove();m.append(i)}
 const b=el('div','body');
 const hd=el('span','hd');b.append(hd);
 if(logo)hd.append(el('span','lg '+e.plat,e.plat==='tiktok'?'TT':'YT'));
 const n=el('span','nm',e.name);n.style.color=st==='bubble'?'#fff':'hsl('+hue(e.name)+' 75% '+(st==='cozy'?'32%':'72%')+')';hd.append(n);
 for(const g of e.badges||[])hd.append(el('span','bd '+g.t,g.l));
 const tx=el('span','tx');
 if(e.kind==='notice'){tx.textContent=' '+e.text}else{
  if(st!=='bubble')tx.append(': ');
  for(const p of e.parts||[]){if(p.t==='img'){const i=el('img','em');i.src=p.v;tx.append(i)}else tx.append(p.v)}
 }
 if(st==='bubble'){const bb=el('div','bub');bb.append(tx);b.append(bb)}else b.append(tx);
 m.append(b);box.append(m);while(box.children.length>max)box.firstChild.remove();
}
new EventSource('/overlay-events').onmessage=e=>{try{add(JSON.parse(e.data))}catch(_){}};
if(q.has('demo')){const nm=['dimas_gg','nayla_ape','budi_s','rizky_07'],tx=['wkwk tadi clutch banget','halo semuanya dari Surabaya!','gas terus bang','mantap live-nya'];let i=0;
 setInterval(()=>{add(i%5===4?{kind:'notice',plat:'tiktok',name:nm[i%4],avatar:'',badges:[],text:'mengirim Rose x3'}:{kind:'chat',plat:i%2?'youtube':'tiktok',name:nm[i%4],avatar:'',badges:i%3===0?[{t:'mod',l:'MOD'}]:[],parts:[{t:'text',v:tx[i%4]}]});i++},1300)}
</script></body></html>"##;

/// Mulai server di 127.0.0.1 (hanya komputer ini). Mengembalikan port yang dipakai.
pub fn start(rt: &tokio::runtime::Runtime, tx: Sender<String>) -> u16 {
    let mut port = 7421u16;
    let std_listener = loop {
        match std::net::TcpListener::bind(("127.0.0.1", port)) {
            Ok(l) => break Some(l),
            Err(_) if port < 7440 => port += 1,
            Err(_) => break None,
        }
    };
    let Some(std_listener) = std_listener else { return 0 };
    if std_listener.set_nonblocking(true).is_err() { return 0; }
    rt.spawn(async move {
        let Ok(listener) = TcpListener::from_std(std_listener) else { return };
        loop {
            let Ok((sock, _)) = listener.accept().await else { continue };
            let rx = tx.subscribe();
            tokio::spawn(handle(sock, rx));
        }
    });
    port
}

async fn handle(mut s: TcpStream, mut rx: Receiver<String>) {
    let mut buf = vec![0u8; 4096];
    let mut n = 0;
    loop {
        match tokio::time::timeout(Duration::from_secs(5), s.read(&mut buf[n..])).await {
            Ok(Ok(k)) if k > 0 => { n += k; if buf[..n].windows(4).any(|w| w == b"\r\n\r\n") || n == buf.len() { break; } }
            _ => return,
        }
    }
    let head = String::from_utf8_lossy(&buf[..n]).to_string();
    let path = head.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("/").to_string();
    let route = path.split('?').next().unwrap_or("/");
    match route {
        "/overlay" | "/" => {
            let body = PAGE.as_bytes();
            let h = format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(h.as_bytes()).await;
            let _ = s.write_all(body).await;
        }
        "/overlay-events" => {
            let h = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nAccess-Control-Allow-Origin: *\r\nConnection: keep-alive\r\n\r\nretry: 2000\n\n";
            if s.write_all(h.as_bytes()).await.is_err() { return; }
            loop {
                let out = match tokio::time::timeout(Duration::from_secs(15), rx.recv()).await {
                    Ok(Ok(msg)) => format!("data: {msg}\n\n"),
                    Ok(Err(RecvError::Lagged(_))) => continue,
                    Ok(Err(RecvError::Closed)) => return,
                    Err(_) => ": ping\n\n".to_string(),
                };
                if s.write_all(out.as_bytes()).await.is_err() { return; }
            }
        }
        _ => { let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await; }
    }
}

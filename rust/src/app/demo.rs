//! Sala de mentira, só nos testes (feature `teste` e SP_DEMO=<arquivo .json>): pessoas, vídeos animados e respostas na hora,
//! para conferir as telas sem rede e sem segundo PC. Mudou o arquivo, mudou a cena:
//! { "net": "Conectado", "ok": true, "eu": "Ana", "demora": 500, "fps": 30, "minha": 2, "reagir": [["ub", "🔥", "Caio"]],
//!   "pessoas": [{ "uid": "ub", "nome": "Bia", "telas": ["1920x1080 jogo", "1920x1080 mesa"], "som": true, "cam": false, "ping": 34, "ver": true }] }
use crate::{log, media::{capture::Source, gpu::{Gpu, Scaler}, present::{Presenter, Slot}, video_out::Quality}, room::*, util::now_ms};
use serde_json::Value;
use std::{collections::HashMap, path::PathBuf, sync::{Arc, mpsc::{self, RecvTimeoutError, Sender}}, time::{Duration, Instant, SystemTime}};
use windows::Win32::{Foundation::RECT, Graphics::{Direct3D11::*, Dxgi::Common::*}};

const FRAMES: usize = 12;
type Res<T> = windows::core::Result<T>;
struct Film { frames: Vec<ID3D11Texture2D>, size: (u32, u32) }
struct Player { pid: String, tile: usize, show: Presenter, film: Arc<Film>, on: bool }
enum In { Do(Do), Wake }
struct Demo { file: PathBuf, seen: Option<SystemTime>, tx: Sender<In>, on: OnEv, snap: Snap, cfg: Value, gpu: Arc<Gpu>, films: HashMap<String, Arc<Film>>, players: Vec<Player>, soon: Vec<(Instant, String)> }

/// `None` = teste sem demonstração: vale a sala de verdade.
pub fn room(gid: &str, cid: &str, on: &OnEv) -> Option<Room> {
    let file = PathBuf::from(std::env::var_os("SP_DEMO")?);
    let (tx, rx) = mpsc::channel();
    let (t, on, snap) = (tx.clone(), on.clone(), Snap { gid: gid.into(), cid: cid.into(), me: "eu".into(), owner: "eu".into(), since: now_ms(), ..Default::default() });
    std::thread::spawn(move || {
        let r = Gpu::get().and_then(|gpu| Demo { file, seen: None, tx: t, on, snap, cfg: Value::Null, gpu, films: HashMap::new(), players: vec![], soon: vec![] }.run(rx));
        if let Err(e) = r { log(&format!("[demo] {e}")); }
    });
    Some(Room::fake(move |d| { let _ = tx.send(In::Do(d)); }))
}

impl Demo {
    fn run(mut self, rx: mpsc::Receiver<In>) -> Res<()> {
        let (mut next, mut look, mut at) = (Instant::now(), Instant::now(), 0);
        loop {
            let now = Instant::now();
            if now >= look { look = now + Duration::from_millis(100); self.load()?; }
            while let Some(i) = self.soon.iter().position(|s| s.0 <= now) { let pid = self.soon.remove(i).1; self.open(&pid)?; }
            if now >= next {
                next = now + Duration::from_secs_f64(1.0 / self.cfg["fps"].as_f64().unwrap_or(30.0));
                at += 1;
                for p in self.players.iter_mut().filter(|p| p.on) { p.show.show(&p.film.frames[at % FRAMES], 0, p.film.size)?; }
            }
            match rx.recv_timeout(next.min(look).saturating_duration_since(Instant::now())) {
                Ok(In::Do(Do::Leave)) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
                Ok(In::Do(d)) => self.act(d)?,
                Ok(In::Wake) => self.say(),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
    fn say(&self) { (self.on)(Ev::Snap(Arc::new(self.snap.clone()))); }
    /// Lê a cena de novo se o arquivo mudou.
    fn load(&mut self) -> Res<()> {
        let when = std::fs::metadata(&self.file).and_then(|m| m.modified()).ok();
        if when == self.seen { return Ok(()); }
        let Some(cfg) = std::fs::read_to_string(&self.file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { return Ok(()) };
        (self.seen, self.cfg) = (when, cfg);
        let s = |v: &Value, d: &str| v.as_str().unwrap_or(d).to_string();
        let c = self.cfg.clone();
        let mut people = vec![Person { pid: "eu".into(), uid: s(&c["uid"], "ua"), name: s(&c["eu"], "Ana"), ..Default::default() }];
        for (i, p) in c["pessoas"].as_array().into_iter().flatten().enumerate() {
            let n = p["telas"].as_array().map_or(0, |t| t.len());
            people.push(Person { pid: s(&p["pid"], &s(&p["uid"], "?")), uid: s(&p["uid"], ""), name: s(&p["nome"], "Alguém"), sharing: n > 0, seq: p["seq"].as_u64().unwrap_or(1), audio: p["som"] == true, cam: p["cam"] == true, only: p["so"] == true, screens: n as u32, order: i as u64 + 1, ping: p["ping"].as_u64().map(|v| v as u32) });
        }
        (self.snap.people, self.snap.entered, self.snap.net, self.snap.net_ok) = (people, true, s(&c["net"], "Conectado"), c["ok"] != false);
        if self.snap.mine.is_some() { self.snap.people[0].sharing = true; }
        let live: Vec<(String, u64, bool)> = self.snap.people[1..].iter().filter(|p| p.sharing).map(|p| (p.pid.clone(), p.seq, c["pessoas"][p.order as usize - 1]["ver"] == true)).collect();
        for w in self.snap.watching.clone() { if !live.iter().any(|l| l.0 == w.pid && l.1 == w.seq) { self.close(&w.pid); } }
        self.say();
        for (pid, _, see) in live { let has = self.snap.watching.iter().any(|w| w.pid == pid); if see && !has { self.act(Do::Watch(pid, false))?; } else if !see && has && c["fechar"] == true { self.act(Do::Unwatch(pid))?; } }
        for r in c["reagir"].as_array().into_iter().flatten() { (self.on)(Ev::React { target: s(&r[0], ""), emoji: s(&r[1], "🔥"), who: s(&r[2], "Alguém") }); }
        match c["minha"].as_u64() {   // finge que eu transmito esse tanto de monitores
            Some(0) if self.snap.mine.is_some() => self.act(Do::Stop)?,
            Some(n) if n > 0 && self.snap.mine.is_none() => self.act(Do::Share(Share { sources: (1..=n).map(|i| (Source::Screen(0), format!("Tela {i}"))).collect(), quality: Quality { w: 1920, h: 1080, fps: 60 }, audio: true, camera: None }))?,
            _ => {}
        }
        if let Some(t) = c["aviso"].as_str() { (self.on)(Ev::Toast(t.into(), Tone::Info)); }
        Ok(())
    }
    fn act(&mut self, d: Do) -> Res<()> {
        match d {
            Do::Watch(pid, muted) => {
                log(&format!("[demo] assistir {pid} mudo={muted}"));
                let Some(p) = self.snap.people.iter().find(|p| p.pid == pid && p.sharing) else { return Ok(()) };
                if self.snap.watching.iter().any(|w| w.pid == pid) { return Ok(()); }
                self.snap.watching.push(Watch { pid: pid.clone(), seq: p.seq, tiles: vec![], audio: p.audio, volume: 1.0, muted, since: now_ms() });
                self.soon.push((Instant::now() + Duration::from_millis(self.cfg["demora"].as_u64().unwrap_or(500)), pid));
            }
            Do::Unwatch(pid) => { log(&format!("[demo] parar de assistir {pid}")); self.close(&pid); }
            Do::Sound(pid, vol, muted) => { log(&format!("[demo] som {pid} {vol:.2} mudo={muted}")); if let Some(w) = self.snap.watching.iter_mut().find(|w| w.pid == pid) { (w.volume, w.muted) = (vol, muted); } }
            Do::Visible(pid, tile, on) => { log(&format!("[demo] aparecendo {pid} {tile} {on}")); for p in self.players.iter_mut().filter(|p| p.pid == pid && p.tile == tile) { p.on = on; } return Ok(()); }
            Do::Share(s) => {
                log(&format!("[demo] transmitir {:?} {}x{}@{} som={}", s.sources, s.quality.w, s.quality.h, s.quality.fps, s.audio));
                let mut screens = vec![];
                for (i, (_, label)) in s.sources.iter().enumerate() { screens.push(self.tile("eu", i, label, "1920x1080 mesa", (480, 270))?); }
                self.snap.mine = Some(Mine { seq: 1, screens, cam: false, viewers: self.snap.people.iter().skip(1).map(|p| p.pid.clone()).collect(), audio: if s.audio { "system" } else { "none" }, codec: "HEVC", hardware: true, quality: Quality { w: s.quality.w, h: s.quality.h, fps: s.quality.fps }, since: now_ms() });
                self.snap.people[0].sharing = true;
            }
            Do::Stop => { log("[demo] parar de transmitir"); self.players.retain(|p| p.pid != "eu"); self.snap.mine = None; self.snap.people[0].sharing = false; }
            Do::React(target, emoji) => { log(&format!("[demo] reagir {target} {emoji}")); (self.on)(Ev::React { target, emoji, who: self.snap.people[0].name.clone() }); return Ok(()); }
            Do::Renamed | Do::Members(_) | Do::Leave => return Ok(()),
        }
        self.say();
        Ok(())
    }
    fn close(&mut self, pid: &str) { self.snap.watching.retain(|w| w.pid != pid); self.players.retain(|p| p.pid != pid); self.soon.retain(|s| s.1 != pid); }
    /// A ligação "abriu": aparecem os monitores.
    fn open(&mut self, pid: &str) -> Res<()> {
        let Some(i) = self.snap.people.iter().position(|p| p.pid == pid) else { return Ok(()) };
        let list: Vec<String> = self.cfg["pessoas"][i - 1]["telas"].as_array().into_iter().flatten().filter_map(|t| Some(t.as_str()?.to_string())).collect();
        if list.iter().any(|t| t == "nunca") { return Ok(()); }   // fica em "Conectando…"
        let mut tiles = vec![];
        for (n, t) in list.iter().enumerate() { tiles.push(self.tile(pid, n, &format!("Tela {}", n + 1), t, (3840, 2160))?); }
        if let Some(w) = self.snap.watching.iter_mut().find(|w| w.pid == pid) { w.tiles = tiles; }
        self.say();
        Ok(())
    }
    fn tile(&mut self, pid: &str, tile: usize, label: &str, what: &str, max: (u32, u32)) -> Res<Tile> {
        let key = format!("{what} {pid}{tile}");
        let film = match self.films.get(&key) { Some(f) => f.clone(), None => { let f = Arc::new(film(&self.gpu, what, (crate::ui::id((pid, tile)) % 360) as f32)?); self.films.insert(key, f.clone()); f } };
        let tx = self.tx.clone();
        let slot = Slot::new(Arc::new(move || { let _ = tx.send(In::Wake); }));
        self.players.push(Player { pid: pid.into(), tile, show: Presenter::new(&self.gpu, &slot, max), film, on: true });
        Ok(Tile { label: label.into(), slot })
    }
}

// ---------------- imagens inventadas ----------------
fn film(gpu: &Arc<Gpu>, what: &str, hue: f32) -> Res<Film> {
    let (size, kind) = what.split_once(' ').unwrap_or((what, "jogo"));
    let size: (u32, u32) = size.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).unwrap_or((1920, 1080));
    let k = (960.0 / size.0.max(size.1) as f32).min(1.0);
    let small = ((size.0 as f32 * k) as u32 & !1, (size.1 as f32 * k) as u32 & !1);
    let rt = D3D11_BIND_FLAG(D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0);
    let bgra = gpu.texture(small.0, small.1, DXGI_FORMAT_B8G8R8A8_UNORM, rt, Default::default())?;
    let mut scaler = Scaler::new(gpu, small, size, true)?;
    let all = |s: (u32, u32)| RECT { left: 0, top: 0, right: s.0 as i32, bottom: s.1 as i32 };
    let mut frames = vec![];
    for i in 0..FRAMES {
        let px = paint(kind, hue, small, i as f32 / FRAMES as f32);
        unsafe { gpu.ctx.UpdateSubresource(&bgra, 0, None, px.as_ptr() as _, small.0 * 4, 0) };
        let t = gpu.texture(size.0, size.1, DXGI_FORMAT_NV12, D3D11_BIND_RENDER_TARGET, Default::default())?;
        scaler.run(&bgra, 0, all(small), &t, all(size))?;
        frames.push(t);
    }
    Ok(Film { frames, size })
}
type C = [f32; 3];
fn hsl(h: f32, s: f32, l: f32) -> C { let f = |n: f32| { let k = (n + h.rem_euclid(360.0) / 30.0) % 12.0; l - s * l.min(1.0 - l) * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0) }; [f(0.0), f(8.0), f(4.0)] }
fn mix(a: C, b: C, k: f32) -> C { let k = k.clamp(0.0, 1.0); [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k] }
/// Um quadro BGRA. `t` vai de 0 a 1 e volta ao começo sem salto. "jogo", "mesa" (área de trabalho) ou "camera".
pub fn paint(kind: &str, hue: f32, size: (u32, u32), t: f32) -> Vec<u8> {
    let (w, h, turn) = (size.0 as f32, size.1 as f32, std::f32::consts::TAU);
    let ar = w / h;
    let mut out = Vec::with_capacity((size.0 * size.1 * 4) as usize);
    let (a, b, c, d) = (hsl(hue, 0.55, 0.20), hsl(hue + 40.0, 0.65, 0.62), hsl(hue + 15.0, 0.32, 0.30), hsl(hue - 15.0, 0.38, 0.14));
    let soft = |x: f32, edge: f32| (x * h / edge).clamp(0.0, 1.0);
    let inside = |u: f32, v: f32, r: [f32; 4]| u >= r[0] && u < r[0] + r[2] && v >= r[1] && v < r[1] + r[3];
    for y in 0..size.1 { for x in 0..size.0 {
        let (u, v) = ((x as f32 + 0.5) / w, (y as f32 + 0.5) / h);
        let p = match kind {
            "mesa" => {
                let mut p = mix(hsl(hue, 0.35, 0.16), hsl(hue + 30.0, 0.45, 0.34), (u + v) / 2.0);
                for (n, r) in [[0.05, 0.08, 0.50, 0.66], [0.50, 0.24, 0.44, 0.58]].iter().enumerate() {
                    if !inside(u, v, *r) { continue; }
                    let (fu, fv) = ((u - r[0]) / r[2], (v - r[1]) / r[3]);
                    p = if n == 0 { [0.09, 0.10, 0.12] } else { [0.94, 0.95, 0.97] };
                    if fv < 0.07 { p = if n == 0 { [0.15, 0.16, 0.19] } else { hsl(hue, 0.5, 0.45) }; }
                    else if n == 0 { let line = ((fv - 0.1) * 22.0) as u32; let len = 0.2 + 0.6 * ((line * 37 % 17) as f32 / 17.0); if (fv - 0.1) * 22.0 % 1.0 < 0.45 && fu > 0.05 && fu < 0.05 + len && fv > 0.1 && line < 19 { p = if line % 5 == 0 { hsl(hue + 120.0, 0.5, 0.6) } else { [0.55, 0.58, 0.63] }; } }
                    else { let col = ((fu - 0.06) * 9.0) as u32; let tall = 0.25 + 0.25 * (1.0 + (turn * (t + col as f32 * 0.17)).sin()) * 0.9; if fu > 0.06 && fu < 0.95 && (fu - 0.06) * 9.0 % 1.0 < 0.7 && fv < 0.93 && fv > 0.93 - tall { p = hsl(hue + col as f32 * 18.0, 0.55, 0.52); } }
                }
                if v > 0.945 { p = [0.07, 0.08, 0.10]; if v > 0.957 && v < 0.988 && (u - 0.5).abs() < 0.14 && ((u - 0.36) * 28.0) % 1.0 < 0.55 { p = hsl(hue + ((u - 0.36) * 28.0).floor() * 47.0, 0.6, 0.55); } }
                p
            }
            "camera" => {
                let sway = 0.012 * (turn * t).sin();
                let back = mix(hsl(hue, 0.25, 0.30), hsl(hue + 25.0, 0.35, 0.62), u * 0.5 + v * 0.5);
                let (dx, dy) = ((u - 0.5 - sway) * ar, v - 0.42);
                let body = 1.0 - ((dx / 0.42).powi(2) + ((v - 1.08) / 0.40).powi(2)).sqrt();
                let head = 0.17 - (dx * dx * 1.35 + dy * dy).sqrt();
                let p = mix(back, hsl(hue + 180.0, 0.35, 0.28), soft(body * 0.4, 4.0));
                mix(p, [0.80, 0.62, 0.50], soft(head, 4.0))
            }
            _ => {
                let mut p = mix(a, b, v * 1.5);
                let sun = 0.10 - (((u - 0.72) * ar).powi(2) + (v - 0.30).powi(2)).sqrt();
                p = mix(p, [1.0, 0.93, 0.78], soft(sun, 3.0).max(((sun + 0.16) / 0.16).clamp(0.0, 1.0).powi(3) * 0.5));
                let far = v - (0.58 + 0.06 * (turn * (u * ar * 0.6 + 0.1)).sin() + 0.025 * (turn * (u * ar * 1.7 + t)).sin());
                p = mix(p, c, soft(far, 2.0));
                let near = v - (0.78 + 0.05 * (turn * (u * ar * 0.9 - t)).sin());
                p = mix(p, d, soft(near, 2.0));
                if inside(u * ar, v, [0.04, 0.05, 0.42, 0.028]) { p = if u * ar < 0.04 + 0.42 * 0.7 { [0.35, 0.85, 0.45] } else { mix(p, [0.0; 3], 0.5) }; }
                if inside(u * ar, v, [0.04, 0.095, 0.30, 0.018]) { p = if u * ar < 0.04 + 0.30 * (0.5 + 0.3 * (turn * t).sin()) { [0.35, 0.65, 1.0] } else { mix(p, [0.0; 3], 0.5) }; }
                p
            }
        };
        out.extend_from_slice(&[(p[2] * 255.0) as u8, (p[1] * 255.0) as u8, (p[0] * 255.0) as u8, 255]);
    } }
    out
}

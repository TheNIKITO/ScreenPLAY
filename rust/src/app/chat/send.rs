//! O campo de escrever: texto, menções, anexos esperando para ir e o envio.
use super::*;
use crate::{data::{Att, AttKind, FILE_MAX, short_name}, os::{Drag, DropZone, Paste}, picture};
use crate::big::{self, Big};
use std::{cell::Cell, pin::Pin};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

const IMAGE_MAX: u64 = 40 << 20;   // a imagem vai reduzida; maior que isso, vai como arquivo
const MOST: usize = 10;            // anexos de uma vez
const TRAY: f32 = 171.0;
const TEXT_MAX: f32 = 196.0;

#[derive(Clone)]
enum Src { File(PathBuf), Bytes(Arc<Vec<u8>>) }
impl Src { fn read(&self) -> Option<Vec<u8>> { match self { Src::File(p) => std::fs::read(p).ok(), Src::Bytes(b) => Some(b.to_vec()) } } }
#[derive(Clone, Copy, PartialEq)]
enum State { Ready, /** na fila deste envio */ Wait, Going(f32), Bad }
/// Anexo esperando para ir junto com a próxima mensagem.
pub struct Item { id: u64, src: Src, name: String, size: u64, image: bool, state: State }
impl Item { /** não cabe no banco: vai direto do meu PC */ fn big(&self) -> bool { !self.image && self.size > FILE_MAX as u64 } }

type Task = Pin<Box<dyn Future<Output = ()> + Send>>;
/// Fila de envio: uma mensagem só sai depois que a anterior chegou, para a ordem nunca trocar.
#[derive(Default)]
pub struct Line { tx: Option<UnboundedSender<Task>>, /** some quando sai da conta: o que sobrou na fila não vai */ here: Arc<()> }
impl Line {
    fn push(&mut self, f: impl Future<Output = ()> + Send + 'static) {
        let tx = self.tx.get_or_insert_with(|| { let (tx, mut rx) = unbounded_channel::<Task>(); crate::rt().spawn(async move { while let Some(f) = rx.recv().await { f.await; } }); tx });
        let here = Arc::downgrade(&self.here);
        let _ = tx.send(Box::pin(async move { if here.strong_count() > 0 { f.await; } }));
    }
}
/// Quem dá para marcar, enquanto se escreve "@".
#[derive(Default)]
pub struct Pop { list: Vec<Nick>, sel: usize, at: usize, /** fechada com Esc: só volta quando o texto mudar */ shut: bool }
impl Pop { pub fn close(&mut self) -> bool { self.shut = true; !std::mem::take(&mut self.list).is_empty() } }
/// Arrastar arquivo para dentro da janela.
#[derive(Default)]
pub struct Zone { z: Option<DropZone>, tried: bool, /** a conversa está na tela, sem nada por cima */ pub ok: Rc<Cell<bool>>, /** tem arquivo passando por cima agora */ over: Rc<Cell<bool>> }

fn text_h(ui: &mut Ui, k: &Talk, w: f32) -> f32 { ui.edit_height(&k.text, BODY, (w - 84.0).max(40.0)).min(TEXT_MAX) }
fn too_big(name: &str, size: u64) -> String { format!("“{name}” tem {} — o máximo é 1 GB.", text::size(size)) }
/// Confere um arquivo do PC (o começo dele diz se é imagem; o nome pode mentir).
fn look(p: PathBuf) -> Item {
    use std::io::Read;
    let name = p.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
    let size = std::fs::metadata(&p).ok().filter(|m| m.is_file()).map_or(0, |m| m.len());
    let mut b = [0u8; 16];
    let n = if size == 0 { 0 } else { std::fs::File::open(&p).and_then(|mut f| f.read(&mut b)).unwrap_or(0) };
    Item { id: serial(), src: Src::File(p), name, size, image: size <= IMAGE_MAX && picture::kind(&b[..n]).is_some(), state: State::Ready }
}
/// Lê e prepara: imagem vai reduzida e com miniatura; o resto vai como está.
fn prepare(src: &Src, name: &str, image: bool) -> Result<(Vec<u8>, Att), String> {
    let read = || src.read().ok_or_else(|| format!("Não consegui abrir “{name}”."));
    if image { if let Some(r) = picture::ready(read()?, name) { return Ok((r.bytes.clone(), Att { kind: AttKind::Image { w: r.w, h: r.h, thumb: r.thumb }, name: r.name, size: r.bytes.len() as u64, mime: r.mime, fid: String::new(), chunks: 0 })); } }
    let b = read()?;
    if b.len() > FILE_MAX { return Err(too_big(name, b.len() as u64)); }
    let size = b.len() as u64;
    Ok((b, Att { kind: AttKind::File, name: short_name(name), size, mime: os::mime(name), fid: String::new(), chunks: 0 }))
}
async fn carry(db: Arc<Db>, big: Arc<Big>, t: Target, src: Src, name: String, image: bool, caption: String, on: impl Fn(f32) + Send + 'static) -> Result<(String, Att), String> {
    let what = format!("Não consegui mandar “{name}”");
    // Passou do que cabe no banco: a mensagem leva só o endereço, e o arquivo sai deste PC quando alguém baixar.
    let direct = match &src { Src::File(p) if std::fs::metadata(p).is_ok_and(|m| m.len() > FILE_MAX as u64) => Some(p.clone()), _ => None };
    if let Some(p) = direct.filter(|_| !image) {
        let on = std::sync::Arc::new(std::sync::Mutex::new(on));
        let a = big.prepare(&t, p, &name, move |p| (on.lock().unwrap())(p)).await?;
        let id = new_id();
        if let Err(e) = db.send(&t, &id, &caption, Some(&a)).await { big.unshare(&a.fid); return Err(group_err(&e, &what)); }
        return Ok((id, a));
    }
    let (bytes, mut a) = tokio::task::spawn_blocking(move || prepare(&src, &name, image)).await.map_err(|_| format!("{what}."))??;
    (a.fid, a.chunks) = db.upload(&t, &bytes, on).await.map_err(|e| group_err(&e, &what))?;
    let id = new_id();
    db.send(&t, &id, &caption, Some(&a)).await.map_err(|e| group_err(&e, &what))?;
    Ok((id, a))
}

impl Chat {
    /// Altura do rodapé: bandeja dos anexos e campo de escrever.
    pub(super) fn foot(&self, ui: &mut Ui, k: &Talk, w: f32) -> f32 { (text_h(ui, k, w) + 24.0).max(46.0) + 12.0 + if k.tray.is_empty() { 0.0 } else { TRAY + 8.0 } }
    pub(super) fn compose(&mut self, c: &mut Core, ui: &mut Ui, k: &mut Talk, r: Rect) {
        let t = ui.th;
        let key = id(("campo", &k.t));
        let th = text_h(ui, k, r.w);
        let mut r = r.pad(12.0, 0.0, 12.0, 12.0);
        if !k.tray.is_empty() { let a = r.top(TRAY); self.tray(c, ui, k, a); r.top(8.0); }
        if std::mem::take(&mut c.focus_chat) { ui.focus_on(key, &k.text, false); }
        // Começou a escrever (ou colou) sem clicar no campo: vai para ele.
        let writing = !ui.inp.text.is_empty() || ui.inp.key.is_some_and(|x| x.ctrl && x.vk == VK_V.0);
        if writing && ui.focus == 0 && !ui.blocked() && c.ask.is_none() && c.menu.is_none() && c.card.is_none() { ui.focus_on(key, &k.text, false); }
        self.pop_input(ui, k, key);
        ui.g.fill(r, 12.0, t.panel3);
        if ui.focus == key { ui.g.halo(r, 12.0, 1.0, t.line2); }
        let b = rect(r.x + 6.0, r.b() - 40.0, 34.0, 34.0);
        if ui.icon_button(id("anexar"), b, "attach", 22.0, t.muted, t.text, t.hover(), 8.0, "Enviar imagem ou arquivo (até 1 GB)\nTambém dá para colar ou arrastar").click { self.choose(c); }
        let hint = match &k.t { Target::Channel { cid, .. } => format!("Conversar em #{}", c.channel(cid).map_or("", |c| &c.name)), Target::Dm(d) => format!("Conversar com @{}", self.other(c, d).1) };
        let e = ui.edit(key, r.pad(44.0, 0.0, 0.0, 0.0), rect(r.x + 46.0, r.cy() - th / 2.0, r.w - 60.0, th), &mut k.text, &EditOpt { font: BODY, hint: &hint, max: 2000, multi: true, label: "Mensagem", ..Default::default() });
        match e.paste {
            Some(Paste::Files(l)) => c.then(move |sp, _| sp.chat.add(&mut sp.c, l)),
            Some(Paste::Image(b)) => { let i = Item { id: serial(), size: b.len() as u64, src: Src::Bytes(Arc::new(b)), name: "imagem.png".into(), image: true, state: State::Ready }; self.put(c, k, vec![i]); }
            _ => {}
        }
        if e.changed || ui.inp.press { self.pop.shut = false; }
        if e.enter { self.submit(c, ui, k); }
        self.pop_list(c, ui, k, key, e.focus, r);
    }

    // ---------------- menções ----------------
    /// Teclas e cliques da lista, antes de o campo de texto ver.
    fn pop_input(&mut self, ui: &mut Ui, k: &mut Talk, key: Id) {
        let n = self.pop.list.len();
        if n == 0 { return; }
        if ui.inp.press && ui.hot == id("menções") { ui.focus = key; }   // clicou na borda da lista: continua escrevendo
        let chosen = if ui.inp.press { (0..n).find(|i| ui.hot == id(("menção", *i))) }
            else if ui.focus != key { None }
            else if ui.key(VK_DOWN) { self.pop.sel = (self.pop.sel + 1) % n; None }
            else if ui.key(VK_UP) { self.pop.sel = (self.pop.sel + n - 1) % n; None }
            else if ui.key(VK_RETURN) || ui.key(VK_TAB) { Some(self.pop.sel) } else { None };
        let Some(nick) = chosen.and_then(|i| self.pop.list.get(i)).cloned() else { return };
        let (at, caret) = (self.pop.at, ui.caret_of(key));
        let (Some(before), Some(after)) = (k.text.get(..at), k.text.get(caret..)) else { return };
        let head = format!("{before}@{} ", nick.name);
        k.text = format!("{head}{}", after.strip_prefix(' ').unwrap_or(after));
        ui.focus_on(key, &k.text, false);
        ui.set_caret(key, head.len());
        self.pop.close();
    }
    fn pop_list(&mut self, c: &mut Core, ui: &mut Ui, k: &Talk, key: Id, focus: bool, r: Rect) {
        let q = if focus && !self.pop.shut && !self.nicks.is_empty() { text::query(&k.text, ui.caret_of(key)) } else { None };
        let mut l: Vec<Nick> = vec![];
        if let Some((at, q)) = q {
            l = self.nicks.iter().filter(|n| n.uid != c.uid() && n.low.starts_with(&q)).cloned().collect();
            l.sort_by(|a, b| a.low.cmp(&b.low));
            l.truncate(8);
            self.pop.at = at;
        }
        self.pop.sel = self.pop.list.get(self.pop.sel).and_then(|o| l.iter().position(|n| n.uid == o.uid)).unwrap_or(0);
        self.pop.list = l;
        if self.pop.list.is_empty() { return; }
        let t = ui.th;
        let h = 12.0 + 28.0 + self.pop.list.len() as f32 * 36.0;
        let b = rect(r.x, r.y - 6.0 - h, r.w, h);
        still(ui, id("menções"), b);
        kit::float(ui, b, 12.0, t.line2);
        let mut b = b.inset(6.0);
        ui.label(b.top(28.0).pad(8.0, 0.0, 8.0, 2.0), "Membros", txt(12.5).w(600), t.muted);
        for (i, n) in self.pop.list.iter().enumerate() {
            let q = b.top(36.0);
            let p = ui.hit_as(id(("menção", i)), q, &format!("marcar {}", n.name));
            ui.hand(&p);
            if i == self.pop.sel || p.hover { ui.g.fill(q, 8.0, t.text.a(0.10)); }
            kit::avatar(c, ui, &n.uid, &n.name, rect(q.x + 8.0, q.cy() - 13.0, 26.0, 26.0));
            ui.label(q.pad(44.0, 0.0, 8.0, 0.0), &n.name, txt(14.0), t.text);
        }
    }

    // ---------------- anexos esperando ----------------
    fn choose(&mut self, c: &mut Core) {
        // Nos testes nada de janela do Windows: a lista vem de um arquivo de texto, um caminho por linha ("!" = mostra a faixa de soltar).
        #[cfg(feature = "teste")]
        if c.quiet {
            let l = std::env::var("SP_ANEXOS").ok().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
            if l.trim() == "!" { self.zone.over.set(!self.zone.over.get()); return; }
            let l = l.lines().map(str::trim).filter(|l| !l.is_empty()).map(PathBuf::from).collect();
            return c.then(move |sp, _| sp.chat.add(&mut sp.c, l));
        }
        c.pick("Escolher arquivos", &[("Todos os arquivos", "*.*")], true, |sp, _, l| sp.chat.add(&mut sp.c, l));
    }
    /// Confere os arquivos em outra thread (podem estar numa pasta de rede) e põe na bandeja da conversa aberta.
    fn add(&mut self, c: &mut Core, files: Vec<PathBuf>) {
        let Some(t) = self.now.as_ref().map(|k| k.t.clone()) else { return };
        c.go(async move { tokio::task::spawn_blocking(move || files.into_iter().take(MOST + 1).map(look).collect::<Vec<_>>()).await.unwrap_or_default() }, move |sp, _, l| {
            let Some(mut k) = sp.chat.now.take() else { return };
            if k.t == t { sp.chat.put(&mut sp.c, &mut k, l); }
            sp.chat.now = Some(k);
        });
    }
    fn put(&mut self, c: &mut Core, k: &mut Talk, l: Vec<Item>) {
        for i in l {
            if k.tray.len() >= MOST { c.toast(format!("Dá para mandar até {MOST} anexos de uma vez."), Tone::Warn); break; }
            if i.size == 0 { c.toast_for(format!("“{}” está vazio ou é uma pasta. Para mandar uma pasta, compacte em .zip.", i.name), Tone::Warn, 6000); continue; }
            if i.size > big::MAX { c.toast_for(too_big(&i.name, i.size), Tone::Err, 6000); continue; }
            k.tray.push(i);
        }
        c.focus_chat = true;
    }
    fn tray(&mut self, c: &mut Core, ui: &mut Ui, k: &mut Talk, r: Rect) {
        let t = ui.th;
        ui.g.fill(r, 12.0, t.panel2);
        let max = (k.tray.len() as f32 * 160.0 - 10.0 - (r.w - 24.0)).max(0.0);
        let mut x = *ui.mem::<f32>(id("bandeja"));
        if ui.over(r) && ui.inp.wheel != 0.0 && !ui.blocked() { x -= ui.inp.wheel * 100.0; ui.inp.wheel = 0.0; }
        x = x.clamp(0.0, max);
        *ui.mem::<f32>(id("bandeja")) = x;
        ui.g.clip(r);
        let mut out = None;
        for (n, i) in k.tray.iter().enumerate() {
            let b = rect(ui.g.snap(r.x + 12.0 + n as f32 * 160.0 - x), r.y + 12.0, 150.0, 147.0);
            if b.r() < r.x || b.x > r.r() { continue; }
            ui.g.fill(b, 10.0, t.panel3);
            let a = rect(b.x + 8.0, b.y + 8.0, 134.0, 84.0);
            ui.g.fill(a, 6.0, t.bg);
            let key = id(("prévia", i.id));
            match ui.g.img(key).filter(|_| i.image) {
                Some(p) => ui.g.image(&p, a, 6.0, Fit::Cover, 0),
                None => { if i.image && self.files.wants(ui, key) { let s = i.src.clone(); self.files.open(c, key, move || picture::decode(&s.read()?, 300)); } ui.g.icon("file", a.mid(30.0, 30.0), t.muted); }
            }
            let nr = rect(a.x, b.y + 98.0, a.w, 18.0);
            let w = ui.width(&i.name, txt(12.5));
            ui.label(nr, &i.name, txt(12.5), t.text);
            if w > nr.w { let p = ui.hit(id(("nome do anexo", i.id)), nr); if p.hover { ui.tip(&p, &wrap_tip(&i.name), Side::Above); } }
            let s = match i.state { State::Going(p) => format!("{} {:.0}%…", if i.big() { "Preparando" } else { "Enviando" }, p * 100.0), State::Bad => "Não foi — tente de novo".into(), _ => text::size(i.size) };
            ui.label(rect(a.x, b.y + 121.0, a.w, 17.0), &s, txt(12.0), if i.state == State::Bad { t.bad } else { t.muted });
            if i.big() { let p = ui.hit(id(("tamanho do anexo", i.id)), rect(a.x, b.y + 121.0, a.w, 17.0)); ui.tip(&p, "Vai direto do seu PC para o de quem baixar", Side::Above); }
            match i.state {
                State::Going(p) => { let q = rect(a.x, b.b() - 6.0, a.w, 3.0); let w = ui.ease(id(("barra do anexo", i.id)), q.w * p, 0.2); ui.g.fill(q, 1.5, t.line2); ui.g.fill(rect(q.x, q.y, w, q.h), 1.5, t.text); }
                State::Wait => {}
                _ => {
                    let q = rect(b.r() - 16.0, b.y - 8.0, 24.0, 24.0);
                    let p = ui.hit_as(id(("tirar anexo", i.id)), q, "Tirar");
                    ui.hand(&p);
                    ui.g.fill(q, 12.0, if p.hover { t.line2.mix(t.text, 0.2) } else { t.line2 });
                    ui.g.icon("close", q.mid(13.0, 13.0), t.text);
                    ui.tip(&p, "Tirar", Side::Above);
                    if p.click { out = Some((n, key)); }
                }
            }
        }
        ui.g.unclip();
        if let Some((n, key)) = out { k.tray.remove(n); ui.g.unload(key); }
    }
    /// A faixa "Solte para enviar", por cima da conversa inteira.
    pub(super) fn drop_hint(&mut self, c: &Core, ui: &mut Ui, r: Rect) {
        if !std::mem::replace(&mut self.zone.tried, true) {
            let (ok, over, bus) = (self.zone.ok.clone(), self.zone.over.clone(), c.bus.clone());
            let show = move |on: bool| if over.replace(on) != on { bus.send(|_, _| {}); };
            let bus = c.bus.clone();
            self.zone.z = os::drop_zone(c.hwnd, Box::new(move |d| match d {
                Drag::Over(_, _, has) => { let yes = has && ok.get(); show(yes); yes }
                Drag::Leave => { show(false); false }
                Drag::Drop(_, _, l) => { show(false); bus.send(move |sp, _| sp.chat.add(&mut sp.c, l)); true }
            }));
        }
        if !self.zone.over.get() { return; }
        let (t, r) = (ui.th, r.inset(8.0));
        ui.g.fill(r, 12.0, t.panel.a(0.92));
        ui.g.dash(r, 12.0, 2.0, t.line2);
        let b = r.mid(r.w - 32.0, 96.0);
        ui.g.icon("download", rect(b.cx() - 20.0, b.y, 40.0, 40.0), t.muted);
        ui.label_mid(rect(b.x, b.y + 46.0, b.w, 26.0), "Solte para enviar no chat", head(20.0).lh(1.3), t.text);
        ui.label_mid(rect(b.x, b.y + 75.0, b.w, 21.0), "Imagens e arquivos de até 1 GB", BODY, t.muted);
    }

    // ---------------- mandar ----------------
    fn submit(&mut self, c: &mut Core, ui: &mut Ui, k: &mut Talk) {
        if k.sending || k.text.trim().is_empty() && k.tray.is_empty() { return; }
        let raw = std::mem::take(&mut k.text);
        (k.end, k.tall) = (true, 0.0);   // quem manda vai para o fim da conversa
        self.pop.close();
        ui.moving = true;
        if !k.tray.is_empty() {   // com anexos: um por mensagem; a legenda vai com o primeiro
            k.sending = true;
            for i in &mut k.tray { i.state = State::Wait; }
            let t = k.t.clone();
            return c.then(move |sp, ui| sp.chat.next(&mut sp.c, ui, t, raw));
        }
        let (id, text) = (new_id(), Db::clean_text(&raw));
        k.sent.push(Rc::new(Msg { id: id.clone(), uid: c.uid().into(), name: c.nick().into(), text, at: now_ms(), att: None, reacts: vec![], pending: true, doc: None }));
        k.dirty = true;
        let (db, t, bus, epoch) = (c.db.clone(), k.t.clone(), c.bus.clone(), c.epoch);
        self.line.push(async move { let r = db.send(&t, &id, &raw, None).await; bus.send(move |sp, ui| if sp.c.epoch == epoch { sp.chat.posted(&mut sp.c, ui, t, id, raw, r) }); });
    }
    /// O banco respondeu: a mensagem foi, ou volta para o campo.
    fn posted(&mut self, c: &mut Core, ui: &mut Ui, t: Target, mid: String, raw: String, r: Res<()>) {
        let Some(k) = self.find(&t) else { return };
        k.dirty = true;
        match r {
            Ok(()) => {
                for m in k.sent.iter_mut().filter(|m| m.id == mid) { Rc::make_mut(m).pending = false; }
                self.call(c, &t, &raw);
                self.tidy(c, t, mid);
            }
            Err(e) => {
                k.sent.retain(|m| m.id != mid);
                if k.text.is_empty() { let key = id(("campo", &k.t)); k.text = raw; ui.set_caret(key, k.text.len()); }
                c.toast(group_err(&e, "Não consegui mandar a mensagem"), Tone::Err);
            }
        }
    }
    /// Já chegou no banco: se não aparecer na lista ao vivo (alguém apagou na mesma hora), some daqui também.
    fn tidy(&self, c: &Core, t: Target, mid: String) { c.go(async { tokio::time::sleep(Duration::from_secs(15)).await }, move |sp, _, ()| if let Some(k) = sp.chat.find(&t) { k.sent.retain(|m| m.id != mid); k.dirty = true; }); }
    /// Manda o próximo anexo da fila (ou termina, devolvendo a legenda que não foi).
    fn next(&mut self, c: &mut Core, ui: &mut Ui, t: Target, caption: String) {
        let Some(k) = self.find(&t) else { return };
        let Some(i) = k.tray.iter_mut().find(|i| i.state == State::Wait) else {
            k.sending = false;
            if !caption.trim().is_empty() && k.text.is_empty() { let key = id(("campo", &k.t)); k.text = caption; ui.set_caret(key, k.text.len()); }
            return;
        };
        i.state = State::Going(0.0);
        let (n, src, name, image) = (i.id, i.src.clone(), i.name.clone(), i.image);
        let (db, bus, t2, t3, cap) = (c.db.clone(), c.bus.clone(), t.clone(), t.clone(), caption.clone());
        let on = move |p: f32| { let t = t3.clone(); bus.send(move |sp, _| if let Some(i) = sp.chat.find(&t).and_then(|k| k.tray.iter_mut().find(|i| i.id == n)) { i.state = State::Going(p); }) };
        c.go(carry(db, c.big.clone(), t2, src, name, image, cap, on), move |sp, ui, r| {
            let Some(k) = sp.chat.find(&t) else { return };
            let left = match r {
                Ok((mid, a)) => {
                    k.tray.retain(|i| i.id != n);
                    ui.g.unload(id(("prévia", n)));
                    if k.live.iter().all(|m| m.id != mid) { k.sent.push(Rc::new(Msg { id: mid.clone(), uid: sp.c.uid().into(), name: sp.c.nick().into(), text: Db::clean_text(&caption), at: now_ms(), att: Some(a), reacts: vec![], pending: false, doc: None })); }
                    k.dirty = true;
                    sp.chat.call(&sp.c, &t, &caption);
                    sp.chat.tidy(&sp.c, t.clone(), mid);
                    String::new()
                }
                Err(e) => { for i in k.tray.iter_mut().filter(|i| i.id == n) { i.state = State::Bad; } sp.c.toast_for(e, Tone::Err, 6000); caption }
            };
            sp.chat.next(&mut sp.c, ui, t, left);
        });
    }
    /// Mandei uma mensagem num canal: avisa quem eu marquei.
    fn call(&self, c: &Core, t: &Target, text: &str) {
        let Target::Channel { gid, cid } = t else { return };
        let Some(g) = c.group(gid) else { return };
        let nicks = text::nicks(&g.names);
        let uids: Vec<String> = text::mentions(text, &nicks).into_iter().map(|x| nicks[x.2].uid.clone()).filter(|u| u != c.uid()).collect();
        if uids.is_empty() { return; }
        let (db, gid, cid, text) = (c.db.clone(), gid.clone(), cid.clone(), text.to_string());
        let ch = c.channel(&cid).map_or("canal".to_string(), |c| c.name.clone());
        c.fire("menções", async move { db.ping(&gid, &cid, &ch, &text, &uids).await });
    }
}

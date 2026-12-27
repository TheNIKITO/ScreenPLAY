//! Configurações: perfil, transmissão, sons, cores e sobre.
use super::*;
use super::dialogs::{Item, Menu};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Tab { Profile, General, Stream, Sounds, Look, About }
const TABS: [(Tab, &str, &str); 6] = [(Tab::Profile, "person", "Perfil"), (Tab::General, "sliders", "Geral"), (Tab::Stream, "screen", "Transmissão"), (Tab::Sounds, "vol", "Sons"), (Tab::Look, "palette", "Personalizar"), (Tab::About, "info", "Sobre")];
pub const QUALITIES: [(&str, &str); 3] = [("720-30", "720p · 30 fps (internet fraca)"), ("1080-30", "1080p · 30 fps"), ("1080-60", "1080p · 60 fps (jogos e vídeos)")];
const EFFECTS: [(&str, &str); 7] = [("", "Nenhum"), ("fire", "Fogo"), ("bolt", "Raio"), ("water", "Água"), ("ice", "Gelo"), ("neon", "Neon"), ("rainbow", "Arco-íris")];

#[derive(Default)]
pub struct Settings {
    pub open: Option<Tab>,
    was: bool, tall: f32, /** inicia com o Windows? (lido do registro ao abrir a tela) */ auto: Option<(bool, bool)>,
    nick: String, nick_on: bool, nick_busy: bool,
    hex: Vec<String>, pick: Option<Pick>,
    net: Option<(String, u8)>, testing: bool,
}
/// Paleta aberta: qual cor, onde, e a cor como matiz, saturação e brilho.
struct Pick { n: usize, at: Rect, h: f32, s: f32, v: f32 }

impl Core {
    /// A qualidade guardada: "1080-30" → (altura, quadros por segundo).
    pub fn quality(&self) -> (u32, u32) { let q = self.prefs.str("qualidade"); QUALITIES.iter().find(|x| x.0 == q).unwrap_or(&QUALITIES[1]).0.split_once('-').map_or((1080, 30), |(h, f)| (h.parse().unwrap_or(1080), f.parse().unwrap_or(30))) }
}

/// Título e explicação à esquerda; devolve o lugar do controle, com `w` de largura, à direita.
fn row(ui: &mut Ui, b: &mut Rect, first: bool, title: &str, note: &str, color: Rgb, w: f32) -> Rect {
    let t = ui.th;
    let tw = b.w - if w > 0.0 { w + 20.0 } else { 0.0 };
    let f = txt(13.0).lh(1.45);
    let nh = if note.is_empty() { 0.0 } else { ui.edit_height(note, f, tw) + 2.0 };
    let r = b.top((21.0 + nh + 24.0).max(62.0));
    if !first { ui.g.fill(rect(r.x, ui.g.snap(r.y), r.w, 1.0), 0.0, t.line); }
    let y = r.cy() - (21.0 + nh) / 2.0;
    ui.label(rect(r.x, y, tw, 21.0), title, txt(14.5).w(600), t.text);
    if nh > 0.0 { ui.para(rect(r.x, y + 23.0, tw, nh), note, f, color); }
    rect(r.r() - w, r.y, w, r.h)
}
fn sub(ui: &mut Ui, b: &mut Rect, gap: f32, text: &str) { b.top(gap); let c = ui.th.text; ui.label(b.top(21.0), text, head(16.0).lh(1.3), c); b.top(6.0); }
fn lead(ui: &mut Ui, b: &mut Rect, text: &str) { let f = txt(13.5); let h = ui.edit_height(text, f, b.w); let r = b.top(h); let c = ui.th.muted; ui.para(r, text, f, c); b.top(10.0); }
fn title(ui: &mut Ui, b: &mut Rect, text: &str) { let c = ui.th.text; ui.label(b.top(30.0), text, head(24.0).lh(1.25), c); b.top(6.0); }
/// Botão encostado à direita da área do controle.
fn at_end(ui: &mut Ui, r: Rect, key: &str, text: &str, kind: Btn, o: BtnOpt) -> bool { let w = ui.button_w(text, o, 15.0); ui.button(id(("ajuste", key)), rect(r.r() - w, r.cy() - 19.0, w, 38.0), text, kind, o).click }

impl Settings {
    pub fn show(&mut self, t: Tab) { self.open = Some(t); }
    pub fn draw(&mut self, c: &mut Core, ui: &mut Ui) {
        let Some(tab) = self.open.filter(|_| c.gate == Gate::In) else {
            if std::mem::take(&mut self.was) { self.pick = None; if self.nick_on { self.nick_on = false; self.rename(c); } }
            return;
        };
        if !self.was { self.was = true; self.nick = c.nick().into(); self.nick_on = false; self.auto = None; if !self.testing { self.net = None; } }
        let t = ui.th;
        let (r, out) = kit::modal(ui, id("ajustes"), 980.0, 680.0);
        if out && self.pick.is_none() { self.open = None; return; }
        let mut b = r;
        let mut nav = b.left(214.0);
        ui.g.clip(nav);
        ui.g.fill(rect(nav.x, nav.y, nav.w + 30.0, nav.h), 18.0, t.bg);
        ui.g.unclip();
        nav = nav.pad(10.0, 20.0, 10.0, 0.0);
        ui.label(nav.top(37.0).pad(12.0, 0.0, 0.0, 14.0), "Configurações", head(19.0).lh(1.2), t.text);
        for (k, icon, name) in TABS {
            let q = nav.top(38.0);
            nav.top(2.0);
            let p = ui.hit_as(id(("aba", k)), q, name);
            ui.hand(&p);
            let on = k == tab;
            if on || p.hover { ui.g.fill(q, 9.0, if on { t.panel3 } else { t.hover() }); }
            let c = if on || p.hover { t.text } else { t.muted };
            ui.g.icon(icon, rect(q.x + 12.0, q.cy() - 9.0, 18.0, 18.0), c);
            ui.label(q.pad(41.0, 0.0, 8.0, 0.0), name, txt(14.5).w(600), c);
            if p.click { self.open = Some(k); self.pick = None; }
        }
        let view = b.pad(0.0, 1.0, 1.0, 1.0);
        let key = id(("ajustes", tab));
        let y = ui.scroll(key, view, self.tall);
        let top = view.y - y;
        let mut b = rect(view.x + 30.0, top + 22.0, view.w - 60.0, 1e5);
        match tab {
            Tab::Profile => self.profile(c, ui, &mut b),
            Tab::General => self.general(c, ui, &mut b),
            Tab::Stream => self.stream(c, ui, &mut b),
            Tab::Sounds => self.sounds(c, ui, &mut b),
            Tab::Look => self.look(c, ui, &mut b),
            Tab::About => self.about(c, ui, &mut b),
        }
        let tall = b.y - top + 30.0;
        if (tall - self.tall).abs() > 0.5 { self.tall = tall; ui.moving = true; }
        ui.scrolled(key, view);
        if ui.icon_button(id("fechar ajustes"), rect(r.r() - 52.0, r.y + 16.0, 36.0, 36.0), "close", 18.0, t.muted, t.text, t.panel3, 9.0, "Fechar (Esc)").click { self.open = None; }
        self.palette(c, ui);
    }

    // ---------------- perfil ----------------
    fn profile(&mut self, c: &mut Core, ui: &mut Ui, b: &mut Rect) {
        let t = ui.th;
        let (uid, nick, mail) = (c.uid().to_string(), c.nick().to_string(), c.me.as_ref().map_or(String::new(), |m| m.email.clone()));
        let me = c.who(&uid);
        title(ui, b, "Perfil");
        lead(ui, b, "É assim que seus amigos te veem no chat, nas salas e nos grupos.");
        b.top(4.0);
        let card = b.top(120.0);
        ui.g.fill(card, 14.0, t.panel2);
        let av = rect(card.x + 18.0, card.y + 18.0, 84.0, 84.0);
        let p = ui.hit_as(id("minha foto"), av, "Trocar foto de perfil");
        ui.hand(&p);
        kit::avatar(c, ui, &uid, &nick, av);
        if p.hover { ui.g.circle(av.cx(), av.cy(), 42.0, BLACK.a(0.35)); }
        ui.tip(&p, "Trocar foto de perfil", Side::Below);
        let w = card.w - 138.0;
        kit::name(c, ui, &uid, &nick, head(24.0).lh(1.25), av.r() + 18.0, card.cy() - 11.0, w, t.text);
        ui.label(rect(av.r() + 18.0, card.cy() + 7.0, w, 20.0), &mail, txt(13.0), t.muted);
        b.top(6.0);
        let has = !me.photo.url.is_empty();
        let q = row(ui, b, true, "Foto de perfil", "Uma imagem do seu PC (PNG, JPG, WEBP ou GIF). Ela é cortada em quadrado e reduzida.", t.muted, 214.0);
        let w = ui.button_w("Remover", BtnOpt::default(), 15.0);
        let rem = ui.button(id("tirar minha foto"), rect(q.r() - w, q.cy() - 19.0, w, 38.0), "Remover", Btn::Quiet, BtnOpt::default().off(!has)).click;
        let w2 = ui.button_w("Trocar foto", BtnOpt::default(), 15.0);
        let new = ui.button(id("trocar minha foto"), rect(q.r() - w - 8.0 - w2, q.cy() - 19.0, w2, 38.0), "Trocar foto", Btn::Normal, BtnOpt::default()).click;
        if new || p.click { c.pick_photo(|sp, _, url| sp.c.save_me(Some(url), None, "Foto de perfil atualizada!")); }
        if rem { c.save_me(Some(String::new()), None, "Foto removida."); }
        let q = row(ui, b, false, "Nome de usuário", "Como seus amigos te veem. Ninguém mais pode usar o mesmo.", t.muted, 270.0);
        let e = ui.field(id("meu nome"), rect(q.x, q.cy() - 20.0, q.w, 40.0), &mut self.nick, &EditOpt { max: 24, off: self.nick_busy, label: "Nome de usuário", ..Default::default() });
        if e.enter { ui.focus = 0; }
        if self.nick_on && !e.focus || e.enter { self.rename(c); }
        self.nick_on = e.focus && !e.enter;
        sub(ui, b, 24.0, "Efeito no nome");
        lead(ui, b, "Aparece animado no seu nome para todo mundo: no chat, nas salas e na lista de quem está transmitindo.");
        for (i, (key, label)) in EFFECTS.into_iter().enumerate() {
            let q = cell(b, i, EFFECTS.len(), 150.0, 10.0, 76.0);
            let p = ui.hit_as(id(("efeito", key)), q, label);
            ui.hand(&p);
            let on = me.fx == key;
            ui.g.fill(q, 11.0, if p.hover { t.panel3 } else { t.panel2 });
            if on { ui.g.halo(q, 11.0, 2.0, t.accent); }
            kit::effect(ui, key, &nick, txt(16.0).w(600), q.x + 14.0, q.y + 26.0, q.w - 28.0, t.text);
            ui.label(rect(q.x + 14.0, q.y + 45.0, q.w - 28.0, 19.0), label, txt(12.5), t.muted);
            if p.click && !on { c.save_me(None, Some(key.into()), &if key.is_empty() { "Seu nome voltou ao normal.".to_string() } else { format!("Efeito “{label}” no seu nome!") }); }
        }
        b.top(10.0);
        let q = row(ui, b, true, "Conta", &mail, t.muted, 150.0);
        if at_end(ui, q, "sair", "Sair da conta", Btn::Quiet, BtnOpt::default()) { c.then(|sp, _| sp.sign_out()); }
    }
    /// Trocar o nick: reserva o novo (tem que estar livre) e vale na hora, inclusive dentro da sala.
    fn rename(&mut self, c: &mut Core) {
        let nick = self.nick.trim().to_string();
        if self.nick_busy || nick == c.nick() { return; }
        if let Err(e) = crate::data::check_nick(&nick) { c.toast(login::auth_err(&e), Tone::Err); self.nick = c.nick().into(); return; }
        self.nick_busy = true;
        let db = c.db.clone();
        c.go(async move { db.set_nick(&nick).await }, |sp, _, r| {
            sp.settings.nick_busy = false;
            match r {
                Ok(me) => {
                    sp.c.toast(format!("Usuário alterado para {}", me.nick), Tone::Info);
                    sp.c.me = Some(me);
                    sp.c.sync_names();
                    if let Some(r) = &sp.c.room { r.room.renamed(); }
                }
                Err(e) => sp.c.toast(login::auth_err(&e), Tone::Err),
            }
            sp.settings.nick = sp.c.nick().into();
        });
    }

    // ---------------- geral, transmissão e sons ----------------
    fn general(&mut self, c: &mut Core, ui: &mut Ui, b: &mut Rect) {
        let m = ui.th.muted;
        title(ui, b, "Geral");
        let on = c.prefs.flag("membros", true);
        let q = row(ui, b, true, "Lista de membros", "Mostra quem é do grupo na coluna da direita.", m, 44.0);
        if ui.switch(id("ver membros"), q.x, q.cy(), on, false, "Lista de membros") { c.prefs.set("membros", !on); }
        let can = crate::setup::installed();
        let on = can && self.auto.get_or_insert_with(crate::setup::auto_start).0;
        let small = c.prefs.flag("abrir.minimizado", false);
        let q = row(ui, b, false, "Iniciar junto com o Windows", if can { "O ScreenPLAY abre sozinho quando você liga o PC." } else { "Disponível no ScreenPLAY instalado." }, m, 44.0);
        if ui.switch(id("iniciar"), q.x, q.cy(), on, !can, "Iniciar junto com o Windows") { crate::setup::set_auto_start(!on, small); self.auto = None; }
        let q = row(ui, b, false, "Abrir minimizado", "Quando iniciar com o Windows, já abre minimizado na barra de tarefas.", m, 44.0);
        if ui.switch(id("abrir minimizado"), q.x, q.cy(), small, !can || !on, "Abrir minimizado") { c.prefs.set("abrir.minimizado", !small); crate::setup::set_auto_start(on, !small); self.auto = None; }
        let on = c.prefs.flag("previa", true);
        let q = row(ui, b, false, "Prévia de links no chat", "Mostra título e imagem dos links (YouTube, notícias…). Para isso o ScreenPLAY acessa o site do link.", m, 44.0);
        if ui.switch(id("previa"), q.x, q.cy(), on, false, "Prévia de links no chat") { c.prefs.set("previa", !on); }
        let on = c.prefs.flag("discord", true);
        let q = row(ui, b, false, "Status no Discord", "Mostra no seu perfil do Discord quando você está numa sala, transmitindo ou assistindo alguém.", m, 44.0);
        if ui.switch(id("discord"), q.x, q.cy(), on, false, "Status no Discord") { c.prefs.set("discord", !on); c.doing(); }
    }
    fn stream(&mut self, c: &mut Core, ui: &mut Ui, b: &mut Rect) {
        let t = ui.th;
        title(ui, b, "Transmissão");
        sub(ui, b, 18.0, "Quando você assiste");
        let on = c.prefs.flag("assistir.mudo", false);
        let q = row(ui, b, true, "Entrar sem som", "A transmissão do seu amigo abre totalmente muda. Para ouvir, é só clicar no botão de som dela.", t.muted, 44.0);
        if ui.switch(id("entrar mudo"), q.x, q.cy(), on, false, "Entrar sem som") { c.prefs.set("assistir.mudo", !on); }
        sub(ui, b, 24.0, "Quando você transmite");
        let q = row(ui, b, true, "Qualidade", "Com upload fraco, prefira 1080p · 30 fps ou 720p.", t.muted, 270.0);
        quality_select(c, ui, rect(q.x, q.cy() - 20.0, q.w, 40.0), "ajustes");
        let on = c.prefs.flag("som.pc", true);
        let q = row(ui, b, false, "Transmitir com som do PC", "Tela inteira: sem o Discord. Uma janela: só o som dela. Nunca o microfone.", t.muted, 44.0);
        if ui.switch(id("som do pc"), q.x, q.cy(), on, false, "Transmitir com som do PC") { c.prefs.set("som.pc", !on); }
        let q = row(ui, b, false, "Sua câmera no OBS", "Link para a “Fonte de navegador” do OBS. Mostra só a sua câmera enquanto você a transmite — funciona com o ScreenPLAY minimizado. A câmera dos amigos tem o mesmo botão na imagem deles.", t.muted, 110.0);
        if at_end(ui, q, "link da câmera", "Copiar link", Btn::Normal, BtnOpt::default()) { c.copy_link("eu", "sua"); }
        let (note, color) = match &self.net {
            _ if self.testing => ("Testando… (uns segundos)".to_string(), t.muted),
            Some((s, tone)) => (s.clone(), match tone { 0 => t.good, 1 => t.warn, _ => t.bad }),
            None => ("Confere se a sua internet fala direto com os amigos. Use quando alguém não conseguir entrar na sala (vocês dois).".into(), t.muted),
        };
        let q = row(ui, b, false, "Testar conexão", &note, color, 90.0);
        if at_end(ui, q, "testar rede", "Testar", Btn::Normal, BtnOpt::default().off(self.testing)) {
            self.testing = true;
            c.go(net_test(), |sp, _, r| { sp.settings.testing = false; sp.settings.net = Some(r); });
        }
    }
    fn sounds(&mut self, c: &mut Core, ui: &mut Ui, b: &mut Rect) {
        let t = ui.th;
        title(ui, b, "Sons");
        let v = c.prefs.num("som.avisos", 1.0) as f32;
        let wb = ui.button_w("Testar", SM, 13.0);
        let q = row(ui, b, true, "Volume dos avisos", "Alguém entrar ou sair, começar a transmitir, alguém assistir.", t.muted, 170.0 + 10.0 + 42.0 + 10.0 + wb);
        let s = rect(q.x, q.cy() - 10.0, 170.0, 20.0);
        if let Some(n) = ui.slider(id("volume dos avisos"), s, v, t.accent, "Volume dos avisos") { c.prefs.set("som.avisos", ((n * 20.0).round() / 20.0) as f64); }
        if ui.inp.release && ui.active == id("volume dos avisos") { c.sfx(Sfx::Join); }
        ui.label_end(rect(s.r() + 10.0, q.y, 42.0, q.h), &format!("{:.0}%", c.prefs.num("som.avisos", 1.0) * 100.0), txt(14.5), t.muted);
        if ui.button(id("testar som"), rect(q.r() - wb, q.cy() - 16.0, wb, 32.0), "Testar", Btn::Normal, SM).click { c.sfx(Sfx::Live); }
    }

    // ---------------- cores ----------------
    fn look(&mut self, c: &mut Core, ui: &mut Ui, b: &mut Rect) {
        let t = ui.th;
        title(ui, b, "Personalizar ScreenPLAY");
        lead(ui, b, "Escolha um tema pronto ou mude cada cor — a mudança aparece na hora. Vale só para o seu ScreenPLAY.");
        sub(ui, b, 4.0, "Temas prontos");
        for (i, (name, colors)) in prefs::PRESETS.iter().enumerate() {
            let q = cell(b, i, prefs::PRESETS.len(), 140.0, 10.0, 80.0);
            let p = ui.hit_as(id(("tema", i)), q, name);
            ui.hand(&p);
            let its = prefs::of(colors.map(hex));
            ui.g.fill(q, 11.0, if p.hover { t.panel3 } else { t.panel2 });
            if its == t { ui.g.halo(q, 11.0, 2.0, t.accent); }
            let s = rect(q.x + 8.0, q.y + 8.0, q.w - 16.0, 36.0);
            let list = [its.bg, its.panel2, its.text, its.accent, its.live];
            let x: Vec<f32> = (0..6).map(|i| ui.g.snap(s.x + s.w / 5.0 * i as f32)).collect();
            // Só as pontas são redondas: as faixas das pontas são largas e as do meio cobrem a sobra.
            ui.g.fill(rect(x[0], s.y, x[2] - x[0], s.h), 6.0, list[0]);
            ui.g.fill(rect(x[3], s.y, x[5] - x[3], s.h), 6.0, list[4]);
            for i in 1..4 { ui.g.fill(rect(x[i], s.y, x[i + 1] - x[i], s.h), 0.0, list[i]); }
            ui.label(rect(q.x + 8.0, q.y + 50.0, q.w - 16.0, 24.0), name, txt(13.0).w(600), t.text);
            if p.click { c.prefs.set_theme(&its); ui.moving = true; }
        }
        sub(ui, b, 24.0, "Cores");
        let mut all = prefs::colors(&t);
        self.hex.resize(15, String::new());
        for (i, name) in prefs::COLORS.iter().enumerate() {
            let mut q = cell(b, i, 15, 260.0, 20.0, 38.0);
            let f = rect(q.right(88.0).x, q.y + 4.0, 88.0, 30.0);
            q.right(10.0);
            let s = rect(q.right(36.0).x, q.y + 4.0, 36.0, 30.0);
            ui.label(q, name, txt(13.5), t.text);
            let p = ui.hit_as(id(("cor", i)), s, "abrir a paleta");
            ui.hand(&p);
            ui.g.fill(s, 7.0, all[i]);
            ui.g.ring(s, 7.0, 1.0, if p.hover { t.text } else { t.line2 });
            if p.click { let [h, sat, v] = to_hsv(all[i]); self.pick = Some(Pick { n: i, at: s, h, s: sat, v }); }
            let k = id(("cor escrita", i));
            if ui.focus != k { self.hex[i] = prefs::show(all[i]); }
            let e = ui.field(k, f, &mut self.hex[i], &EditOpt { font: Font { face: Face::Mono, ..txt(12.5) }, max: 7, upper: true, label: name, ..Default::default() });
            if e.enter { ui.focus = 0; }
            if e.changed { if let Some(x) = prefs::parse(&self.hex[i]) { all[i] = x; c.prefs.set_theme(&prefs::of(all)); } }
        }
        b.top(16.0);
        let w = ui.button_w("Restaurar padrão", BtnOpt::default(), 15.0);
        let q = b.top(38.0);
        if ui.button(id("cores de fábrica"), rect(q.x, q.y, w, 38.0), "Restaurar padrão", Btn::Normal, BtnOpt::default()).click { c.prefs.set_theme(&prefs::of(prefs::PRESETS[0].1.map(hex))); c.toast("Cores voltaram ao padrão.", Tone::Info); }
    }
    /// Quadro para escolher a cor com o mouse.
    fn palette(&mut self, c: &mut Core, ui: &mut Ui) {
        let Some(mut p) = self.pick.take() else { return };
        let t = ui.th;
        let (w, h) = (236.0, 192.0);
        let y = if p.at.b() + 8.0 + h > ui.win.h - 8.0 { p.at.y - 8.0 - h } else { p.at.b() + 8.0 };
        let r = rect(ui.g.snap((p.at.r() - w).max(8.0)), ui.g.snap(y), w, h);
        if ui.block(id("fora da paleta"), ui.win).press { return; }
        ui.hit(id("paleta"), r);
        kit::float(ui, r, 12.0, t.line2);
        let mut b = r.inset(10.0);
        let sv = b.top(140.0);
        let a = ui.hit_as(id("paleta tom"), sv, "tom");
        b.top(14.0);
        let hue = b.top(18.0);
        let k = ui.hit_as(id("paleta matiz"), hue, "matiz");
        let (mx, my) = ui.mouse();
        let mut new = false;
        if a.down || a.press { p.s = ((mx - sv.x) / sv.w).clamp(0.0, 1.0); p.v = 1.0 - ((my - sv.y) / sv.h).clamp(0.0, 1.0); new = true; }
        if k.down || k.press { p.h = ((mx - hue.x) / hue.w).clamp(0.0, 0.9999); new = true; }
        ui.hand(&k);
        if a.hover || a.down { ui.cursor = Cursor::Arrow; }
        let now = hsv(p.h, p.s, p.v);
        ui.g.fill(sv, 7.0, hsv(p.h, 1.0, 1.0));
        ui.g.grad(sv, 7.0, &[(0.0, WHITE), (1.0, WHITE.a(0.0))], false);
        ui.g.grad(sv, 7.0, &[(0.0, BLACK.a(0.0)), (1.0, BLACK)], true);
        let (x, y) = (sv.x + sv.w * p.s, sv.y + sv.h * (1.0 - p.v));
        ui.g.circle(x, y, 7.5, BLACK.a(0.5));
        ui.g.circle(x, y, 6.5, WHITE);
        ui.g.circle(x, y, 4.5, now);
        let stops: Vec<(f32, Rgb)> = (0..7).map(|i| (i as f32 / 6.0, hsv(i as f32 / 6.0 % 1.0, 1.0, 1.0))).collect();
        ui.g.grad(rect(hue.x, hue.y + 3.0, hue.w, 12.0), 6.0, &stops, false);
        let x = hue.x + hue.w * p.h;
        ui.g.circle(x, hue.cy(), 9.5, BLACK.a(0.5));
        ui.g.circle(x, hue.cy(), 8.5, WHITE);
        ui.g.circle(x, hue.cy(), 6.0, hsv(p.h, 1.0, 1.0));
        if new { let mut all = prefs::colors(&t); all[p.n] = now; c.prefs.set_theme(&prefs::of(all)); }
        self.pick = Some(p);
    }

    // ---------------- sobre ----------------
    fn about(&mut self, c: &mut Core, ui: &mut Ui, b: &mut Rect) {
        let t = ui.th;
        title(ui, b, "Sobre");
        b.top(10.0);
        let q = b.top(72.0);
        kit::logo(ui, rect(q.x, q.y, 56.0, 56.0));
        kit::brand(ui, q.x + 70.0, q.y + 18.0, 24.0, t.muted, t.text);
        ui.label(rect(q.x + 70.0, q.y + 32.0, 500.0, 20.0), &format!("Versão {}", crate::setup::version()), txt(13.0), t.muted);
        use crate::update::State as Up;
        let v = crate::setup::version();
        let up = crate::update::state();
        let note = match &up {
            Up::Off if !crate::update::enabled() => "As atualizações automáticas só funcionam no ScreenPLAY instalado.".to_string(),
            Up::Off => "O ScreenPLAY se atualiza sozinho sempre que abre.".into(),
            Up::Checking => "Procurando…".into(),
            Up::Latest => format!("Você já está na versão mais nova ({v})."),
            Up::Loading(n, p) => format!("Baixando a versão {n}… {:.0}%", p * 100.0),
            Up::Ready(n) => format!("A versão {n} já foi baixada. Reinicie para usar, ou ela entra sozinha quando você fechar o ScreenPLAY."),
            Up::Failed => "Não consegui procurar agora. Confira sua internet e tente de novo.".into(),
        };
        let q = row(ui, b, true, "Atualizações", &note, t.muted, 190.0);
        let busy = matches!(up, Up::Checking | Up::Loading(..)) || !crate::update::enabled();
        if let Up::Ready(_) = up { if at_end(ui, q, "reiniciar", "Reiniciar agora", Btn::Primary, BtnOpt::default()) { dialogs::restart(c); } }
        else if at_end(ui, q, "procurar", "Procurar agora", Btn::Normal, BtnOpt::default().off(busy)) { crate::rt().spawn(crate::update::check()); }
        let q = row(ui, b, false, "Novidades", "O que mudou em cada versão.", t.muted, 150.0);
        if at_end(ui, q, "github", "Ver no GitHub", Btn::Normal, BtnOpt::default()) && !c.quiet { os::open_url("https://github.com/TheNIKITO/ScreenPLAY/releases"); }
    }
}

/// Escolher a qualidade: usado aqui e na janela de transmitir.
pub fn quality_select(c: &mut Core, ui: &mut Ui, r: Rect, place: &str) {
    let key = id(("qualidade", place));
    let q = c.prefs.str("qualidade").to_string();
    let cur = QUALITIES.iter().find(|x| x.0 == q).unwrap_or(&QUALITIES[1]);
    let open = c.menu.as_ref().is_some_and(|m| m.from == key);
    if kit::select(ui, key, r, cur.1, open, "Qualidade").click {
        let items = QUALITIES.iter().map(|x| Item { sel: x.0 == cur.0, ..Item::new(if x.0 == cur.0 { "check" } else { "" }, x.1, |sp, _| sp.c.prefs.set("qualidade", x.0)) }).collect();
        c.toggle_menu(Menu { items, at: (r.x, r.b() + 4.0), up: false, from: key, w: r.w });
    }
}
/// Quadradinho `i` de uma grade que se ajeita na largura (como o auto-fill da página). Na última célula, desce a área.
fn cell(b: &mut Rect, i: usize, n: usize, min: f32, gap: f32, h: f32) -> Rect {
    let cols = (((b.w + gap) / (min + gap)) as usize).max(1);
    let w = (b.w - gap * (cols - 1) as f32) / cols as f32;
    let vgap = gap.min(10.0) * if h < 40.0 { 0.0 } else { 1.0 };
    let r = rect(b.x + (i % cols) as f32 * (w + gap), b.y + (i / cols) as f32 * (h + vgap), w, h);
    if i + 1 == n { b.top((n.div_ceil(cols)) as f32 * (h + vgap) - vgap); }
    r
}
fn hsv(h: f32, s: f32, v: f32) -> Rgb { let f = |n: f32| { let k = (n + h * 6.0) % 6.0; v - v * s * k.min(4.0 - k).clamp(0.0, 1.0) }; Rgb(f(5.0), f(3.0), f(1.0), 1.0) }
fn to_hsv(c: Rgb) -> [f32; 3] {
    let (v, lo) = (c.0.max(c.1).max(c.2), c.0.min(c.1).min(c.2));
    let d = v - lo;
    let h = if d <= 0.0 { 0.0 } else if v == c.0 { ((c.1 - c.2) / d).rem_euclid(6.0) } else if v == c.1 { (c.2 - c.0) / d + 2.0 } else { (c.0 - c.1) / d + 4.0 };
    [h / 6.0, if v > 0.0 { d / v } else { 0.0 }, v]
}

/// Pergunta a dois servidores "qual é o meu endereço?" pela mesma porta: sem resposta não há conexão direta;
/// portas diferentes = internet que troca de porta a cada conversa (a mais difícil).
async fn net_test() -> (String, u8) {
    let Some((seen, help)) = crate::net::relay::test().await else { return ("Não consegui testar agora. Confira se o PC está na internet.".into(), 2) };
    let direct = match seen[..] {
        [] => "✗ Conexão direta: sua internet não respondeu",
        [a, b] if a.port() != b.port() => "△ Conexão direta: pode falhar com alguns amigos (sua internet troca de porta a cada conexão)",
        _ => "✓ Conexão direta: ok",
    };
    let relay = match &help { Ok(()) => "✓ Relé: funcionando (se a direta falhar, a imagem passa por ele)".to_string(), Err(e) => format!("✗ Relé: não funcionou ({e})") };
    (format!("{direct} · {relay}"), if help.is_ok() { 0 } else if seen.is_empty() { 2 } else { 1 })
}

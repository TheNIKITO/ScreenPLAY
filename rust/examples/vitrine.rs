//! Teste da interface: botões, campos, rolagem e emojis numa janela invisível. uso: SP_CTRL=porta vitrine
use screenplay::ui::*;
#[derive(Default)]
struct V { nome: String, texto: String, senha: String, liga: bool, vol: f32, n: u32 }
impl App for V {
    fn on(&mut self, ui: &mut Ui, e: WinEv) { if let WinEv::Close = e { ui.cmds.push(Cmd::Quit); } }
    fn frame(&mut self, ui: &mut Ui) {
        let mut all = ui.win;
        let bar = all.top(46.0);
        ui.caption(bar);
        ui.label(bar.pad(16.0, 0.0, 0.0, 0.0), "Vitrine — ScreenPLAY em Rust", head(18.0), ui.th.text);
        let a = all.inset(12.0);
        let panel = ui.th.panel;
        ui.g.fill(a, 14.0, panel);
        let mut r = a.inset(20.0);
        let mut row = r.top(38.0);
        for (i, (t, k)) in [("Normal", Btn::Normal), ("Principal", Btn::Primary), ("Transmitir", Btn::Live), ("Parar", Btn::LiveOn), ("Sair da conta", Btn::Quiet), ("Fantasma", Btn::Ghost)].into_iter().enumerate() {
            let o = if i == 2 { BtnOpt::default().ico("screen") } else { BtnOpt::default() };
            let w = ui.button_w(t, o, 15.0);
            if ui.button(id(("b", i)), row.left(w), t, k, o).click { self.n += 1; }
            row.left(8.0);
        }
        r.top(14.0);
        ui.field(id("nome"), r.top(40.0).left(340.0), &mut self.nome, &EditOpt { hint: "Seu nome", max: 20, ..Default::default() });
        r.top(10.0);
        ui.field(id("senha"), r.top(40.0).left(340.0), &mut self.senha, &EditOpt { hint: "Senha", secret: true, ..Default::default() });
        r.top(10.0);
        let h = ui.edit_height(&self.texto, txt(14.5), 420.0).clamp(21.0, 160.0);
        let box_ = r.top(h + 24.0).left(460.0);
        let c = ui.th.panel3;
        ui.g.fill(box_, 12.0, c);
        ui.edit(id("texto"), box_, rect(box_.x + 14.0, box_.y + 12.0, 420.0, h), &mut self.texto, &EditOpt { hint: "Conversar em #geral", multi: true, max: 2000, ..Default::default() });
        r.top(14.0);
        let mut row = r.top(30.0);
        if ui.switch(id("liga"), row.left(60.0).x, row.cy(), self.liga, false, "liga") { self.liga = !self.liga; }
        if let Some(v) = ui.slider(id("vol"), row.left(180.0), self.vol, WHITE, "volume") { self.vol = v; }
        row.left(20.0);
        let t = format!("cliques: {}  volume: {:.0}%", self.n, self.vol * 100.0);
        ui.label(row, &t, txt(14.5).w(600), ui.th.muted);
        r.top(10.0);
        let mut row = r.top(34.0);
        for n in ["hash", "screen", "door", "gear", "members", "attach", "send", "crown", "trash", "pencil", "smile", "vol", "mute", "fs", "split", "layout", "palette", "sliders"] {
            let b = row.left(34.0);
            ui.icon_button(id(("i", n)), b, n, 19.0, ui.th.muted, ui.th.text, ui.th.panel3, 8.0, n);
        }
        r.top(10.0);
        ui.label(r.top(40.0), "Emojis: 😂 🔥 👍 😮 ❤️ 🇧🇷 👨‍👩‍👧 — acentuação: ação, você, pão, É", txt(20.0), ui.th.text);
        ui.label(r.top(34.0), "Ninguém está transmitindo agora", head(21.0), ui.th.text);
        r.top(8.0);
        let view = r;
        let y = ui.scroll(id("lista"), view, 40.0 * 60.0);
        for i in 0..60 { let l = rect(view.x, view.y + i as f32 * 40.0 - y, view.w - 14.0, 38.0); if l.b() < view.y || l.y > view.b() { continue; } let p = ui.hit(id(("l", i)), l); if p.hover { let c = ui.th.hover(); ui.g.fill(l, 9.0, c); } ui.label(l.pad(12.0, 0.0, 0.0, 0.0), &format!("Linha {} da lista, com rolagem macia", i + 1), txt(14.5), ui.th.muted); }
        ui.scrolled(id("lista"), view);
    }
}
fn main() {
    run(WinCfg { title: "Vitrine", class: "ScreenPLAYVitrine", size: (1000.0, 760.0), min: (600.0, 400.0), hidden: std::env::var_os("TAV_HIDDEN").is_some(), minimized: false, maximized: false, icon: 0, again: 0 }, |_, _| Box::new(V { vol: 0.5, ..Default::default() })).unwrap();
}

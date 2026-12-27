//! Entrar, criar conta e escolher o usuário. O formulário fica dentro do monitor da marca.
use super::*;
use crate::data::check_nick;

#[derive(Default)]
pub struct Login { gate: Option<Gate>, nick: String, email: String, pass: String, pass2: String, msg: String, tone: u8, busy: bool, /** campo que ganha o cursor no próximo quadro */ go: &'static str }

pub fn auth_err(e: &Error) -> String {
    match e.code.as_str() {
        "auth/invalid-email" => "Esse e-mail não parece válido.",
        "auth/missing-email" => "Digite seu e-mail.",
        "auth/invalid-credential" | "auth/invalid-login-credentials" | "auth/wrong-password" | "auth/user-not-found" => "E-mail ou senha incorretos.",
        "auth/missing-password" => "Digite sua senha.",
        "auth/email-already-in-use" => "Já existe uma conta com esse e-mail. Use “Entrar” ou “Esqueci minha senha”.",
        "auth/weak-password" => "A senha precisa ter pelo menos 6 caracteres.",
        "auth/too-many-requests" => "Muitas tentativas seguidas. Espere um pouco e tente de novo.",
        "auth/network-request-failed" => "Sem conexão com a internet. Confira e tente de novo.",
        "auth/user-disabled" => "Essa conta foi desativada.",
        "auth/operation-not-allowed" | "auth/configuration-not-found" => "O login por e-mail ainda não foi ativado no Firebase.",
        "nick/invalid" => "O usuário precisa ter de 3 a 20 caracteres: letras, números, espaço, _ - .",
        "nick/taken" => "Esse usuário já tem dono. Escolha outro.",
        "permission-denied" => "O Firebase recusou salvar o usuário. Confira as regras do Firestore.",
        "not-found" => "O banco de dados (Firestore) ainda não foi criado no Firebase.",
        "unavailable" => "Não consegui acessar o banco de dados. Confira sua internet.",
        code => return format!("Não deu certo: {}", if code.is_empty() { "erro desconhecido" } else { code }),
    }.into()
}

impl Login {
    pub fn show(&mut self, g: Gate) {
        self.gate = Some(g);
        self.pass.clear();
        self.pass2.clear();
        (self.busy, self.go) = (false, if g == Gate::Login { "email" } else { "nick" });
        self.say("", 0);
    }
    fn say(&mut self, t: impl Into<String>, tone: u8) { self.msg = t.into(); self.tone = tone; }
    fn done(sp: &mut Sp, r: Res<Me>, hello: bool) {
        sp.login.busy = false;
        match r {
            Ok(me) => { if hello { sp.c.toast(format!("Conta criada! Bem-vindo, {} 👋", me.nick), Tone::Info); } sp.signed(Some(me)); }
            Err(e) => { sp.login.go = match e.code.as_str() { "nick/invalid" | "nick/taken" => "nick", "auth/invalid-email" | "auth/email-already-in-use" => "email", _ if sp.login.gate == Some(Gate::Nick) => "nick", _ => "senha" }; sp.login.say(auth_err(&e), 1); }
        }
    }
    /// Falta algo: diz o que é e põe o cursor lá.
    fn fix(&mut self, go: &'static str, t: impl Into<String>) { self.go = go; self.say(t, 1); }
    pub fn draw(&mut self, c: &mut Core, ui: &mut Ui) {
        let t = ui.th;
        ui.caption(rect(0.0, 0.0, ui.win.w, 46.0));
        let gate = self.gate.unwrap_or(Gate::Loading);
        let mh = if self.msg.is_empty() { 20.0 } else { ui.edit_height(&self.msg, txt(14.0), 336.0).max(20.0) };
        let form = match gate { Gate::Login => 20.0 + 26.0 + 2.0 + 21.0 + 16.0 + 76.0 * 2.0 + 46.0 + 14.0 + 20.0, Gate::Signup => 20.0 + 26.0 + 2.0 + 21.0 + 16.0 + 76.0 * 4.0 + 46.0 + 14.0 + 20.0, Gate::Nick => 20.0 + 26.0 + 2.0 + 42.0 + 16.0 + 76.0 + 46.0 + 14.0 + 20.0, _ => 88.0 };
        let (w, h) = (410.0f32.min(ui.win.w - 32.0), 18.0 + 52.0 + 34.0 + form + 12.0 + mh);
        let room = ui.win.pad(0.0, 52.0, 0.0, 60.0);
        let top = if h > room.h { let s = ui.scroll(id("rola a conta"), ui.win.pad(0.0, 46.0, 0.0, 0.0), h + 80.0); 52.0 - s } else { room.y + (room.h - h) / 2.0 };
        let r = rect(ui.g.snap((ui.win.w - w) / 2.0), ui.g.snap(top), w, h);
        // O monitor da marca: moldura clara, tela e pé.
        ui.g.fill(rect(r.cx() - 16.0, r.b(), 32.0, 30.0), 0.0, t.text);
        ui.g.fill(rect(r.cx() - 75.0, r.b() + 29.0, 150.0, 11.0), 5.0, t.text);
        ui.g.fill(r, 32.0, t.text);
        ui.g.fill(r.inset(9.0), 23.0, t.panel);
        let mut b = r.inset(9.0).pad(28.0, 26.0, 28.0, 26.0);
        let brand = b.top(34.0);
        kit::logo(ui, rect(brand.x, brand.y, 34.0, 34.0));
        kit::brand(ui, brand.x + 44.0, brand.cy(), 23.0, t.muted, t.text);
        if gate == Gate::Loading { let l = b.top(88.0); ui.spin(l.cx() - 58.0, l.cy() + 8.0, 11.0); ui.label(rect(l.cx() - 34.0, l.y + 8.0, 200.0, l.h), "Conectando…", txt(14.5), t.muted); }
        else { self.form(c, ui, &mut b, gate); }
        b.top(12.0);
        let color = match self.tone { 1 => t.bad, 2 => t.good, _ => t.muted };
        ui.para(b, &self.msg.clone(), txt(14.0), color);
        if h > room.h { ui.scrolled(id("rola a conta"), ui.win.pad(0.0, 46.0, 0.0, 0.0)); }
    }
    fn form(&mut self, c: &mut Core, ui: &mut Ui, b: &mut Rect, gate: Gate) {
        let t = ui.th;
        let (title, sub) = match gate { Gate::Login => ("Entrar", "Entre na sua conta do ScreenPLAY."), Gate::Signup => ("Criar conta", "É rapidinho, e só uma vez."), _ => ("Escolha seu usuário", "É como seus amigos te veem nas salas. Ninguém mais pode usar o mesmo.") };
        b.top(20.0);
        ui.label(b.top(26.0), title, head(22.0), t.text);
        b.top(2.0);
        let s = b.top(if gate == Gate::Nick { 42.0 } else { 21.0 });
        ui.para(s, sub, txt(14.5), t.muted);
        b.top(16.0);
        let mut enter = false;
        let base = EditOpt { off: self.busy, ..Default::default() };
        let go = if self.busy { "" } else { std::mem::take(&mut self.go) };
        let mut line = |ui: &mut Ui, key: &str, label, extra, v: &mut String, max, secret| {
            let k = id(("conta", key));
            if go == key { ui.focus_on(k, v, true); }
            enter |= kit::field(ui, k, b, label, extra, v, &EditOpt { max, secret, label, ..EditOpt { off: base.off, ..Default::default() } }).enter;
            b.top(12.0);
        };
        if gate == Gate::Nick || gate == Gate::Signup { line(ui, "nick", "Usuário", if gate == Gate::Signup { "· 3 a 20 caracteres, é como te veem nas salas" } else { "" }, &mut self.nick, 20, false); }
        if gate != Gate::Nick {
            line(ui, "email", "E-mail", "", &mut self.email, 200, false);
            line(ui, "senha", "Senha", if gate == Gate::Signup { "· mínimo 6 caracteres" } else { "" }, &mut self.pass, 200, true);
        }
        if gate == Gate::Signup { line(ui, "senha2", "Confirmar senha", "", &mut self.pass2, 200, true); }
        let text = match gate { Gate::Login => "Entrar", Gate::Signup => "Criar conta", _ => "Continuar" };
        enter |= ui.button(id("conta ok"), b.top(46.0), text, Btn::Primary, BIG.off(self.busy)).click;
        b.top(14.0);
        let l = b.top(20.0);
        let font = txt(13.5).w(600);
        match gate {
            Gate::Login => {
                let (a, d) = ("Esqueci minha senha", "Criar conta");
                let (wa, wd) = (ui.width(a, font), ui.width(d, font));
                let x = l.cx() - (wa + wd + 24.0) / 2.0;
                if ui.link(id("esqueci"), x, l.cy(), a, font).click && !self.busy { self.forgot(c); }
                ui.label_mid(rect(x + wa, l.y, 24.0, l.h), "·", font, t.faint);
                if ui.link(id("criar"), x + wa + 24.0, l.cy(), d, font).click && !self.busy { self.show(Gate::Signup); }
            }
            Gate::Signup => { let a = "Já tenho conta"; let w = ui.width(a, font); if ui.link(id("voltar"), l.cx() - w / 2.0, l.cy(), a, font).click && !self.busy { self.show(Gate::Login); } }
            _ => { let a = "Sair da conta"; let w = ui.width(a, font); if ui.link(id("sair da conta"), l.cx() - w / 2.0, l.cy(), a, font).click && !self.busy { c.then(|sp, _| sp.sign_out()); } }
        }
        if enter && !self.busy { self.submit(c, gate); }
    }
    fn submit(&mut self, c: &mut Core, gate: Gate) {
        let (db, nick, email, pass) = (c.db.clone(), self.nick.clone(), self.email.trim().to_string(), self.pass.clone());
        if gate != Gate::Login { if let Err(e) = check_nick(&nick) { return self.fix("nick", auth_err(&e)); } }
        if gate != Gate::Nick {
            if email.is_empty() { return self.fix("email", "Digite seu e-mail."); }
            if gate == Gate::Login && pass.is_empty() { return self.fix("senha", "Digite sua senha."); }
            if gate == Gate::Signup && pass.chars().count() < 6 { return self.fix("senha", "A senha precisa ter pelo menos 6 caracteres."); }
            if gate == Gate::Signup && pass != self.pass2 { return self.fix("senha2", "As duas senhas não são iguais."); }
        }
        self.busy = true;
        self.say(match gate { Gate::Login => "Entrando…", Gate::Signup => "Criando sua conta…", _ => "" }, 0);
        match gate {
            Gate::Login => c.go(async move { db.sign_in(&email, &pass).await }, |sp, _, r| Login::done(sp, r, false)),
            Gate::Signup => c.go(async move { db.sign_up(&nick, &email, &pass).await }, |sp, _, r| Login::done(sp, r, true)),
            _ => c.go(async move { db.set_nick(&nick).await }, |sp, _, r| Login::done(sp, r, false)),
        }
    }
    fn forgot(&mut self, c: &mut Core) {
        let email = self.email.trim().to_string();
        if email.is_empty() { return self.fix("email", "Digite seu e-mail no campo acima e clique de novo em “Esqueci minha senha”."); }
        self.busy = true;
        let auth = c.db.auth.clone();
        c.go(async move { auth.reset(&email).await }, |sp, _, r| {
            sp.login.busy = false;
            match r { Ok(()) => sp.login.say("Se existir uma conta com esse e-mail, mandamos um link pra criar uma senha nova. Olhe também o spam.", 2), Err(e) => sp.login.say(auth_err(&e), 1) }
        });
    }
}

//! Contas do Firebase por REST: entrar, criar conta, renovar a credencial. Guarda só o "refresh token", trancado
//! pelo Windows (DPAPI): outro usuário do PC ou outro PC não consegue abrir.
use super::{API_KEY, Error, Res, fail, fake, http, jwt};
use serde_json::{Value, json};
use std::{path::PathBuf, sync::{Arc, Mutex}, time::{Duration, Instant}};
use windows::Win32::{Foundation::{HLOCAL, LocalFree}, Security::Cryptography::*};

#[derive(Clone, Debug, PartialEq)]
pub struct Login { pub uid: String, pub email: String, pub name: String }
struct State { who: Login, refresh: String, id: String, until: Instant }
pub type OnLost = Arc<dyn Fn() + Send + Sync>;
pub struct Auth { s: Mutex<Option<State>>, one: tokio::sync::Mutex<()>, file: PathBuf, lost: Mutex<Option<OnLost>> }

fn api(what: &str) -> String {
    match fake() { Some((h, p, _)) => format!("http://{h}:{p}/identitytoolkit.googleapis.com/v1/accounts:{what}?key=teste"), None => format!("https://identitytoolkit.googleapis.com/v1/accounts:{what}?key={API_KEY}") }
}
/// Recado de erro do Google → código que o JavaScript usa.
fn code(msg: &str) -> &'static str {
    match msg.split([' ', ':']).next().unwrap_or("") {
        "INVALID_LOGIN_CREDENTIALS" | "INVALID_IDP_RESPONSE" => "auth/invalid-credential",
        "EMAIL_NOT_FOUND" | "USER_NOT_FOUND" => "auth/user-not-found",
        "INVALID_PASSWORD" => "auth/wrong-password",
        "INVALID_EMAIL" => "auth/invalid-email",
        "MISSING_EMAIL" => "auth/missing-email",
        "MISSING_PASSWORD" => "auth/missing-password",
        "EMAIL_EXISTS" => "auth/email-already-in-use",
        "WEAK_PASSWORD" => "auth/weak-password",
        "TOO_MANY_ATTEMPTS_TRY_LATER" | "RESET_PASSWORD_EXCEED_LIMIT" => "auth/too-many-requests",
        "USER_DISABLED" => "auth/user-disabled",
        "OPERATION_NOT_ALLOWED" => "auth/operation-not-allowed",
        "CONFIGURATION_NOT_FOUND" => "auth/configuration-not-found",
        "TOKEN_EXPIRED" | "INVALID_REFRESH_TOKEN" | "INVALID_ID_TOKEN" | "CREDENTIAL_TOO_OLD_LOGIN_AGAIN" => "auth/user-token-expired",
        _ => "auth/internal-error",
    }
}
async fn post(url: &str, body: &Value, headers: &[(&str, &str)]) -> Res<Value> {
    let r = http::post_json(url, body, headers).await.map_err(|e| Error::new("auth/network-request-failed", e.msg))?;
    let v = r.json();
    if r.status == 200 { return Ok(v); }
    let m = v["error"]["message"].as_str().unwrap_or("").to_string();
    if m.is_empty() && r.status >= 500 { return Err(Error::new("auth/network-request-failed", r.status)); }
    Err(Error::new(code(&m), m))
}

impl Auth {
    /// Abre com quem já tinha entrado (se tiver): `who()` já responde, mesmo sem internet.
    pub fn new(file: PathBuf) -> Arc<Auth> {
        let s = std::fs::read(&file).ok().and_then(|b| unlock(&b)).and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| {
            let g = |k: &str| v[k].as_str().map(String::from);
            Some(State { who: Login { uid: g("uid")?, email: g("email")?, name: g("name")? }, refresh: g("refresh").filter(|r| !r.is_empty())?, id: String::new(), until: Instant::now() })
        });
        Arc::new(Auth { s: Mutex::new(s), one: tokio::sync::Mutex::new(()), file, lost: Mutex::new(None) })
    }
    /// A conta deixou de valer (apagada, desativada, senha trocada em outro lugar): o app precisa voltar para a tela de entrar.
    pub fn on_lost(&self, f: OnLost) { *self.lost.lock().unwrap() = Some(f); }
    pub fn who(&self) -> Option<Login> { self.s.lock().unwrap().as_ref().map(|s| s.who.clone()) }
    pub fn uid(&self) -> Option<String> { self.s.lock().unwrap().as_ref().map(|s| s.who.uid.clone()) }

    fn save(&self) {
        let data = self.s.lock().unwrap().as_ref().map(|s| json!({ "uid": s.who.uid, "email": s.who.email, "name": s.who.name, "refresh": s.refresh }).to_string());
        match data.and_then(|d| lock(d.as_bytes())) {
            Some(b) => {   // grava ao lado e troca de uma vez: se faltar energia no meio, a conta antiga continua inteira
                if let Some(d) = self.file.parent() { let _ = std::fs::create_dir_all(d); }
                let new = self.file.with_extension("novo");
                if std::fs::write(&new, b).and_then(|_| std::fs::rename(&new, &self.file)).is_err() { crate::log("[conta] não consegui guardar a conta neste PC"); }
            }
            None => { let _ = std::fs::remove_file(&self.file); }
        }
    }
    /// `from` = de qual credencial esta é a renovação (se a pessoa saiu ou trocou de conta no meio, não vale mais).
    fn accept(&self, id: &str, refresh: &str, secs: u64, email: Option<&str>, from: Option<&str>) -> Res<Login> {
        let c = jwt::claims(id).ok_or_else(|| Error::new("auth/internal-error", "credencial estranha"))?;
        let uid = c["sub"].as_str().or(c["user_id"].as_str()).unwrap_or("").to_string();
        if uid.is_empty() || refresh.is_empty() { return fail("auth/internal-error"); }
        let mut g = self.s.lock().unwrap();
        if from.is_some_and(|f| g.as_ref().is_none_or(|s| s.refresh != f)) { return fail("auth/no-user"); }
        let old = g.take().map(|s| s.who);
        let who = Login { uid, email: email.or(c["email"].as_str()).map(String::from).or(old.map(|o| o.email)).unwrap_or_default(), name: c["name"].as_str().unwrap_or("").into() };
        *g = Some(State { who: who.clone(), refresh: refresh.into(), id: id.into(), until: Instant::now() + Duration::from_secs(secs) });
        drop(g);
        self.save();
        Ok(who)
    }
    fn accept_json(&self, v: &Value) -> Res<Login> {
        self.accept(v["idToken"].as_str().unwrap_or(""), v["refreshToken"].as_str().unwrap_or(""), v["expiresIn"].as_str().and_then(|s| s.parse().ok()).unwrap_or(3600), v["email"].as_str(), None)
    }

    pub async fn sign_in(&self, email: &str, pass: &str) -> Res<Login> {
        let v = post(&api("signInWithPassword"), &json!({ "email": email.trim(), "password": pass, "returnSecureToken": true, "clientType": "CLIENT_TYPE_WEB" }), &[]).await?;
        self.accept_json(&v)
    }
    pub async fn sign_up(&self, email: &str, pass: &str) -> Res<Login> {
        let v = post(&api("signUp"), &json!({ "email": email.trim(), "password": pass, "returnSecureToken": true, "clientType": "CLIENT_TYPE_WEB" }), &[]).await?;
        self.accept_json(&v)
    }
    pub async fn reset(&self, email: &str) -> Res<()> {
        post(&api("sendOobCode"), &json!({ "requestType": "PASSWORD_RESET", "email": email.trim(), "clientType": "CLIENT_TYPE_WEB" }), &[("X-Firebase-Locale", "pt-BR")]).await.map(|_| ())
    }
    /// Nome da conta (vai dentro da credencial). Já volta com uma credencial nova, que leva o nome.
    pub async fn rename(&self, name: &str) -> Res<()> {
        let id = self.token().await?;
        post(&api("update"), &json!({ "idToken": id, "displayName": name, "returnSecureToken": true }), &[]).await?;
        if let Some(s) = self.s.lock().unwrap().as_mut() { s.who.name = name.into(); }
        self.refresh().await.map(|_| ())
    }
    pub async fn delete(&self) -> Res<()> {
        let id = self.token().await?;
        post(&api("delete"), &json!({ "idToken": id }), &[]).await?;
        self.sign_out();
        Ok(())
    }
    pub fn sign_out(&self) { *self.s.lock().unwrap() = None; self.save(); }

    /// Credencial válida por pelo menos 5 minutos (renova se precisar).
    pub async fn token(&self) -> Res<String> { self.ready(Duration::from_secs(300)).await }
    pub async fn refresh(&self) -> Res<String> { self.ready(Duration::from_secs(u64::MAX / 4)).await }
    /// Quanto falta para a credencial atual vencer.
    pub fn left(&self) -> Duration { self.s.lock().unwrap().as_ref().map_or(Duration::ZERO, |s| s.until.saturating_duration_since(Instant::now())) }
    async fn ready(&self, spare: Duration) -> Res<String> {
        let asked = Instant::now();
        let _one = self.one.lock().await;   // um pedido de renovação por vez: quem esperou aproveita o do outro
        let (refresh, old) = {
            let g = self.s.lock().unwrap();
            let Some(s) = g.as_ref() else { return fail("auth/no-user") };
            let left = s.until.saturating_duration_since(Instant::now());
            if !s.id.is_empty() && (left > spare || left > Duration::from_secs(300) && asked.elapsed() > Duration::from_millis(50)) { return Ok(s.id.clone()); }
            (s.refresh.clone(), (left > Duration::from_secs(10)).then(|| s.id.clone()).filter(|i| !i.is_empty()))
        };
        let same = || self.s.lock().unwrap().as_ref().is_some_and(|s| s.refresh == refresh);   // não saiu nem trocou de conta no meio
        let u = match fake() { Some((h, p, _)) => format!("http://{h}:{p}/securetoken.googleapis.com/v1/token?key=teste"), None => format!("https://securetoken.googleapis.com/v1/token?key={API_KEY}") };
        let body = format!("grant_type=refresh_token&refresh_token={}", http::encode(&refresh));
        let r = match http::request("POST", &u, &[("Content-Type", "application/x-www-form-urlencoded")], body.as_bytes(), 1 << 20, Duration::from_secs(20)).await {
            Ok(r) => r,
            // Sem internet para renovar, mas a atual ainda vale: segue com ela.
            Err(e) => return if let Some(id) = old.filter(|_| spare <= Duration::from_secs(300) && same()) { Ok(id) } else { Err(Error::new("auth/network-request-failed", e.msg)) },
        };
        let v = r.json();
        if r.status != 200 {
            let m = v["error"]["message"].as_str().unwrap_or("").to_string();
            if m.is_empty() || r.status >= 500 { return Err(Error::new("auth/network-request-failed", r.status)); }
            let e = Error::new(code(&m), m);
            if ["auth/user-token-expired", "auth/user-not-found", "auth/user-disabled"].contains(&e.code.as_str()) && same() {
                self.sign_out();
                let f = self.lost.lock().unwrap().clone();
                if let Some(f) = f { f(); }
            }
            return Err(e);
        }
        let id = v["id_token"].as_str().unwrap_or("").to_string();
        self.accept(&id, v["refresh_token"].as_str().unwrap_or(&refresh), v["expires_in"].as_str().and_then(|s| s.parse().ok()).unwrap_or(3600), None, Some(&refresh))?;
        Ok(id)
    }
}

fn dpapi(data: &[u8], close: bool) -> Option<Vec<u8>> {
    unsafe {
        let i = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut o = CRYPT_INTEGER_BLOB::default();
        let r = if close { CryptProtectData(&i, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut o) } else { CryptUnprotectData(&i, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut o) };
        r.ok()?;
        let v = std::slice::from_raw_parts(o.pbData, o.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(o.pbData as _)));
        Some(v)
    }
}
/// Guarda uma conta que já estava neste PC (veio da versão anterior). A credencial é conferida com o Google ao abrir.
pub fn store(file: &std::path::Path, uid: &str, email: &str, name: &str, refresh: &str) -> bool {
    lock(json!({ "uid": uid, "email": email, "name": name, "refresh": refresh }).to_string().as_bytes()).is_some_and(|b| std::fs::write(file, b).is_ok())
}
fn lock(b: &[u8]) -> Option<Vec<u8>> { dpapi(b, true) }
fn unlock(b: &[u8]) -> Option<Vec<u8>> { dpapi(b, false) }

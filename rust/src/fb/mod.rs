//! Firebase: contas (REST) e banco Firestore (gRPC), sem biblioteca do Google.
//! Os códigos de erro são os mesmos do JavaScript ('permission-denied', 'auth/invalid-credential'…).
pub mod auth;
pub mod http;
pub mod jwt;
pub mod pb;
pub mod store;
pub mod value;

use std::sync::OnceLock;

pub const PROJECT: &str = "screenplay-77fc4";
pub const API_KEY: &str = "AIzaSyDM-mLaWjPnIWCjhRk1PYdsRU_rsruvrxQ";

#[derive(Clone, Debug, PartialEq)]
pub struct Error { pub code: String, pub msg: String }
pub type Res<T> = Result<T, Error>;
pub fn fail<T>(code: &str) -> Res<T> { Err(Error { code: code.into(), msg: String::new() }) }
impl Error {
    pub fn new(code: &str, msg: impl ToString) -> Error { Error { code: code.into(), msg: msg.to_string() } }
    pub fn is(&self, code: &str) -> bool { self.code == code }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { if self.msg.is_empty() { f.write_str(&self.code) } else { write!(f, "{} ({})", self.code, self.msg) } }
}

/// Projeto do Firebase. Nos testes dá para apontar para um que não existe (nunca mexe no de verdade).
pub fn project() -> &'static str {
    static P: OnceLock<String> = OnceLock::new();
    P.get_or_init(|| if cfg!(feature = "teste") { std::env::var("SP_PROJETO").unwrap_or(PROJECT.into()) } else { PROJECT.into() })
}
/// Servidor de mentira dos testes: "<host>:<porta das contas>:<porta do banco>". Só existe com a feature `teste`:
/// a versão normal nem olha para isso.
pub fn fake() -> Option<&'static (String, u16, u16)> {
    static F: OnceLock<Option<(String, u16, u16)>> = OnceLock::new();
    F.get_or_init(|| {
        if !cfg!(feature = "teste") { return None; }
        let v = std::env::var("SP_FALSO").ok()?;
        let mut p = v.split(':');
        Some((p.next()?.into(), p.next()?.parse().ok()?, p.next()?.parse().ok()?))
    }).as_ref()
}

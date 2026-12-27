//! O que o cartão de um arquivo grande mostra agora.
use super::*;

pub enum Act { Get, Cancel, Show(PathBuf) }
/// Texto, barra (0 a 1) e botão: (nome, ícone, dica, o que faz).
pub struct View { pub text: String, pub p: Option<f32>, pub btn: Option<(&'static str, &'static str, String, Act)> }

fn pct(v: f64) -> String { format!("{}%", (v.min(1.0) * 100.0) as u32) }
fn speed(v: f64) -> String { if v > 0.0 { format!(" · {}/s", size_label(v as u64)) } else { String::new() } }
fn left(sec: f64) -> String {
    if !sec.is_finite() { return String::new(); }
    if sec < 60.0 { return if sec < 1.5 { " · falta 1 s".into() } else { format!(" · faltam {} s", sec.round()) }; }
    let m = (sec / 60.0).round() as u64;
    if m < 60 { if m == 1 { " · falta 1 min".into() } else { format!(" · faltam {m} min") } } else { format!(" · faltam {} h {} min", m / 60, m % 60) }
}
pub fn why(why: &str, author: &str) -> String {
    match why {
        "gone" => format!("O arquivo não está mais no PC de {author}."),
        "changed" => format!("O arquivo mudou no PC de {author}. Peça para mandar de novo."),
        "denied" => format!("O PC de {author} não confirmou que você é desta conversa."),
        "space" => "Acabou o espaço no disco. Libere espaço e continue.".into(),
        _ => "Não consegui gravar no disco.".into(),
    }
}
fn waiting(d: &Down, online: bool) -> String {
    let at = if d.got > 0 { format!("{} · ", pct(d.got as f64 / d.size as f64)) } else { String::new() };
    let a = &d.author;
    at + &match if d.state == State::Connecting { "" } else { d.why } {
        "offline" if online => format!("{a} está online, mas não no PC de onde mandou o arquivo. Tentando de novo…"),
        "offline" => format!("Esperando {a} abrir o ScreenPLAY. {} sozinho.", if d.got > 0 { "Continua" } else { "Começa" }),
        "route" => format!("Não consegui falar com o PC de {a}. Tentando de novo…"),
        "net" => "Sem conexão com o servidor. Tentando de novo…".into(),
        "lost" => "A conexão caiu. Continuando de onde parou…".into(),
        _ => format!("Conectando com o PC de {a}…"),
    }
}
impl Big {
    /// `off` = quem mandou está offline.
    pub fn view(&self, fid: &str, bytes: u64, author: &str, off: bool) -> View {
        let st = self.st();
        let size = size_label(bytes);
        let total = bytes.max(1) as f64;
        if let Some(s) = st.shares.get(fid).filter(|s| s.uid == st.uid) {
            if !s.ok { return View { text: "Você moveu, mudou ou apagou este arquivo no PC. Mande de novo.".into(), p: None, btn: None }; }
            let mut ups: Vec<&Up> = st.ups.values().filter(|u| u.fid == fid).collect();
            ups.sort_by_key(|u| u.sid);
            if !ups.is_empty() {
                let who = ups.iter().map(|u| format!("{} {}", u.name, pct(u.done as f64 / total))).collect::<Vec<_>>().join(", ");
                let slow = if streaming() { " · devagar, para não travar sua transmissão" } else { "" };
                let p = ups.iter().map(|u| u.done as f64).sum::<f64>() / ups.len() as f64 / total;
                return View { text: format!("Baixando: {who}{}{slow}", speed(ups.iter().map(|u| u.speed).sum())), p: Some(p as f32), btn: None };
            }
            let got: Vec<String> = s.got.values().cloned().collect();
            return View { text: if got.is_empty() { format!("{size} · vai direto do seu PC. Deixe o ScreenPLAY aberto até baixarem.") } else { format!("{size} · baixado por {}", names(&got)) }, p: None, btn: None };
        }
        let cancel = Some(("Cancelar", "close", "Parar e apagar o pedaço que já veio".to_string(), Act::Cancel));
        if let Some(d) = st.downs.get(fid).filter(|d| d.uid == st.uid) {
            let p = d.live as f64 / d.size as f64;
            return match d.state {
                State::Done => View { text: format!("{size} · baixado"), p: None, btn: Some(("Abrir pasta", "folder", d.path.to_string_lossy().into(), Act::Show(d.path.clone()))) },
                State::Error => View { text: why(d.why, &d.author), p: None, btn: Some(("Tentar de novo", "reload", String::new(), Act::Get)) },
                State::Checking => View { text: format!("Conferindo se chegou inteiro… {}", pct(d.check as f64)), p: Some(d.check), btn: None },
                State::Running if d.live >= d.size => View { text: "Chegou tudo. Terminando de gravar no disco…".into(), p: Some(1.0), btn: cancel },
                State::Running => {
                    let slow = if d.slow { format!(" · devagar porque {} está transmitindo", d.author) } else { String::new() };
                    View { text: format!("{} de {size}{}{}{slow}", pct(p), speed(d.speed), left((d.size - d.live) as f64 / d.speed)), p: Some(p as f32), btn: cancel }
                }
                _ => View { text: waiting(d, st.online.contains(&d.from)), p: (d.got > 0).then_some(p as f32), btn: cancel },
            };
        }
        View {
            text: if off { format!("{size} · {author} está offline") } else { format!("{size} · direto do PC de {author}") }, p: None,
            btn: Some(("Baixar", "download", if off { format!("Começa sozinho quando {author} abrir o ScreenPLAY") } else { String::new() }, Act::Get)),
        }
    }
}

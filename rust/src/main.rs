//! ScreenPLAY: abre a janela e liga as peças. O mesmo programa também se instala, se atualiza e se desinstala.
#![cfg_attr(not(feature = "teste"), windows_subsystem = "windows")]
use screenplay::{app::Sp, data::Db, fb::auth::Auth, os, setup, ui::{WinCfg, run}, update};
use std::{path::PathBuf, sync::Arc};

const NAME: &str = "ScreenPLAY";
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |k: &str| args.iter().any(|a| a == k);
    let hidden = std::env::var_os("TAV_HIDDEN").is_some();   // testes: fora da tela e sem som
    let base = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default());
    // A mesma pasta da versão em Electron, com arquivos de nomes próprios: nenhuma das duas mexe nos da outra.
    let dir = std::env::var_os("SP_DADOS").map(PathBuf::from).unwrap_or_else(|| base.join(NAME));
    let _ = std::fs::create_dir_all(&dir);
    if setup::gives_way(&args) { std::process::exit(setup::give_way()); }
    if has("--desinstalar") { std::process::exit(setup::uninstall(&args)); }
    if setup::wants(&args) { screenplay::util::log_to(&dir.join("instalacao.txt")); std::process::exit(setup::main(&args)); }

    let one = if hidden { None } else { match os::single(NAME) { Some(s) => Some(s), None => return } };
    os::app_id(setup::APP_ID);
    screenplay::util::log_to(&dir.join("registro.txt"));
    screenplay::log(&format!("--- abriu (versão {}) ---", setup::version()));
    let updated = has("--atualizado");
    if update::rescue(&dir, updated) { return; }
    setup::tidy(updated);
    let trial = std::env::var_os("SP_TESTE_DADOS").map(PathBuf::from).unwrap_or_else(|| if std::env::var_os("SP_DADOS").is_some() { dir.join("nada") } else { base.join("ScreenPLAY Rust") });   // testes nunca leem a conta de verdade
    screenplay::import::run(&dir, &trial, &dir);
    let auth = Auth::new(dir.join("conta.bin"));
    screenplay::net::relay::init(&auth);
    let cfg = WinCfg { title: NAME, class: "ScreenPLAY", size: (1280.0, 800.0), min: (1040.0, 620.0), hidden, minimized: has("--minimizado") || has("--minimized"), maximized: false, icon: 1, again: os::show_msg(NAME) };
    let data = dir.clone();
    let r = run(cfg, move |ui, waker| {
        let mut sp = Sp::new(Db::new(auth, Arc::new(|_| {})), data, ui, waker, hidden);
        if updated { sp.c.toast_for(format!("ScreenPLAY atualizado para a versão {}.", setup::version()), screenplay::room::Tone::Info, 7000); }
        Box::new(sp)
    });
    if let Err(e) = r { screenplay::log(&format!("[janela] {e}")); }
    screenplay::log("--- fechou ---");
    update::closed(&dir);
    if update::enabled() { update::apply(update::REOPEN.load(std::sync::atomic::Ordering::Relaxed)); }   // versão nova baixada: entra agora
    drop(one);
}

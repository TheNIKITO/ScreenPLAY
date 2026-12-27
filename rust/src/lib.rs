//! ScreenPLAY nativo. O programa mesmo é o `main.rs`; aqui ficam as peças (e os testes usam as mesmas).
pub mod app;
pub mod big;
pub mod data;
pub mod discord;
pub mod fb;
pub mod icons;
pub mod import;
pub mod links;
pub mod media;
pub mod net;
pub mod obs;
pub mod os;
pub mod picture;
pub mod room;
pub mod setup;
pub mod sfx;
pub mod ui;
pub mod update;
pub mod util;
pub use util::log;

/// Threads da rede: poucas, porque quase tudo é esperar pacote.
pub fn rt() -> &'static tokio::runtime::Runtime {
    static RT: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("rede").enable_all().build().expect("rede")
    })
}

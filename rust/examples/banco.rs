//! Teste do banco contra o servidor de mentira (testes/falso.mjs), com SP_FALSO=<host>:<contas>:<banco>.
//! `banco grava`: faz todas as gravações, na mesma ordem de testes/compara.mjs. `banco bia <arquivo da conta>`: vira uma "Bia"
//! controlada por fora: lê pedidos (uma linha JSON cada) e conta o que vê, também em linhas JSON.
use screenplay::{data::*, fb::{Error, Res, auth::Auth, http, jwt, store::{Sub, new_id}, value::Doc}, rt};
use serde_json::{Value, json};
use std::{collections::HashMap, io::{BufRead, Write}, path::PathBuf, sync::{Arc, Mutex}, time::Duration};
const FOTO: &str = "data:image/png;base64,iVBORw0KGgo=";
const BIA: &str = "BiaBiaBiaBiaBiaBiaBiaBiaBia1";

async fn pede(p: &str) -> Value { let f = screenplay::fb::fake().expect("sem servidor de mentira"); http::request("GET", &format!("http://{}:{}/teste/{p}", f.0, f.1), &[], &[], 1 << 24, Duration::from_secs(5)).await.unwrap().json() }
fn pasta() -> PathBuf { std::env::temp_dir().join(format!("sp-rust-teste-{}.dat", std::process::id())) }

async fn grava() {
    let db = Db::new(Auth::new(pasta()), Arc::new(|_| {}));
    assert_eq!(db.sign_up("x", "a@x.com", "senha123").await.unwrap_err().code, "nick/invalid");
    assert_eq!(db.sign_up("Bia", "novo@x.com", "senha123").await.unwrap_err().code, "nick/taken");
    assert_eq!(db.sign_in("bia@x.com", "errada").await.unwrap_err().code, "auth/invalid-credential");
    let eu = db.sign_up("Ana Teste", "ana@x.com", "senha123").await.unwrap();
    assert_eq!((eu.nick.as_str(), eu.key.as_str()), ("Ana Teste", "ana teste"));
    // A credencial tem de ser aceita, e uma mexida, recusada.
    let tk = db.auth.token().await.unwrap();
    let who = jwt::verify(&tk).await.expect("credencial boa recusada");
    assert_eq!((who.uid.as_str(), who.name.as_str()), (eu.uid.as_str(), "Ana Teste"));
    let p: Vec<&str> = tk.split('.').collect();
    let troca = format!("{}.{}.{}", p[0], jwt::to_b64(String::from_utf8(jwt::b64(p[1]).unwrap()).unwrap().replace("Ana", "Rui").as_bytes()).replace('=', "").replace('+', "-").replace('/', "_"), p[2]);
    assert!(jwt::verify(&troca).await.is_none(), "aceitou uma credencial adulterada!");
    let eu = db.set_nick("Ana  Nova").await.unwrap();
    let gid = db.create_group("  Grupo   da Ana ").await.unwrap();
    let c1 = db.create_channel(&gid, "jogos", true).await.unwrap();
    let c2 = db.create_channel(&gid, "Sala 2", false).await.unwrap();
    db.rename_channel(&gid, &c1, "jogos e memes").await.unwrap();
    let t = Chat::Channel { gid: gid.clone(), cid: c1.clone() };
    let mid = new_id();
    db.send(&t, &mid, "  oi, tudo bem? 😀\r\nsegunda linha ", None).await.unwrap();
    db.react(&t, &mid, "🔥", true).await.unwrap();
    db.react(&t, &mid, "🔥", false).await.unwrap();
    let arquivo: Vec<u8> = (0..600_000usize).map(|i| (i * 7 + (i >> 8)) as u8).collect();
    let (fid, chunks) = db.upload(&t, &arquivo, |_| {}).await.unwrap();
    let mut a = Att { kind: AttKind::File, name: "teste.bin".into(), size: 600_000, mime: "application/octet-stream".into(), fid: fid.clone(), chunks };
    db.send(&t, &new_id(), "", Some(&a)).await.unwrap();
    assert!(db.download(&t, &a, |_| {}).await.unwrap() == arquivo, "o arquivo voltou diferente");
    a = Att { kind: AttKind::Image { w: 10, h: 20, thumb: FOTO.into() }, name: "foto.png".into(), size: 8, mime: "image/png".into(), fid, chunks: 2 };
    db.send(&t, &new_id(), "foto", Some(&a)).await.unwrap();
    // Arquivo grande: só a etiqueta vai para o banco (com o recado para as versões antigas).
    let mut big = Att { kind: AttKind::Direct { peer: "ABCDEFGHJKLMNPQR".into(), sha: "a".repeat(43) }, name: "filme.mkv".into(), size: 987_654_321, mime: String::new(), fid: db.announce(&t).await.unwrap(), chunks: 1 };
    db.send(&t, &new_id(), "olha", Some(&big)).await.unwrap();
    big.size = 1 << 30;
    db.send(&t, &new_id(), "", Some(&big)).await.unwrap();
    big.size = 9_000_000;
    db.send(&t, &new_id(), &"y".repeat(1950), Some(&big)).await.unwrap();
    // Nome comprido demais: corta sem perder o final (as regras recusariam a mensagem).
    let longo = format!("{}.tar.zip", "ã".repeat(200));
    assert!(short_name(&longo).chars().count() == 120 && short_name(&longo).ends_with("ã.zip") && short_name("  ") == "arquivo" && short_name(" a.b ") == "a.b" && short_name(&"x".repeat(130)).len() == 120);
    let m = Msg { id: mid, uid: eu.uid.clone(), name: String::new(), text: String::new(), at: 0, att: Some(a), reacts: vec![], pending: false, doc: None::<Arc<Doc>> };
    db.remove(&t, &m).await.unwrap();
    db.update_group(&gid, Some("Outro nome"), None).await.unwrap();
    db.update_group(&gid, None, Some(FOTO)).await.unwrap();
    db.new_invite(&gid).await.unwrap();
    db.set_room(&gid, &c2, &[Person { uid: eu.uid.clone(), name: "Ana".into(), live: true }]).await.unwrap();
    for (on, st) in [(true, ""), (true, "idle"), (false, "")] { db.set_presence(on, st).await.unwrap(); }
    db.save_profile(None, Some("fire")).await.unwrap();
    db.save_profile(Some(FOTO), None).await.unwrap();
    pede(&format!("membro?gid={gid}&uid={BIA}&nome=Bia")).await;
    db.ping(&gid, &c1, "jogos", "ei  @Bia\nvem", &[BIA.into(), BIA.into(), eu.uid.clone()]).await.unwrap();
    let did = db.open_dm(BIA, &gid).await.unwrap();
    db.send(&Chat::Dm(did.clone()), &new_id(), "oi, no privado", None).await.unwrap();
    big.fid = db.announce(&Chat::Dm(did.clone())).await.unwrap();
    db.send(&Chat::Dm(did.clone()), &new_id(), "", Some(&big)).await.unwrap();
    db.mark_read(&did).await.unwrap();
    db.sync_member_name(&gid).await.unwrap();
    assert_eq!(db.join_group("abc").await.unwrap_err().code, "invite/invalid");
    assert_eq!(db.join_group("ZZZZZZZZ").await.unwrap_err().code, "invite/not-found");
    assert_eq!(db.join_group("abcd-efgh").await.unwrap(), ("grupocarlagrupocarla".into(), "Da Carla".into(), false));
    assert!(db.is_member("grupocarlagrupocarla", &eu.uid).await);
    db.leave_group("grupocarlagrupocarla").await.unwrap();
    assert!(!db.is_member("grupocarlagrupocarla", &eu.uid).await);
    db.clear_pings(&["aviso1aviso1aviso111".into()]).await.unwrap();
    db.delete_channel(&gid, &c1).await.unwrap();
    db.delete_group(&gid).await.unwrap();
    // Fecha e abre: continua na mesma conta, sem senha.
    drop(db);
    let db = Db::new(Auth::new(pasta()), Arc::new(|_| {}));
    let de_novo = db.load().await.expect("esqueceu a conta");
    assert_eq!((de_novo.nick.as_str(), de_novo.email.as_str()), ("Ana Nova", "ana@x.com"));
    let cru = std::fs::read(pasta()).unwrap();
    assert!(!cru.windows(9).any(|w| w == b"ana@x.com"), "o arquivo da conta está aberto");
    db.sign_out();
    assert!(!pasta().exists() && Auth::new(pasta()).who().is_none(), "sair da conta não apagou o arquivo");
    println!("rust: todas as conferências passaram");
}

// ---------------- a Bia controlada por fora ----------------
fn diz(v: Value) { let mut o = std::io::stdout().lock(); let _ = writeln!(o, "{v}"); let _ = o.flush(); }
fn g(v: &Value, k: &str) -> String { v[k].as_str().unwrap_or("").to_string() }
fn alvo(v: &Value) -> Chat { if v["did"].is_string() { Chat::Dm(g(v, "did")) } else { Chat::Channel { gid: g(v, "gid"), cid: g(v, "cid") } } }
fn j_att(a: &Att) -> Value {
    let mut o = json!({ "name": a.name, "size": a.size, "mime": a.mime, "fid": a.fid, "chunks": a.chunks });
    match &a.kind { AttKind::File => o["kind"] = "file".into(), AttKind::Image { w, h, thumb } => { o["kind"] = "image".into(); o["w"] = (*w).into(); o["h"] = (*h).into(); o["thumb"] = thumb.clone().into(); } AttKind::Direct { peer, sha } => { o["kind"] = "direct".into(); o["peer"] = peer.clone().into(); o["sha"] = sha.clone().into(); } }
    o
}
fn att(v: &Value) -> Option<Att> {
    let kind = match v["kind"].as_str()? { "image" => AttKind::Image { w: v["w"].as_u64()? as u32, h: v["h"].as_u64()? as u32, thumb: g(v, "thumb") }, "direct" => AttKind::Direct { peer: g(v, "peer"), sha: g(v, "sha") }, _ => AttKind::File };
    Some(Att { kind, name: g(v, "name"), size: v["size"].as_u64()?, mime: g(v, "mime"), fid: g(v, "fid"), chunks: v["chunks"].as_u64()? as u32 })
}
fn j_msg(m: &Msg) -> Value { json!({ "id": m.id, "uid": m.uid, "name": m.name, "text": m.text, "at": m.at, "att": m.att.as_ref().map(j_att), "r": m.reacts.iter().map(|(e, u)| (e.clone(), json!(u))).collect::<serde_json::Map<_, _>>() }) }
fn j_dm(d: &Dm) -> Value { json!({ "id": d.id, "uids": d.uids, "names": d.names, "at": d.at, "read": d.read, "last": d.last.as_ref().map(|l| json!({ "uid": l.uid, "text": l.text, "at": l.at })) }) }
fn j_group(x: &Group) -> Value { json!({ "id": x.id, "name": x.name, "photo": x.photo, "owner": x.owner, "invite": x.invite, "uids": x.uids, "names": x.names, "created": x.created }) }
fn j_me(m: &Me) -> Value { json!({ "uid": m.uid, "email": m.email, "nick": m.nick, "key": m.key }) }

struct Bia { db: Arc<Db>, subs: Mutex<HashMap<String, Sub>>, velhas: Mutex<HashMap<String, Arc<Doc>>> }
impl Bia {
    fn conta<T: 'static>(k: String, j: impl Fn(&T) -> Value + Send + Sync + 'static) -> Box<dyn Fn(Res<T>) + Send + Sync> {
        Box::new(move |r| diz(match r { Ok(v) => json!({ "k": k, "v": j(&v) }), Err(e) => json!({ "k": k, "erro": e.code }) }))
    }
    fn ouve(self: &Arc<Self>, v: &Value) {
        let (k, gid, uid) = (g(v, "k"), g(v, "gid"), g(v, "uid"));
        let db = &self.db;
        let s = match g(v, "de").as_str() {
            "grupos" => db.watch_groups(Self::conta(k.clone(), |l: &Vec<Group>| l.iter().map(j_group).collect())),
            "canais" => db.watch_channels(&gid, Self::conta(k.clone(), |l: &Vec<Channel>| l.iter().map(|c| json!({ "id": c.id, "name": c.name, "text": c.text, "pos": c.pos })).collect())),
            "salas" => db.watch_rooms(&gid, Self::conta(k.clone(), |m: &HashMap<String, RoomInfo>| m.iter().map(|(k, r)| (k.clone(), json!({ "at": r.at, "people": r.people.iter().map(|p| json!({ "uid": p.uid, "name": p.name, "live": p.live })).collect::<Vec<_>>() }))).collect::<serde_json::Map<_, _>>().into())),
            "conversa" => {
                let (eu, k2) = (self.clone(), k.clone());
                db.watch_chat(&alvo(v), Self::conta(k.clone(), move |l: &Vec<Msg>| { if let Some(d) = l.first().and_then(|m| m.doc.clone()) { eu.velhas.lock().unwrap().insert(k2.clone(), d); } l.iter().map(j_msg).collect() }))
            }
            "privadas" => db.watch_dms(Self::conta(k.clone(), |l: &Vec<Dm>| l.iter().map(j_dm).collect())),
            "avisos" => db.watch_pings(Self::conta(k.clone(), |l: &Vec<Ping>| l.iter().map(|p| json!({ "id": p.id, "from": p.from, "name": p.name, "gid": p.gid, "cid": p.cid, "ch": p.ch, "text": p.text, "at": p.at })).collect())),
            "perfil" => db.watch_profile(&uid, Self::conta(k.clone(), |p: &Profile| json!({ "photo": p.photo, "fx": p.fx }))),
            _ => db.watch_presence(&uid, Self::conta(k.clone(), |p: &Presence| json!({ "on": p.on, "at": p.at, "st": p.st }))),
        };
        self.subs.lock().unwrap().insert(k, s);
    }
    async fn faz(self: &Arc<Self>, v: &Value) -> Res<Value> {
        let db = &self.db;
        let s = |k: &str| g(v, k);
        Ok(match s("op").as_str() {
            "ouve" => { self.ouve(v); Value::Null }
            "para" => { self.subs.lock().unwrap().remove(&s("k")); Value::Null }
            "carrega" => db.load().await.map_or(Value::Null, |m| j_me(&m)),
            "entra" => j_me(&db.sign_in(&s("email"), &s("senha")).await?),
            "cria_conta" => j_me(&db.sign_up(&s("nick"), &s("email"), &s("senha")).await?),
            "sai" => { self.subs.lock().unwrap().clear(); db.sign_out(); Value::Null }
            "nick" => j_me(&db.set_nick(&s("nick")).await?),
            "nick_livre" => db.nick_free(&s("nick")).await?.into(),
            "cria_grupo" => db.create_group(&s("nome")).await?.into(),
            "entra_grupo" => { let (gid, nome, ja) = db.join_group(&s("codigo")).await?; json!({ "gid": gid, "name": nome, "already": ja }) }
            "sai_grupo" => { db.leave_group(&s("gid")).await?; Value::Null }
            "apaga_grupo" => { db.delete_group(&s("gid")).await?; Value::Null }
            "membro" => db.is_member(&s("gid"), &s("uid")).await.into(),
            "sala" => { let l: Vec<Person> = v["people"].as_array().unwrap().iter().map(|p| Person { uid: g(p, "uid"), name: g(p, "name"), live: p["live"] == true }).collect(); db.set_room(&s("gid"), &s("cid"), &l).await?; Value::Null }
            "manda" => { let id = if s("mid").is_empty() { new_id() } else { s("mid") }; db.send(&alvo(v), &id, &s("texto"), att(&v["att"]).as_ref()).await?; id.into() }
            "reage" => { db.react(&alvo(v), &s("mid"), &s("emoji"), v["on"] == true).await?; Value::Null }
            "apaga" => { let m = Msg { id: s("mid"), uid: String::new(), name: String::new(), text: String::new(), at: 0, att: att(&v["att"]), reacts: vec![], pending: false, doc: None }; db.remove(&alvo(v), &m).await?; Value::Null }
            "velhas" => {
                let d = self.velhas.lock().unwrap().get(&s("k")).cloned().ok_or(Error::new("teste", "sem conversa"))?;
                let l = db.older(&alvo(v), &d).await?;
                if let Some(d) = l.first().and_then(|m| m.doc.clone()) { self.velhas.lock().unwrap().insert(s("k"), d); }
                l.iter().map(j_msg).collect()
            }
            "anuncia" => db.announce(&alvo(v)).await?.into(),
            "guarda" => { let b = std::fs::read(s("arquivo")).unwrap(); let (fid, n) = db.upload(&alvo(v), &b, |_| {}).await?; json!({ "fid": fid, "chunks": n }) }
            "baixa" => { let b = db.download(&alvo(v), &att(&v["att"]).unwrap(), |_| {}).await?; json!({ "size": b.len(), "sha": jwt::to_b64(&jwt::sha256(&b)) }) }
            "privada" => db.open_dm(&s("uid"), &s("gid")).await?.into(),
            "li" => { db.mark_read(&s("did")).await?; Value::Null }
            "marca" => { db.ping(&s("gid"), &s("cid"), &s("canal"), &s("texto"), &v["uids"].as_array().unwrap().iter().map(|u| u.as_str().unwrap().to_string()).collect::<Vec<_>>()).await?; Value::Null }
            "limpa_avisos" => { db.clear_pings(&v["ids"].as_array().unwrap().iter().map(|u| u.as_str().unwrap().to_string()).collect::<Vec<_>>()).await?; Value::Null }
            "perfil" => { db.save_profile(v["photo"].as_str(), v["fx"].as_str()).await?; Value::Null }
            "status" => { db.set_presence(v["on"] == true, &s("st")).await?; Value::Null }
            "renova" => { db.auth.refresh().await?; Value::Null }
            "cpu" => cpu_ms().into(),
            "acorda" => { db.store.kick(); Value::Null }
            "credencial" => { let t = db.auth.token().await?; let w = jwt::verify(&t).await; json!({ "uid": w.as_ref().map(|w| w.uid.clone()), "name": w.as_ref().map(|w| w.name.clone()), "left": db.auth.left().as_secs() }) }
            "confere" => jwt::verify(&s("token")).await.map_or(Value::Null, |w| json!({ "uid": w.uid, "name": w.name })),
            "token" => db.auth.token().await?.into(),
            x => return Err(Error::new("teste/pedido", x)),
        })
    }
}

/// Tempo de processador gasto até agora por este programa.
fn cpu_ms() -> u64 {
    use windows::Win32::{Foundation::FILETIME, System::Threading::{GetCurrentProcess, GetProcessTimes}};
    let [mut a, mut b, mut k, mut u] = [FILETIME::default(); 4];
    let _ = unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u) };
    let n = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    (n(k) + n(u)) / 10_000
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        Some("grava") => rt().block_on(grava()),
        // Baixa cada endereço e conta o que veio (testes/rede.mjs).
        Some("http") => rt().block_on(async {
            for u in &args[2..] {
                let t = std::time::Instant::now();
                match http::request("GET", u, &[], &[], 1 << 20, Duration::from_secs(4)).await { Ok(r) => diz(json!({ "status": r.status, "size": r.body.len(), "sha": jwt::to_b64(&jwt::sha256(&r.body)), "ms": t.elapsed().as_millis() as u64 })), Err(e) => diz(json!({ "erro": e.code, "ms": t.elapsed().as_millis() as u64 })) }
            }
        }),
        // Servidores de verdade do Google, com um projeto inventado e sem conta: só prova que a ligação funciona.
        Some("real") => rt().block_on(async {
            assert!(screenplay::fb::fake().is_none() && screenplay::fb::project() != screenplay::fb::PROJECT, "só com SP_PROJETO inventado");
            let t = std::time::Instant::now();
            println!("chaves do Google: {} em {:?}", jwt::warm().await, t.elapsed());
            let db = Db::new(Auth::new(pasta()), Arc::new(|v| println!("rede: {v}")));
            for i in 0..2 { let t = std::time::Instant::now(); let r = db.store.get("teste/um").await; println!("ler {i}: {} em {:?}", r.map_or_else(|e| e.to_string(), |d| format!("{d:?}")), t.elapsed()); }
            let r = db.store.list(&screenplay::fb::store::Query::new("", "teste").by("at", true).limit(3)).await; println!("listar: {}", r.map_or_else(|e| e.to_string(), |l| format!("{} documentos", l.len())));
            let r = db.store.commit(&[screenplay::fb::store::Write::update("teste/um").field(&["a"], 1i64)]).await; println!("gravar: {}", r.map_or_else(|e| e.to_string(), |_| "aceitou".into()));
            let _s = db.store.listen(screenplay::fb::store::What::Doc("teste/um".into()), Arc::new(|r| println!("escuta: {}", r.map_or_else(|e| e.to_string(), |l| format!("{} documentos", l.len())))));
            tokio::time::sleep(Duration::from_secs(4)).await;
        }),
        Some("bia") => {
            let db = Db::new(Auth::new(args.get(2).map_or_else(pasta, PathBuf::from)), Arc::new(|v| diz(json!({ "k": "rede", "v": v }))));
            db.on_lost(Arc::new(|| diz(json!({ "k": "conta", "v": "perdida" }))));
            let bia = Arc::new(Bia { db, subs: Default::default(), velhas: Default::default() });
            for l in std::io::stdin().lock().lines() {
                let Ok(v) = serde_json::from_str::<Value>(&l.unwrap_or_default()) else { break };
                let b = bia.clone();
                rt().spawn(async move { let r = b.faz(&v).await; diz(match r { Ok(x) => json!({ "id": v["id"], "ok": x }), Err(e) => json!({ "id": v["id"], "erro": e.code }) }); });
            }
        }
        _ => eprintln!("uso: banco grava | bia <arquivo da conta>"),
    }
}

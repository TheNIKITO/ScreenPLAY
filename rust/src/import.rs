//! Primeira abertura depois da troca: traz da versão em Electron os ajustes e a conta que já estavam neste PC, para ninguém
//! precisar entrar de novo. Os arquivos antigos (LevelDB do Chromium) só são lidos, nunca mudados. Se algo não bater, o app
//! simplesmente começa do zero na tela de entrar.
use serde_json::{Map, Value, json};
use std::{collections::HashMap, path::Path};

/// Lê uma pasta LevelDB inteira: chave → valor mais novo (as apagadas somem).
fn level_db(dir: &Path) -> HashMap<Vec<u8>, Vec<u8>> {
    let mut all: HashMap<Vec<u8>, (u64, Option<Vec<u8>>)> = HashMap::new();
    let mut put = |k: &[u8], seq: u64, v: Option<&[u8]>| { let e = all.entry(k.to_vec()).or_insert((0, None)); if seq >= e.0 { *e = (seq, v.map(<[u8]>::to_vec)); } };
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = f.path();
        if f.metadata().map_or(true, |m| m.len() > 64 << 20) { continue; }
        let Ok(b) = std::fs::read(&p) else { continue };
        match p.extension().and_then(|e| e.to_str()) { Some("log") => { log_file(&b, &mut put); } Some("ldb" | "sst") => { table(&b, &mut put); } _ => {} }
    }
    all.into_iter().filter_map(|(k, (_, v))| Some((k, v?))).collect()
}
type Put<'a> = dyn FnMut(&[u8], u64, Option<&[u8]>) + 'a;
fn take<'a>(b: &mut &'a [u8], n: usize) -> Option<&'a [u8]> { let (a, r) = b.split_at_checked(n)?; *b = r; Some(a) }
fn varint(b: &mut &[u8]) -> Option<usize> { let mut v = 0u64; for i in 0..10 { let x = take(b, 1)?[0]; v |= ((x & 127) as u64).checked_shl(i * 7)?; if x < 128 { return usize::try_from(v).ok(); } } None }
fn bytes<'a>(b: &mut &'a [u8]) -> Option<&'a [u8]> { let n = varint(b)?; take(b, n) }

/// O diário: blocos de 32 KB com pedaços de registros; cada registro é um lote de gravações.
fn log_file(b: &[u8], put: &mut Put) {
    let mut rec = vec![];
    for mut block in b.chunks(32768) {
        while block.len() >= 7 {
            let h = take(&mut block, 7).unwrap();
            let (n, kind) = (u16::from_le_bytes([h[4], h[5]]) as usize, h[6]);
            let Some(d) = take(&mut block, n) else { break };
            match kind { 1 => { rec.clear(); batch(d, put); } 2 => rec = d.to_vec(), 3 => rec.extend(d), 4 => { rec.extend(d); batch(&rec, put); rec.clear(); } _ => break }
        }
    }
}
fn batch(b: &[u8], put: &mut Put) -> Option<()> {
    let mut r = b;
    let mut seq = u64::from_le_bytes(take(&mut r, 8)?.try_into().ok()?);
    let n = u32::from_le_bytes(take(&mut r, 4)?.try_into().ok()?);
    for _ in 0..n {
        match take(&mut r, 1)?[0] { 1 => { let k = bytes(&mut r)?; let v = bytes(&mut r)?; put(k, seq, Some(v)); } 0 => put(bytes(&mut r)?, seq, None), _ => return None }
        seq += 1;
    }
    Some(())
}
/// Os arquivos já arrumados: um índice que aponta para blocos de pares.
fn table(b: &[u8], put: &mut Put) -> Option<()> {
    let foot = b.get(b.len().checked_sub(48)?..)?;
    if foot[40..] != [0x57, 0xfb, 0x80, 0x8b, 0x24, 0x75, 0x47, 0xdb] { return None; }
    let mut f = foot;
    varint(&mut f)?; varint(&mut f)?;
    let index = block(b, varint(&mut f)?, varint(&mut f)?)?;
    pairs(&index, &mut |_, v| {
        let mut v = v;
        let (Some(at), Some(n)) = (varint(&mut v), varint(&mut v)) else { return };
        if let Some(d) = block(b, at, n) { pairs(&d, &mut |k, v| { if let Some((k, t)) = k.split_last_chunk::<8>() { let t = u64::from_le_bytes(*t); put(k, t >> 8, (t & 255 == 1).then_some(v)); } }); }
    });
    Some(())
}
fn block(b: &[u8], at: usize, n: usize) -> Option<Vec<u8>> { let d = b.get(at..at.checked_add(n)?)?; match b.get(at + n)? { 0 => Some(d.to_vec()), 1 => unsnap(d), _ => None } }
fn pairs(b: &[u8], f: &mut dyn FnMut(&[u8], &[u8])) -> Option<()> {
    let n = u32::from_le_bytes(b.last_chunk::<4>().copied()?) as usize;
    let mut r = b.get(..b.len().checked_sub(n.checked_mul(4)?.checked_add(4)?)?)?;
    let mut key = vec![];
    while !r.is_empty() {
        let (same, new, len) = (varint(&mut r)?, varint(&mut r)?, varint(&mut r)?);
        if same > key.len() { return None; }
        key.truncate(same);
        key.extend(take(&mut r, new)?);
        f(&key, take(&mut r, len)?);
    }
    Some(())
}
/// Descompressão Snappy.
fn unsnap(mut b: &[u8]) -> Option<Vec<u8>> {
    let n = varint(&mut b).filter(|n| *n <= 64 << 20)?;
    let mut out = Vec::with_capacity(n);
    let le = |x: &[u8]| x.iter().rev().fold(0usize, |a, b| a << 8 | *b as usize);
    while !b.is_empty() {
        let t = take(&mut b, 1)?[0] as usize;
        let (len, back) = match t & 3 {
            0 => { let mut l = t >> 2; if l >= 60 { l = le(take(&mut b, l - 59)?); } out.extend(take(&mut b, l + 1)?); continue; }
            1 => ((t >> 2 & 7) + 4, (t >> 5) << 8 | take(&mut b, 1)?[0] as usize),
            2 => ((t >> 2) + 1, le(take(&mut b, 2)?)),
            _ => ((t >> 2) + 1, le(take(&mut b, 4)?)),
        };
        if back == 0 || back > out.len() || out.len() + len > n { return None; }
        for _ in 0..len { out.push(out[out.len() - back]); }
    }
    (out.len() == n).then_some(out)
}

/// O localStorage da página: "_file://\0" + chave; cada texto diz no primeiro byte se é latin1 (1) ou UTF-16 (0).
fn local_storage(dir: &Path) -> HashMap<String, String> {
    let text = |b: &[u8]| -> Option<String> { match b.split_first()? { (1, r) => Some(r.iter().map(|c| *c as char).collect()), (0, r) => Some(String::from_utf16_lossy(&r.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())), _ => None } };
    level_db(&dir.join("Local Storage").join("leveldb")).iter().filter_map(|(k, v)| Some((text(k.strip_prefix(b"_file://\0")?)?, text(v)?))).collect()
}
/// A conta que o Firebase guardou no IndexedDB: um objeto com a credencial de renovação dentro.
fn account(dir: &Path) -> Option<[String; 4]> {
    let db = level_db(&dir.join("IndexedDB").join("file__0.indexeddb.leveldb"));
    db.values().find_map(|v| {
        let packed;   // o Chromium novo pode comprimir o valor: FF 11 02 + snappy
        let v = match v.windows(3).take(24).position(|w| w == [0xff, 0x11, 0x02]) { Some(i) => { packed = unsnap(&v[i + 3..])?; &packed[..] } None => &v[..] };
        if find(v, b"stsTokenManager").is_none() { return None; }
        let refresh = text_of(v, "refreshToken").filter(|r| r.len() > 20 && r.is_ascii())?;
        Some([text_of(v, "uid").filter(|u| !u.is_empty())?, text_of(v, "email").unwrap_or_default(), text_of(v, "displayName").unwrap_or_default(), refresh])
    })
}
fn find(b: &[u8], n: &[u8]) -> Option<usize> { b.windows(n.len()).position(|w| w == n) }
/// Campo de texto de um objeto gravado pelo V8: a chave e o valor vêm um depois do outro, com o tipo e o tamanho na frente.
fn text_of(v: &[u8], key: &str) -> Option<String> {
    let k = [&[b'"', key.len() as u8], key.as_bytes()].concat();
    let mut r = &v[find(v, &k)? + k.len()..];
    while r.first() == Some(&0) { r = &r[1..]; }
    match take(&mut r, 1)?[0] {
        b'"' => Some(bytes(&mut r)?.iter().map(|c| *c as char).collect()),
        b'c' => Some(String::from_utf16_lossy(&bytes(&mut r)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())),
        _ => None,
    }
}

const COLORS: [&str; 15] = ["--bg", "--panel", "--panel-2", "--panel-3", "--line", "--line-2", "--text", "--muted", "--faint", "--accent", "--on-accent", "--live", "--good", "--warn", "--bad"];
fn settings(s: &HashMap<String, String>) -> Map<String, Value> {
    let mut out = Map::new();
    let g = |k: &str| s.get(k).map(String::as_str);
    let json = |k: &str| g(k).and_then(|v| serde_json::from_str::<Value>(v).ok());
    let mut put = |k: &str, v: Option<Value>| if let Some(v) = v { out.insert(k.into(), v); };
    if let Some(t) = json("tav-theme") {
        let c: Vec<_> = COLORS.iter().filter_map(|k| t["vars"][*k].as_str().and_then(crate::app::prefs::parse).map(crate::app::prefs::show)).collect();
        // Tema das versões 1.x que a 2.0 trocava pelo novo: aqui também.
        let old = ["#0A0A0A", "#121212", "#1A1A1A"].iter().zip(&c).all(|(a, b)| a == b);
        if c.len() == 15 && !old { put("tema", Some(json!(c))); }
    }
    put("qualidade", g("tav-quality").filter(|q| ["720-30", "1080-30", "1080-60"].contains(q)).map(Value::from));
    for (new, old, on) in [("som.pc", "tav-audio", "1"), ("assistir.mudo", "tav-watch-muted", "1"), ("escolher.todos", "tav-pick-all", "1"), ("palco.livre", "sp-free", "1"), ("membros", "sp-members", "1"), ("previa", "tav-link-preview", "1")] { put(new, g(old).map(|v| Value::from(v == on))); }
    put("som.avisos", g("tav-sfx-vol").and_then(|v| v.parse::<f64>().ok()).map(|v| Value::from((v / 100.0).clamp(0.0, 1.0))));
    put("status", g("sp-status").filter(|v| ["idle", "dnd", "invisible"].contains(v)).map(Value::from));
    put("escolher.tipo", g("tav-pick-kind").map(|v| Value::from(if v == "window" { "janela" } else { "tela" })));
    let spots: Vec<Value> = json("sp-free-rects").and_then(|v| v.as_object().cloned()).into_iter().flatten().filter_map(|(k, r)| Some(json!([k, r["x"].as_f64()?, r["y"].as_f64()?, r["w"].as_f64()?, r["h"].as_f64()?]))).collect();
    if !spots.is_empty() { put("palco.lugares", Some(spots.into())); }
    let nav: Map<String, Value> = s.iter().filter_map(|(k, v)| Some((k.strip_prefix("sp-nav-")?.to_string(), serde_json::from_str(v).ok()?))).collect();
    if !nav.is_empty() { put("nav", Some(nav.into())); }
    out
}

/// `old` = pasta da versão em Electron; `trial` = pasta da versão de teste em Rust; `new` = a deste app. Só na primeira vez.
pub fn run(old: &Path, trial: &Path, new: &Path) {
    let (prefs, login) = (new.join("ajustes.json"), new.join("conta.bin"));
    if prefs.exists() || login.exists() { return; }
    let mut set = settings(&local_storage(old));
    if let Some(Value::Object(o)) = std::fs::read(old.join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
        if let Some(k) = o.get("obsKey").and_then(Value::as_str).filter(|k| !k.is_empty()) { set.insert("obs.chave".into(), k.into()); }
        if o.get("startMinimized") == Some(&Value::Bool(true)) { set.insert("abrir.minimizado".into(), true.into()); }
    }
    let n = set.len();
    // Quem já usou a versão de teste em Rust: o que mexeu nela vale mais.
    if let Some(Value::Object(t)) = std::fs::read(trial.join("ajustes.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()) { set.extend(t); }
    let _ = std::fs::create_dir_all(new);
    let _ = std::fs::write(&prefs, serde_json::to_vec_pretty(&set).unwrap_or_default());
    let how = match account(old) {
        Some([uid, email, name, refresh]) if crate::fb::auth::store(&login, &uid, &email, &name, &refresh) => "conta trazida da versão anterior",
        _ if std::fs::copy(trial.join("conta.bin"), &login).is_ok() => "conta trazida da versão de teste",
        _ => "sem conta: vai pedir para entrar",
    };
    crate::log(&format!("[trazer] {n} ajustes; {how}"));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn snappy() {
        assert_eq!(unsnap(&[11, 0x0c, b'a', b'b', b'c', b'd', 0x0d, 4]).as_deref(), Some(&b"abcdabcdabc"[..]));   // 4 letras + cópia de 7, 4 para trás
        assert_eq!(unsnap(&[11, 0x0c, b'a', b'b', b'c', b'd', 0x0d, 9]), None);
        assert_eq!(unsnap(&[200, 1, 0]), None);
    }
    /// Arquivo estragado não pode derrubar o app: lixo, cortes e bytes trocados.
    #[test] fn garbage() {
        let mut b = vec![0u8; 9000];
        for round in 0..300 { crate::util::random(&mut b); let n = b.len(); b[n - 8..].copy_from_slice(&[0x57, 0xfb, 0x80, 0x8b, 0x24, 0x75, 0x47, 0xdb]); if round % 2 == 0 { for (i, x) in b.iter_mut().enumerate().take(n - 8) { *x = (*x >> 4) + (i % 3) as u8; } } let mut put = |_: &[u8], _: u64, _: Option<&[u8]>| {}; log_file(&b, &mut put); let _ = table(&b, &mut put); let _ = unsnap(&b); let _ = text_of(&b, "uid"); }
    }
}

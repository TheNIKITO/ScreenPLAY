# ScreenPLAY em Rust — notas do projeto

Versão nativa (sem navegador embutido), começada em 26/12/2026. Substitui a versão em Electron a partir da 3.0.0. Publicar: só com o ok do Nikito.

## Medido na 2.1.0 (Electron), cópia de teste, neste PC (i3-12100F, RTX 5060 Ti)
| | memória | CPU do PC |
|---|---|---|
| parado | 112 MB | 0,02% |
| transmitindo 1080p60 (captura real) | 172 MB | 5,3% |
| assistindo | 144 MB | 1,8% |
Instalador 107 MB, instalado 375 MB. Discord no mesmo dia: 473 MB parado.

## Medido na versão em Rust (27/12/2026, versão final, mesmas condições, sem nada compilando)
| | memória | CPU do PC |
|---|---|---|
| parado | 17–19 MB | 0% |
| transmitindo 1080p60 (60 q/s; a atual faz 53) | 51 MB | 0,55% |
| assistindo | 49 MB | 0,44% |
Programa: um .exe de 13 MB, que é o próprio instalador. Abre em ~0,1 s; dentro da conta em ~0,7 s (banco de mentira).
Janela nativa vazia com D3D11 + Direct2D: 17 MB.

## Decisões
- WebView2/Tauri foi descartado: continua sendo um Chromium, a memória quase não muda.
- Interface própria em Direct2D/DirectWrite + DirectComposition (vídeos em swapchains próprias, embaixo da interface).
- Conexão: str0m (WebRTC em Rust, criptografia do Windows). Fala com a versão atual pelo mesmo PeerJS (0.peerjs.com).
- Estado do app todo na thread da janela (igual ao JavaScript); rede em tokio; mídia em threads próprias.
- Um codificador só para todos os amigos (o Electron codifica uma vez por pessoa).
- Conta: Firebase por REST/gRPC. Nos testes, NUNCA o Firebase de verdade.

## Protocolo (tem de bater com renderer.js)
- Sala = Peer `screenplay-v3-<canal>`; pessoa = `screenplay-v3-<canal>-<8 letras>`. Canal de dados `json` (UTF-8 binário, < 16300 bytes).
- Recados: hello/state/alive/relay/cast → sala; roster/relayed/alive/denied ← sala. Dono confere a credencial (token do Google).
- Transmissão: quem transmite liga (`call`) para quem pediu, metadata {seq, screens:[nomes]}, um vídeo por monitor + 1 áudio.
- A ligação de mídia também leva um canal de dados "undefined": é ele que avisa o outro lado quando fecha.
- As SDPs passam por tune_sdp (som estéreo 160 kbps, x-google-* no vídeo, HEVC antes de H.264).

## Só o áudio (3.1.0)
- `Source::Sound(pid)`: o som do programa dono da janela + um cartão parado (`media/program.rs`) como vídeo comum, 1 quadro por segundo.
  Por isso a 2.1.0, a 3.0.0, as janelas separadas e o link do OBS funcionam sem mudança. O recado da sala ganhou `only` (quem não conhece ignora).
- O título da janela nunca sai do PC: vai o nome do programa. Acaba quando o programa fecha, não quando a janela fecha.
- Testes: `sala/15-audio.mjs`, `sala/16-audio-electron.mjs`, `so_audio.mjs` (usam `toca`, um tom inaudível).

## Estado em 27/12/2026 (3.0.0)
- Tem tudo da 2.1.0: contas, grupos, conversas, arquivos até 1 GB, cartão dos links, Discord, salas, câmera, links do OBS, janelas separadas.
- Dados em `%APPDATA%\ScreenPLAY` (a mesma pasta da Electron, com arquivos próprios). `import.rs` traz a conta e os ajustes da 2.1.0.
- Não testado: relé de verdade da Cloudflare, webcam e OBS de verdade, placas AMD/Intel, Windows 10.

## Instalar e atualizar
- O .exe se instala sozinho (`setup.rs`): nome com "Setup", ou `/S` / `--updated` (o que o electron-updater manda).
- `update.rs` lê `releases/latest/download/latest.yml` (formato do electron-builder), confere tamanho e sha512 e instala ao reiniciar, fechar ou abrir.
- Lançar: subir `version` no `Cargo.toml`; compilar SEM `teste`, com `--target-dir target/publico` e `RUSTFLAGS` = `-C target-feature=+crt-static`
  e `--remap-path-prefix` (sem o nome do usuário no .exe); release `vX.Y.Z` com `ScreenPLAY-Setup-X.Y.Z.exe` e `latest.yml`.

## Testes (`cargo build --features teste --bins --examples` antes)
- `troca.mjs` (2.1.0 empacotada → Rust → próxima), `junto.mjs [rust|atual] [rele]`, `grandes.mjs <rr|ar|ra|rele|extra|gb|junto|muda>`, `extras.mjs`,
  `obs.mjs`, `janelas.mjs`, `reabre.mjs`, `gasto.mjs`, `gasto_camera.mjs`.
- `sala/*.mjs`: os que usam a Electron (3, 4, 6, 12, 13) um por vez, porque dividem a mesma pasta de teste.
- `apoio/ponto3.exe` sai de `ponto3.cs` (csc do Windows). Travou? `SP_PILHA=1` mostra onde cada thread parou.

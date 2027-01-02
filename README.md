# ScreenPLAY

Transmita a tela do seu PC para os amigos: um monitor, todos juntos, só uma janela, a câmera ou só o áudio de um programa, com ou sem o som do PC. **A câmera e o microfone só ligam se você escolher.**

## Baixar

👉 **[Baixar a versão mais nova](../../releases/latest)** — clique em `ScreenPLAY-Setup-x.y.z.exe`.

Na primeira vez o Windows pode mostrar "O Windows protegeu o computador": clique em **Mais informações → Executar assim mesmo**. Depois disso o ScreenPLAY se atualiza sozinho ao abrir.

## Como usar

1. Abra o ScreenPLAY e crie sua conta (e-mail, senha e um nome de usuário).
2. Clique no **+** no topo e crie um **grupo** — ele já vem com o canal de texto `#geral` e uma sala de transmissão.
3. Clique no nome do grupo → **Convidar pessoas** e mande o código para os amigos. Eles clicam em **Entrar com convite** e colam o código.
4. Converse nos canais de texto. Para transmitir, entre numa **sala de transmissão**, clique em **Transmitir** e escolha a tela inteira (um monitor ou todos juntos), uma janela ou a câmera. O som do PC liga e desliga em Configurações → **Transmissão**.

### Assistindo

- **Entrar sem som:** marque embaixo do botão **Assistir** (ou em Configurações → Transmissão) para a transmissão abrir muda.
- **Só o áudio:** escolha um programa e os amigos ouvem só o som dele, sem ver a janela. Serve até com ele minimizado. Em navegador, vai o som de todas as abas.
- **Dois monitores ou mais:** chegam juntos na mesma transmissão. O botão **Separar monitores** divide em quadros dentro do app ou em janelas do Windows.
- **Tamanho livre:** puxe as bordas para mudar o tamanho e arraste a imagem para mudar de lugar. **Arrumar sozinho** volta ao automático.
- **No OBS:** o botão de link na imagem copia o endereço para uma **Fonte de navegador**.

### Se a sua transmissão travar

Tudo em Configurações → **Transmissão**:

- **Codificador:** deixe em **Placa de vídeo**. O processador só dá conta em PC folgado.
- **Captura rápida:** a placa de vídeo pega a tela sozinha e deixa o processador para o jogo. Liga sozinha no Windows 11 24H2 ou mais novo com placa NVIDIA; nos outros PCs dá para ligar e testar.
- **Qualidade:** com o PC cheio ou dois monitores juntos, **1080p · 30 fps** pesa a metade.

### Grupos e conversa

Só quem criou o grupo cria, renomeia e apaga canais e salas, e troca o nome e a foto do grupo.

Na direita fica a lista de membros do grupo (online e offline, e em que sala cada um está). Clicando em alguém dá pra mandar uma **mensagem privada** — as conversas privadas ficam no **Início** (o logo no canto de cima). No chat dá pra mandar links, imagens e arquivos de até **1 GB** (botão **+**, colar ou arrastar). Acima de 8 MB o arquivo não passa pela nuvem: vai direto do seu PC para o de quem baixar, então deixe o ScreenPLAY aberto até baixarem. Se cair no meio, continua de onde parou. Na engrenagem → **Perfil** você troca sua foto e escolhe um efeito animado para o seu nome.

A imagem vai direto de um PC para o outro (WebRTC). Para os PCs se encontrarem é usado o servidor público gratuito do [PeerJS](https://peerjs.com/). As mensagens dos canais de texto ficam no Firebase.

## Para desenvolver

A partir da 3.0.0 o ScreenPLAY é um programa nativo em **Rust**, na pasta [`rust/`](rust/). Antes era Electron: o código da 2.1.0 continua na raiz, porque os testes usam as duas versões juntas.

```bash
cd rust
cargo build --release   # o .exe em target/release é o app e também o instalador
```

Como lançar uma versão e rodar os testes: [`rust/NOTAS.md`](rust/NOTAS.md). Os apps instalados pegam a versão nova sozinhos.

Contas e grupos: login com e-mail e senha no Firebase (projeto `screenplay-77fc4`); grupos, canais e mensagens no Firestore. As regras de segurança ficam em `firestore.rules` — cole no console do Firebase (Firestore → Regras) sempre que mudarem.

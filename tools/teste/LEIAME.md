# Testes do ScreenPLAY (cópias de desenvolvimento em segundo plano)

Abre duas cópias do app (`TAV_PROFILE=ca` e `cb`, invisíveis: `TAV_HIDDEN=1` = fora da tela, sem barra de tarefas nem foco,
sem mexer no Discord) com uma **conta falsa** injetada pelo CDP — nada do Firebase de verdade — e
câmera/microfone falsos do Chromium. A sala de transmissão entre as duas é real (PeerJS).

    node tools/teste/test1.mjs            # câmera + janela separada pro OBS
    node tools/teste/test2.mjs <pasta>    # tela inteira, fotos e fechar o app
    node tools/teste/test3.mjs            # links do OBS (um Edge invisível faz o papel do OBS)
    node tools/teste/test4.mjs            # vários monitores, separar, entrar sem som, tamanho livre
    node tools/teste/test5.mjs            # captura rápida, preferência no processador, prévia leve
    node tools/teste/test6.mjs            # arquivos grandes: limites, quem pode, erros, cair e continuar
    node tools/teste/test7.mjs            # 1 GB inteiro, com quem baixa fechando o app no meio (usa ~2 GB em Temp)

`SP_EXE=dist/win-unpacked/ScreenPLAY.exe` testa o app já empacotado (faça isso antes de publicar).
`SP_N=1` usa outra dupla de cópias, para rodar dois testes ao mesmo tempo (2 com 4, 6 com 7; o 1 e o 3
medem quadros por segundo e falham se o PC estiver dividido).

Atenção: a câmera falsa `fake_device_1` imita uma câmera de profundidade (Y16) que nenhum
codificador aceita — transmita sempre com a `fake_device_0`.

# Testes do ScreenPLAY (cópias de desenvolvimento em segundo plano)

Abre duas cópias do app (`TAV_PROFILE=ca` e `cb`, minimizadas, janelas separadas fora da tela,
sem mexer no Discord) com uma **conta falsa** injetada pelo CDP — nada do Firebase de verdade — e
câmera/microfone falsos do Chromium. A sala de transmissão entre as duas é real (PeerJS).

    node tools/teste/test1.mjs            # câmera + janela separada pro OBS
    node tools/teste/test2.mjs <pasta>    # tela inteira, fotos e fechar o app
    node tools/teste/test3.mjs            # links do OBS (um Edge invisível faz o papel do OBS)

Atenção: a câmera falsa `fake_device_1` imita uma câmera de profundidade (Y16) que nenhum
codificador aceita — transmita sempre com a `fake_device_0`.

# Toth Preview: notas para o Claude Code

Versão multiplataforma (Windows 10+ e macOS) do [Toth](https://github.com/LestatPirate/toth), a app nativa de macOS em Swift do mesmo autor. Está em **Beta**. O objetivo é ter as mesmas funcionalidades do Toth, com layout adaptado, e um dia poder substituí-lo.

## Como trabalhar com o autor

- Responder em **português de Portugal**.
- **Perguntar em vez de assumir** quando houver dúvida (pedido explícito).
- Trabalhar **por fases**; no fim de cada uma, dizer o que foi verificado e o que não foi.
- **Não fazer commits nem `git push` sem o autor pedir.** Os commits usam o endereço `noreply` do GitHub, nunca o e-mail pessoal.
- Nome, e-mail e conteúdo dos ecrãs do autor são privados: nada disso vai para serviços externos nem para o repositório. A pasta `amostras/` (capturas reais) e `instaladores/` ficam fora do git.
- **Nunca tocar no repositório nem nas versões do Toth para Mac** (`LestatPirate/toth`). O atualizador dele lê `releases/latest` desse repositório; as versões do Preview saem só em `LestatPirate/toth-preview`. Única exceção, pedida pelo autor (9 de dezembro de 2026): a página do Toth (`scripts/site/index.src.html` nesse repositório, gerada com `scripts/build-site.py` para `docs/`) tem uma secção «Toth Preview» cujo botão aponta para `toth-preview/releases/latest`; não precisa de ser mexida a cada versão, só se a descrição mudar.

## Decisões de produto já tomadas

- Tecnologia: Tauri 2 (Rust + WebView), TypeScript simples com Vite, sem framework.
- Ícones da interface **desenhados em SVG por nós** (`src/icons.ts`), sem bibliotecas de ícones de terceiros.
- **O editor de vídeo faz-se por fases** (decidido pelo autor): 1) a base, já feita no Windows: linha de tempo, cortar e juntar, cortar deixando espaço, quebra, mover, copiar e colar, olho e cadeado, zoom, desfazer/refazer, memória ao reabrir, guardar em MP4/GIF/só áudio; 2) também feita no Windows: velocidade (o som é esticado sem mudar de tom, `videoedit::time_stretch`), inverter (cria ficheiros `invertido-N-linha` dentro do pacote), volume e fade por linha, música importada (`importado-N-music.ext`) e narração (`narracao-N-narration.m4a`); 3) também feita no Windows: a tela do vídeo (tamanho e rotação, pelos campos do painel; sem alças sobre o vídeo) e as anotações. As anotações desenham-se no editor de imagem sobre a imagem do instante (modo «Anotar», `src/videoannotate.ts`) e ficam em `anotacoes.capture` dentro do pacote, com os tempos em `edicao.json` (como no Mac). Como o desenho das anotações só existe na interface (Canvas2D), ao sair do modo «Anotar» cada uma é pintada numa camada RGBA que vai para o lado Rust (`video_edit_layer`); a pixelização e o desfoque são refeitos em Rust a cada imagem (`toth_core::videofx`). Reparos (patch, clone, apagar, preencher) não se aplicam ao vídeo. Onde o editor não existe (macOS), os vídeos abrem no leitor simples (`src/player.ts`).
- Windows e macOS saem juntos em cada versão, com o nome «Toth Preview (Beta)». Não se usa a marca «pre-release» do GitHub, porque a app ignora essas versões ao procurar atualizações.
- A referência de comportamento é a app Swift: em caso de dúvida, ver como o Toth faz (o código está em `LestatPirate/toth`).

## A barra do vídeo (decisão do autor, dezembro de 2026)

Um vídeo abre **dentro da janela do editor, no lugar da imagem** (a barra de cima e a faixa da biblioteca continuam à vista; as ferramentas de imagem ficam apagadas) e, por baixo dele, tem um painel flutuante parecido com o do Snagit (`src/videobar.ts`, `#vbar` dentro de `.workspace`): em cima a barra do tempo, com o cursor e as alças a formarem um losango (triângulo verde do início, faixa clara do cursor, triângulo âmbar do fim: desenho e cores pedidos pelo autor; o trecho marcado é azul e as marcas de corte vermelhas), que se mantêm juntos até se arrastar uma alça (é aí que passa a haver trecho marcado); por baixo os tempos e os botões redondos; à direita, «Guardar vídeo». Com um trecho marcado aparece logo por cima dele um menu (Cancelar · Guardar como novo vídeo · Eliminar), como no Snagit. Não há botão de fechar o vídeo: troca-se de item pela faixa da biblioteca. As três peças são desenhos SVG com sombra própria, postas com `translateX` em píxeis (recortes CSS com sombra por filtro deixavam cópias «fantasma» no WKWebView), e nunca se sobrepõem: a alça do início fica sempre 9 px à esquerda do seu instante e a do fim 9 px à direita, que é meia largura do cursor. Ao pegar numa alça guarda-se a distância ao rato, para ela não saltar. Para o arrasto ser fluido só há um salto do leitor de cada vez (`seek`, com o último sítio pedido em espera); as peças mexem-se logo a cada movimento do rato. Funções: reproduzir, imagem anterior/seguinte, tempo, a barra com o cursor e as alças verde (início) e vermelha (fim), cortar o trecho (fica uma marca amarela), desfazer/refazer, velocidade e volume só para rever, guardar a imagem atual como captura (`video_edit_frame`), GIF, vídeo novo na biblioteca e MP4 para uma pasta à escolha (formato `file`), do trecho ou do vídeo todo (`video_edit_export` com `start`/`end`). A linha é sempre escura e só tem ícones: **os nomes das funcionalidades aparecem ao parar o rato** (decisão do autor, também para as ferramentas do editor de imagem). Usa a mesma sessão e os mesmos comandos do editor (`video_edit_open`, `video_edit`): os cortes ficam em `edicao.json`. O editor completo (linha de tempo, velocidade, música, narração, tela, anotações) continua no código mas **não se abre de lado nenhum**: o autor quer estudar depois como voltar a oferecer essas opções a partir desta barra. Falta nesta barra, em relação ao Snagit: juntar vários vídeos e criar uma cópia sem som.

## Estrutura

- `crates/toth-core/`: lógica pura portada do `CaptureCore` do Swift (modelo, formato `.capture`, edição com desfazer/refazer, costura da rolagem, reparação, máscaras de área). Sem dependências de sistema; é aqui que estão quase todos os testes.
- `src-tauri/`: a app (captura, janelas de sobreposição, bandeja, atalho global, OCR, biblioteca, preferências, atualizações, desinstalação).
- `src/`: interface. `main.ts` é o editor; o resto são ferramentas e painéis. O desenho é em Canvas2D; o trabalho pesado de píxeis é feito em Rust.
- Vídeo: `toth-core` tem a parte pura (`audio.rs`: mistura e relógio com pausas; `recording.rs`: o motor, que recebe imagens e áudio e os entrega a um escritor). No Windows, `src-tauri` tem `screenrec.rs` (Windows.Graphics.Capture), `audiorec.rs` (WASAPI), `mp4.rs` (Media Foundation: H.264 + três faixas AAC: mistura, sistema, microfone), `recorder.rs` (junta tudo numa linha de execução) e `videocap.rs` (a sessão: moldura, barra, pacote). Um vídeo é um pacote `Nome.tothvideo` (uma pasta com `video.mp4`, e ainda `preview.png` e `info.json`), como no Mac.
- Editor de vídeo: `toth-core` tem `timeline.rs` (a linha de tempo, portada de `EditTimeline.swift` com os testes do Mac) e `videoedit.rs` (a sessão: operações em JSON, desfazer/refazer, e o `edicao.json` no formato do Mac, guardado dentro do pacote). No Windows, `mediaread.rs` lê imagens e som do vídeo, `videoexport.rs` escreve o resultado e `videoedit.rs` (em `src-tauri`) são os comandos; a interface é `src/videoeditor.ts`. Atenção: o leitor do Windows dá as faixas de áudio por ordem inversa à do ficheiro e não diz o número de cada uma; por isso as três faixas são gravadas com débitos diferentes (`mediaread::TRACK_RATES`) e reconhecidas por aí.
- O formato `.capture` é um ZIP sem compressão com `document.json` **igual ao que o Swift escreve**: os dois têm de abrir os ficheiros um do outro.
- Edição: a interface envia `EditOp` em JSON com `invoke("edit")`; cada alteração é gravada logo.
- Textos: as chaves são as frases em português; `L("frase")`. O inglês vem de `src/i18n/mac-en.json` (dicionário do Mac) e `src/i18n/extra-en.json` (frases só nossas). Frase nova na interface: acrescentar a tradução a `extra-en.json`.

## Comandos

```
npm install
npm run tauri dev                              # app em desenvolvimento
npm run tauri build -- --debug --no-bundle     # compilar para testar
npm run tauri build                            # instalador
cargo test --workspace                         # testes (precisa da pasta dist/: criar vazia se faltar)
npx tsc --noEmit                               # verificar o TypeScript
```

Diagnóstico da gravação: `--record-test <saída.mp4> <segundos> [mic]` grava um canto do ecrã e diz o que ficou no ficheiro. Atenção: grava o que estiver nesse canto do ecrã do autor, seja o que for. Para testar o editor use `--sample-video <saída.mp4> <segundos>`, que cria um vídeo sintético com som, e apague sempre os vídeos de teste. A moldura e a barra da gravação estão protegidas contra captura; na versão de desenvolvimento, a variável de ambiente `TOTH_HUD_VISIVEL=1` deixa-as aparecer em capturas de ecrã para as testar.

Neste PC, o Claude não deve instalar a app (a instalação fica desviada para a pasta do pacote do Claude): quem corre o instalador é o autor.

Autotestes dentro da app (usam pasta, preferências e perfil de WebView de teste): `--render`, `--edit-selftest <cópia.capture> <saída.png>`, `--capture-selftest <pasta> <saída.png>`, `--library-selftest <pasta com 3 .capture e um import.png> <saída.png>`. Uma falha sai no stderr.

## Estado no macOS (o que há para fazer num Mac)

A versão para macOS já se compila e abre num Mac (Rust pelo `rustup` do Homebrew: `export PATH="/opt/homebrew/opt/rustup/bin:$PATH"`; pacote com `npm run tauri build -- --bundles app`). Já feito no Mac:

- **Assinatura**: o pacote compilado sai assinado *ad hoc* (`bundle.macOS.signingIdentity: "-"`, com o runtime reforçado e `Entitlements.plist`); é assim que saem as versões do GitHub, e aí a permissão de ecrã tem de ser reposta a cada atualização. **No Mac do autor instala-se com `scripts/install-mac.sh`** (decisão do autor, 9 de dezembro de 2026): compila, volta a assinar com a identidade local «Toth Release Signing» (a do Toth para Mac, numa keychain própria fora do repositório) e troca o conteúdo de `/Applications/Toth Preview.app` sem mover a pasta. Com essa identidade todas as compilações são a mesma app para o macOS e as permissões mantêm-se; o guião só as repõe quando a assinatura muda.
- **Permissões** (`permission.rs`, `src/permissions.ts`): ao abrir, a app revê as permissões do sistema (`permissions`: gravação de ecrã, necessária, e microfone, opcional) e mostra uma lista só se faltar alguma: cada linha tem o estado à vista (visto verde, âmbar em falta, cinzento recusada) e o botão que a resolve («Autorizar…», «Reiniciar o Toth», «Repor» com `tccutil reset`, «Abrir as Definições»). O pacote é assinado com o runtime reforçado, por isso o microfone tem de estar declarado em `src-tauri/Entitlements.plist` (sem isso o macOS recusa-o em silêncio). O microfone só conta como em falta enquanto não foi pedido (quem o recusou não volta a ser incomodado). A lista acompanha o que se faz nas Definições e fecha-se sozinha. No Windows a lista vem vazia e nada aparece.
- **Textos por sistema** (`src/platform.ts`, ligado ao `i18n.ts`): as frases escrevem-se como no Windows («Ctrl+C», «Explorador», «Reciclagem») e no Mac saem com ⌘, Finder e Lixo. Frase que só faça sentido num sistema: acrescentar o par a `MAC_PHRASES`.
- **Dicas** (`src/tooltip.ts`): o texto continua em `title`, mas quem o mostra somos nós (as dicas do sistema não aparecem de forma fiável na janela da app no Mac). **O painel da direita não tem texto de ajuda à vista** (pedido do autor): uma nota `<p class="note-small">` no painel fica reduzida a um «i» e o texto aparece ao parar o rato.
- **Ícone à escolha**: no Mac muda o do Dock (`applicationIconImage`) e o do pacote no Finder (`NSWorkspace.setIcon`), como `AppIcon.swift`. O Stage Manager só vai buscar o ícone quando a app abre: por isso, ao escolher um ícone, a app reinicia sozinha (`app_relaunch`), com a mesma captura e as Preferências abertas.

- **Vídeo** (gravar, ler, exportar): o gravador (`recorder.rs`), a exportação (`videoexport.rs`) e os comandos do editor (`videoedit.rs`) são os mesmos do Windows, atrás de `#[cfg(video)]` (definido em `build.rs` para Windows e macOS). Por baixo, cada sistema tem a sua camada com a mesma interface: no Mac são `src-tauri/src/mac/{mp4,mediaread,screenrec,audiorec}.rs`, que chamam `src-tauri/macos/tothmedia.m` (Objective-C, compilado pelo `build.rs` com a crate `cc`: AVAssetWriter, AVAssetReader, ScreenCaptureKit para o ecrã e o áudio do sistema, AVCaptureSession para o microfone). Os testes de `mediaread` e `videoexport` correm no Mac. O pacote pede o macOS 13 e tem `src-tauri/Info.plist` com o texto do pedido do microfone. Nas gravações do Mac só a faixa da mistura fica marcada para tocar (como no Toth).

- **Barras flutuantes e a Dock**: a barra da gravação, a da rolagem e a de ações da seleção ficam sempre na zona útil do ecrã (`shots::work_area`, que no Mac lê `NSScreen.visibleFrame`: a Dock pode estar em baixo ou de lado) e as janelas da gravação e da rolagem sobem acima da Dock e da barra de menus (`shots::raise`). Esc cancela a seleção e também a gravação que ainda não começou (`shots::watch_escape`); a gravar, o Esc é da app gravada. O rato não entra no vídeo (decisão do autor), nos dois sistemas. As janelas do Toth não entram no vídeo (confirmado com `--record-test <saída> <segundos> janela`).

- **Ganho da voz** (`toth_core::audio::VoiceGain`, ligado no gravador com `set_voice_gain`): a voz do microfone é levada para perto de metade do volume máximo (até 6×, com limitador), porque uns auriculares entregam-na muito mais baixa do que o som do sistema. Diagnósticos: `--record-test <saída> <segundos> mic` diz o volume de cada faixa do ficheiro; `TOTH_VIDEO_TESTE=<segundos>` faz o percurso da barra da gravação sozinho.
- **Vídeo servido por um servidor interno** (`mediaserver.rs`): no macOS a janela toca os vídeos por `http://127.0.0.1:<porta>/<chave>/…` (campo `mediaUrl` de `video_edit_open`) e não pelo protocolo `asset:` do Tauri, que fechava a app («panic in a function that cannot unwind», numa tarefa do tokio dentro de `wry … url_scheme_handler`) quando o leitor cancelava um pedido a meio, o que acontece ao saltar, pausar ou fechar um vídeo. O servidor escuta só em 127.0.0.1 e só entrega ficheiros registados, cada um atrás de uma chave aleatória. Autoteste da barra: `--videobar-selftest <vídeo.tothvideo> <saída>` (o avanço do vídeo é simulado, porque sem um clique real o sistema recusa tocar).
- **Microfone na barra da gravação** (macOS): ao lado do botão do microfone há um medidor (o volume que ele está a apanhar, antes e durante a gravação) e uma seta que abre a lista de microfones. A escolha fica nas preferências (`videoMicrophoneId`) e aplica-se com `audiorec::set_microphone`; sem escolha vale o que o sistema tem como entrada. Antes de gravar, o medidor vem de uma escuta à parte (`listen_to_microphone`), que dá lugar ao gravador. No Windows não há escolha (a lista vem vazia e a seta não aparece) e o medidor só mexe durante a gravação.
- **Microfone em silêncio**: com o portátil fechado o macOS desliga o microfone interno (chegam blocos certos, mas a zeros). A barra da gravação avisa quando o microfone está ligado e não deu som nenhum ao fim de 3 s.
- **Reabrir pela Dock** (macOS): fechar a janela só a esconde; `RunEvent::Reopen` (clicar no ícone da Dock ou abrir a app outra vez) volta a mostrá-la, a não ser que haja uma seleção ou gravação a decorrer.
- **Renomear** (`library_rename`, `desk::clean_name`): pelo menu da biblioteca e da faixa («Renomear…») e clicando no nome em baixo, no editor. A extensão mantém-se; a sessão aberta fecha-se e a interface reabre pelo caminho novo. Uma captura com outro nome deixa de ter a data no nome: a biblioteca ordena-a pela data do ficheiro.
- **Nova imagem** (botão «+» em cima): «Imagem em branco…» (`new_blank_capture`: tamanho e fundo branco ou transparente) e «Nova imagem da área de transferência» (`new_capture_from_clipboard`, lida no lado Rust com `arboard`).
- **«Copiar» na seleção** (`capture_copy`, ao lado de «Capturar», Ctrl+C): a área vai só para a área de transferência, sem guardar nem abrir o editor.
- Autoteste destas operações: `--ops-selftest <captura> <saída>` com `--library <pasta>`.
- **Editor**: com uma ferramenta de desenho, clicar no objeto selecionado (o acabado de criar) ou noutro do mesmo tipo seleciona-o em vez de criar outro por cima (Alt desenha por cima). A área de trabalho cresce a meio do gesto para acompanhar o que se arrasta para fora (`grow_area_to_content` na pré-visualização; só encolhe no fim) e a vista compensa para a imagem não fugir debaixo do rato.

Para ver a interface sem capturar o ecrã do autor: renderizar `dist/index.html` numa WKWebView fora do ecrã, com um `__TAURI_INTERNALS__` falso.

O resto do que é específico de sistema foi escrito e testado só no Windows. Por verificar e corrigir:

1. Arranque, janela principal, bandeja (barra de menus) e atalho global.
2. Captura: `xcap` precisa da permissão «Gravação de ecrã»; ver se o pedido aparece e se as janelas de sobreposição cobrem cada monitor (incluindo Retina e vários ecrãs).
3. `src-tauri/src/window_shot.rs`: a captura isolada de uma janela (com sombra) só existe no Windows; no Mac devolve `None` e a janela é recortada do ecrã. Falta a versão macOS (ScreenCaptureKit ou `CGWindowListCreateImage`).
4. OCR no Mac: feito com o Vision (`src-tauri/macos/tothocr.m`, português e inglês, como no Toth). Testado com `--ocr` numa imagem sintética e pelo autoteste de captura.
5. Gravação de vídeo no Mac: feita (ver acima). Confirmado com `--record-test`: imagem e áudio do sistema. Por confirmar pelo autor na app instalada: a moldura e a barra no sítio certo (Retina e vários ecrãs), o microfone, gravar uma janela.
6. Editor de vídeo completo (`src/videoeditor.ts`, `src/videoannotate.ts`): a parte de sistema já existe nos dois; a interface está guardada mas não se abre (ver «A barra do vídeo»).
6. Captura com rolagem no Mac: a área é pedida em pontos e recortada em píxeis (`capture::grab_region`), porque num ecrã Retina pedir em píxeis dava uma área fora do ecrã e nenhuma captura chegava. Antes da correção o autoteste falhava sempre com o ecrã do portátil (escala 2); depois passou duas vezes, mas o ecrã ligado mudou para o externo (escala 1) a meio, por isso o caso Retina ficou por confirmar pelo autor. Se a captura falhar seguidamente durante 1 s, a app diz porquê em vez de ficar calada.
9. Atualização: no Mac abre o `.dmg` descarregado. Desinstalação: apaga os dados; a app fica para arrastar para o Lixo.

Código só de um sistema fica atrás de `#[cfg(windows)]` / `#[cfg(target_os = "macos")]`, com a mesma função pública nos dois.

## Publicar

Enviar uma etiqueta `v*` arranca `.github/workflows/release.yml`: testes, instalador de Windows (NSIS) e de macOS (`.dmg` universal), juntos num **rascunho** de versão. Rever e só depois publicar. A versão está em `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` e `package.json`. Os instaladores não são assinados. Os servidores macOS do GitHub por vezes não arrancam por falta de capacidade: repetir só o trabalho que falhou.

Entre os dois computadores do autor: `git pull` antes de começar, `git push` quando ele pedir.

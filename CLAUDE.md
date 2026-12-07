# Toth Preview: notas para o Claude Code

Versão multiplataforma (Windows 10+ e macOS) do [Toth](https://github.com/LestatPirate/toth), a app nativa de macOS em Swift do mesmo autor. Está em **Beta**. O objetivo é ter as mesmas funcionalidades do Toth, com layout adaptado, e um dia poder substituí-lo.

## Como trabalhar com o autor

- Responder em **português de Portugal**.
- **Perguntar em vez de assumir** quando houver dúvida (pedido explícito).
- Trabalhar **por fases**; no fim de cada uma, dizer o que foi verificado e o que não foi.
- **Não fazer commits nem `git push` sem o autor pedir.** Os commits usam o endereço `noreply` do GitHub, nunca o e-mail pessoal.
- Nome, e-mail e conteúdo dos ecrãs do autor são privados: nada disso vai para serviços externos nem para o repositório. A pasta `amostras/` (capturas reais) e `instaladores/` ficam fora do git.
- **Nunca tocar no repositório nem nas versões do Toth para Mac** (`LestatPirate/toth`). O atualizador dele lê `releases/latest` desse repositório; as versões do Preview saem só em `LestatPirate/toth-preview`.

## Decisões de produto já tomadas

- Tecnologia: Tauri 2 (Rust + WebView), TypeScript simples com Vite, sem framework.
- Ícones da interface **desenhados em SVG por nós** (`src/icons.ts`), sem bibliotecas de ícones de terceiros.
- **O editor de vídeo faz-se por fases** (decidido pelo autor): 1) a base, já feita no Windows: linha de tempo, cortar e juntar, cortar deixando espaço, quebra, mover, copiar e colar, olho e cadeado, zoom, desfazer/refazer, memória ao reabrir, guardar em MP4/GIF/só áudio; 2) também feita no Windows: velocidade (o som é esticado sem mudar de tom, `videoedit::time_stretch`), inverter (cria ficheiros `invertido-N-linha` dentro do pacote), volume e fade por linha, música importada (`importado-N-music.ext`) e narração (`narracao-N-narration.m4a`); 3) também feita no Windows: a tela do vídeo (tamanho e rotação, pelos campos do painel; sem alças sobre o vídeo) e as anotações. As anotações desenham-se no editor de imagem sobre a imagem do instante (modo «Anotar», `src/videoannotate.ts`) e ficam em `anotacoes.capture` dentro do pacote, com os tempos em `edicao.json` (como no Mac). Como o desenho das anotações só existe na interface (Canvas2D), ao sair do modo «Anotar» cada uma é pintada numa camada RGBA que vai para o lado Rust (`video_edit_layer`); a pixelização e o desfoque são refeitos em Rust a cada imagem (`toth_core::videofx`). Reparos (patch, clone, apagar, preencher) não se aplicam ao vídeo. Onde o editor não existe (macOS), os vídeos abrem no leitor simples (`src/player.ts`).
- Windows e macOS saem juntos em cada versão, com o nome «Toth Preview (Beta)». Não se usa a marca «pre-release» do GitHub, porque a app ignora essas versões ao procurar atualizações.
- A referência de comportamento é a app Swift: em caso de dúvida, ver como o Toth faz (o código está em `LestatPirate/toth`).

## A barra do vídeo (decisão do autor, dezembro de 2026)

Um vídeo abre como no Snagit: a imagem e, por baixo, **uma só linha** com tudo (`src/videobar.ts`, `#vbar`): reproduzir, imagem anterior/seguinte, tempo, a barra com o cursor e as alças verde (início) e vermelha (fim), cortar o trecho (fica uma marca amarela), desfazer/refazer, velocidade e volume só para rever, guardar a imagem atual como captura (`video_edit_frame`), GIF, vídeo novo na biblioteca e MP4 para uma pasta à escolha (formato `file`), do trecho ou do vídeo todo (`video_edit_export` com `start`/`end`). A linha é sempre escura e só tem ícones: **os nomes das funcionalidades aparecem ao parar o rato** (decisão do autor, também para as ferramentas do editor de imagem). Usa a mesma sessão e os mesmos comandos do editor (`video_edit_open`, `video_edit`): os cortes ficam em `edicao.json`. O editor completo (linha de tempo, velocidade, música, narração, tela, anotações) continua no código mas **não se abre de lado nenhum**: o autor quer estudar depois como voltar a oferecer essas opções a partir desta barra. Falta nesta barra, em relação ao Snagit: juntar vários vídeos e criar uma cópia sem som.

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

- **Assinatura**: o pacote é assinado *ad hoc* (`bundle.macOS.signingIdentity: "-"`). Sem isso fica só com a assinatura do compilador (identificador `toth_preview` em vez do do pacote) e o macOS não associa a permissão «Gravação de ecrã» à app. Com assinatura *ad hoc* cada versão é «outra app» para o macOS: a permissão tem de ser reposta a cada atualização (o guia trata disso). Para a manter entre versões seria preciso assinar no GitHub com um certificado estável, como o Toth para Mac (por decidir pelo autor).
- **Permissão** (`permission.rs`, como `Permissions.swift`): verifica-se ao abrir e antes de capturar; o guia tem «Autorizar…», «Repor a permissão» (`tccutil reset`) e «Reiniciar o Toth».
- **Textos por sistema** (`src/platform.ts`, ligado ao `i18n.ts`): as frases escrevem-se como no Windows («Ctrl+C», «Explorador», «Reciclagem») e no Mac saem com ⌘, Finder e Lixo. Frase que só faça sentido num sistema: acrescentar o par a `MAC_PHRASES`.
- **Dicas** (`src/tooltip.ts`): o texto continua em `title`, mas quem o mostra somos nós (as dicas do sistema não aparecem de forma fiável na janela da app no Mac). **O painel da direita não tem texto de ajuda à vista** (pedido do autor): uma nota `<p class="note-small">` no painel fica reduzida a um «i» e o texto aparece ao parar o rato.
- **Ícone à escolha**: no Mac muda o do Dock (`applicationIconImage`) e o do pacote no Finder (`NSWorkspace.setIcon`), como `AppIcon.swift`. O Stage Manager só vai buscar o ícone quando a app abre: por isso, ao escolher um ícone, a app reinicia sozinha (`app_relaunch`), com a mesma captura e as Preferências abertas.

- **Vídeo** (gravar, ler, exportar): o gravador (`recorder.rs`), a exportação (`videoexport.rs`) e os comandos do editor (`videoedit.rs`) são os mesmos do Windows, atrás de `#[cfg(video)]` (definido em `build.rs` para Windows e macOS). Por baixo, cada sistema tem a sua camada com a mesma interface: no Mac são `src-tauri/src/mac/{mp4,mediaread,screenrec,audiorec}.rs`, que chamam `src-tauri/macos/tothmedia.m` (Objective-C, compilado pelo `build.rs` com a crate `cc`: AVAssetWriter, AVAssetReader, ScreenCaptureKit para o ecrã e o áudio do sistema, AVCaptureSession para o microfone). Os testes de `mediaread` e `videoexport` correm no Mac. O pacote pede o macOS 13 e tem `src-tauri/Info.plist` com o texto do pedido do microfone. Nas gravações do Mac só a faixa da mistura fica marcada para tocar (como no Toth).

Para ver a interface sem capturar o ecrã do autor: renderizar `dist/index.html` numa WKWebView fora do ecrã, com um `__TAURI_INTERNALS__` falso.

O resto do que é específico de sistema foi escrito e testado só no Windows. Por verificar e corrigir:

1. Arranque, janela principal, bandeja (barra de menus) e atalho global.
2. Captura: `xcap` precisa da permissão «Gravação de ecrã»; ver se o pedido aparece e se as janelas de sobreposição cobrem cada monitor (incluindo Retina e vários ecrãs).
3. `src-tauri/src/window_shot.rs`: a captura isolada de uma janela (com sombra) só existe no Windows; no Mac devolve `None` e a janela é recortada do ecrã. Falta a versão macOS (ScreenCaptureKit ou `CGWindowListCreateImage`).
4. OCR no Mac: feito com o Vision (`src-tauri/macos/tothocr.m`, português e inglês, como no Toth). Testado com `--ocr` numa imagem sintética e pelo autoteste de captura.
5. Gravação de vídeo no Mac: feita (ver acima). Confirmado com `--record-test`: imagem e áudio do sistema. Por confirmar pelo autor na app instalada: a moldura e a barra no sítio certo (Retina e vários ecrãs), o microfone, gravar uma janela.
6. Editor de vídeo completo (`src/videoeditor.ts`, `src/videoannotate.ts`): a parte de sistema já existe nos dois; a interface está guardada mas não se abre (ver «A barra do vídeo»).
6. Captura com rolagem: a moldura é uma janela transparente e que ignora cliques (`macOSPrivateApi` está ligado para isso). Confirmar.
9. Atualização: no Mac abre o `.dmg` descarregado. Desinstalação: apaga os dados; a app fica para arrastar para o Lixo.

Código só de um sistema fica atrás de `#[cfg(windows)]` / `#[cfg(target_os = "macos")]`, com a mesma função pública nos dois.

## Publicar

Enviar uma etiqueta `v*` arranca `.github/workflows/release.yml`: testes, instalador de Windows (NSIS) e de macOS (`.dmg` universal), juntos num **rascunho** de versão. Rever e só depois publicar. A versão está em `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` e `package.json`. Os instaladores não são assinados. Os servidores macOS do GitHub por vezes não arrancam por falta de capacidade: repetir só o trabalho que falhou.

Entre os dois computadores do autor: `git pull` antes de começar, `git push` quando ele pedir.

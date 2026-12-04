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
- **Gravação de vídeo e editor de vídeo ficam para o fim.**
- Windows e macOS saem juntos em cada versão, com o nome «Toth Preview (Beta)». Não se usa a marca «pre-release» do GitHub, porque a app ignora essas versões ao procurar atualizações.
- A referência de comportamento é a app Swift: em caso de dúvida, ver como o Toth faz (o código está em `LestatPirate/toth`).

## Estrutura

- `crates/toth-core/`: lógica pura portada do `CaptureCore` do Swift (modelo, formato `.capture`, edição com desfazer/refazer, costura da rolagem, reparação, máscaras de área). Sem dependências de sistema; é aqui que estão quase todos os testes.
- `src-tauri/`: a app (captura, janelas de sobreposição, bandeja, atalho global, OCR, biblioteca, preferências, atualizações, desinstalação).
- `src/`: interface. `main.ts` é o editor; o resto são ferramentas e painéis. O desenho é em Canvas2D; o trabalho pesado de píxeis é feito em Rust.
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

Autotestes dentro da app (usam pasta, preferências e perfil de WebView de teste): `--render`, `--edit-selftest <cópia.capture> <saída.png>`, `--capture-selftest <pasta> <saída.png>`, `--library-selftest <pasta com 3 .capture e um import.png> <saída.png>`. Uma falha sai no stderr.

## Estado no macOS (o que há para fazer num Mac)

A versão para macOS **compila no GitHub mas nunca foi aberta num Mac**. Tudo o que é específico de sistema foi escrito e testado só no Windows. Por verificar e corrigir:

1. Arranque, janela principal, bandeja (barra de menus) e atalho global.
2. Captura: `xcap` precisa da permissão «Gravação de ecrã»; ver se o pedido aparece e se as janelas de sobreposição cobrem cada monitor (incluindo Retina e vários ecrãs).
3. `src-tauri/src/window_shot.rs`: a captura isolada de uma janela (com sombra) só existe no Windows; no Mac devolve `None` e a janela é recortada do ecrã. Falta a versão macOS (ScreenCaptureKit ou `CGWindowListCreateImage`).
4. `src-tauri/src/ocr.rs`: o OCR só existe no Windows (`Windows.Media.Ocr`). Falta a versão macOS com o Vision; `ocr::supported()` passa então a `true`.
5. Captura com rolagem: a moldura é uma janela transparente e que ignora cliques (`macOSPrivateApi` está ligado para isso). Confirmar.
6. Atalhos e textos: a interface mostra «Ctrl»; no Mac deve ser «⌘».
7. Ícone da app à escolha (`appicon.rs`): no Mac deve mudar o ícone do Dock.
8. Atualização: no Mac abre o `.dmg` descarregado. Desinstalação: apaga os dados; a app fica para arrastar para o Lixo.

Código só de um sistema fica atrás de `#[cfg(windows)]` / `#[cfg(target_os = "macos")]`, com a mesma função pública nos dois.

## Publicar

Enviar uma etiqueta `v*` arranca `.github/workflows/release.yml`: testes, instalador de Windows (NSIS) e de macOS (`.dmg` universal), juntos num **rascunho** de versão. Rever e só depois publicar. A versão está em `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` e `package.json`. Os instaladores não são assinados. Os servidores macOS do GitHub por vezes não arrancam por falta de capacidade: repetir só o trabalho que falhou.

Entre os dois computadores do autor: `git pull` antes de começar, `git push` quando ele pedir.

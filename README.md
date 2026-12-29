<p align="center"><img src="docs/brand/TothPreview-256.png" width="128" alt="Toth Preview"></p>

# Toth Preview (Beta)

> **Versão Beta.** Está em desenvolvimento e pode ter falhas: experimente à vontade, mas não conte com ela para trabalho que não possa perder. Problemas e sugestões: [Issues](https://github.com/LestatPirate/toth-preview/issues).

Versão multiplataforma (Windows 10+ e macOS) do [Toth](https://github.com/LestatPirate/toth), em desenvolvimento: captura de ecrã, editor de anotações, biblioteca e reconhecimento de texto.

> **Usa Mac?** O Toth Preview **não substitui ainda o Toth para Mac**. A versão oficial e completa para macOS continua em [LestatPirate/toth](https://github.com/LestatPirate/toth). O Toth Preview para macOS é só para experimentar: instala-se ao lado do Toth (nome e identificador diferentes) e não mexe nele nem nas suas atualizações.

Feita com [Tauri 2](https://tauri.app): núcleo em Rust (`crates/toth-core/` e `src-tauri/`), interface em TypeScript (`src/`).

## Instalar

Os instaladores (Beta) estão em [Releases](https://github.com/LestatPirate/toth-preview/releases). **Não são assinados**, por isso o sistema avisa na primeira abertura:

| Sistema | Ficheiro | Na primeira vez |
| --- | --- | --- |
| Windows 10 e 11 (64 bits) | `Toth.Preview_x.y.z_x64-setup.exe` | No aviso do SmartScreen: «Mais informações» › «Executar mesmo assim». |
| macOS (Apple Silicon e Intel) | `Toth.Preview_x.y.z_universal.dmg` | Arraste para Aplicações; depois botão direito na app › «Abrir». Nas versões recentes do macOS: Definições do Sistema › Privacidade e segurança › «Abrir mesmo assim». Para capturar, o macOS pede a permissão «Gravação de ecrã». |

### O que ainda falta

- **No editor de vídeo (Windows):** já há a linha de tempo, cortes, quebras, mover, copiar e colar, e guardar em MP4, GIF ou só áudio. Também a velocidade (sem mudar o tom), inverter, volume e fade por linha, música importada e narração. E ainda a tela do vídeo (tamanho e rotação) e as anotações sobre o vídeo, com início, fim e «Seguir».
- **Só no macOS**, nesta versão: gravação e edição de vídeo (os vídeos abrem num leitor simples), reconhecimento de texto (capturar texto, texto da imagem, pesquisa pelo texto das capturas) e captura isolada de uma janela com sombra (a janela é recortada do ecrã). A versão para macOS é construída automaticamente e ainda não foi testada num Mac: conte com arestas por limar.

## Desenvolver

Requisitos no Windows: Rust (toolchain MSVC), Microsoft C++ Build Tools («Desktop development with C++»), Node.js LTS e WebView2 (já vem com o Windows 10 1803+ e o Windows 11). No macOS: Rust, Xcode Command Line Tools e Node.js LTS.

```
npm install
npm run tauri dev      # abre a app em modo de desenvolvimento
npm run tauri build    # gera o instalador
cargo test --workspace # testes do núcleo e da app
```

Se a pasta do projeto estiver dentro do OneDrive, ponha a pasta de compilação do Rust fora dele com um `.cargo/config.toml` local (não vai para o git):

```toml
[build]
target-dir = "C:/caminho/fora/do/OneDrive/target"
```

## Publicar uma versão

Publicar uma etiqueta `v*` (por exemplo `v0.1.0`) arranca o fluxo [`.github/workflows/release.yml`](.github/workflows/release.yml): corre os testes, constrói o instalador de Windows e o de macOS (universal) e junta-os a um **rascunho** de versão, que só fica público depois de «Publish release». A app procura atualizações nas versões publicadas deste repositório.

## Identidade durante a pré-visualização

- Nome: **Toth Preview**; identificador: `io.github.lestatpirate.toth.preview` (diferente do Toth para Mac, `io.github.lestatpirate.toth`, para os dois coexistirem).
- As versões saem neste repositório, nunca no do Toth para Mac, para o atualizador do Toth não as encontrar.

## Licença

MIT, © 2026 Alex Felizardo. O nome e o logótipo «Toth» não estão abrangidos pela MIT.

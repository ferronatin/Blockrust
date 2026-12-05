# Blockrust

Editor de modelos 3D em blocos (estilo Minecraft) escrito em Rust: uma reescrita nativa do
[Blockbench](https://github.com/JannisX11/blockbench) com foco em velocidade.
Usa [egui](https://github.com/emilk/egui) para a interface e [wgpu](https://wgpu.rs) para o
viewport 3D, e abre e salva o formato `.bbmodel` do Blockbench sem perder dados.

![Blockrust com a interface do Blockbench: modo Editar com um modelo low-poly](docs/screenshot.png)

> **Status: fases 0 a 4 do plano completas**, mais um **servidor MCP e uma Skill** para criar
> modelos no estilo Minecraft e low-poly animados com o Claude e o ChatGPT, e um **assistente
> IA** dentro do editor. Modelagem com cubos e malhas, editor de UV, pintura com camadas,
> animação com editor de curvas, IK, controladores e efeitos, plugins Rhai, e import/export
> Java Block, Bedrock, glTF/GLB e OBJ. Falta FBX. Veja o [roadmap](#roadmap).

## Modelos no estilo Minecraft com IA

![Esqueletos-base do MCP: porco, vaca, lobo, gato, urso, galinha, papagaio, slime, humano, aldeão, chibi, golem, abelha, aranha, peixes, ferramentas e blocos](docs/minecraft-templates.png)

O servidor MCP cria modelos que seguem as regras do Minecraft de verdade, com texturas pixel a
pixel (16 texels por bloco), e a IA confere o resultado antes de entregar.

**Esqueletos-base (`template`).** 30 corpos e peças prontos, com as proporções do jogo, rosto,
iluminação pintada e animações. A IA personaliza em vez de começar do zero:

| template | variações |
| --- | --- |
| `quadruped` | `pig`, `cow`, `wolf`, `cat`, `bear` |
| `biped` | `humanoid`, `villager`, `chibi`, `golem` |
| `bird` · `fish` · `insect` · `slime` | `chicken`, `parrot` · `cod`, `tropical` · `bee`, `spider` · `slime` |
| `item` | `sword`, `pickaxe`, `axe`, `shovel`, `hoe`, `gem` |
| `block` | `crate`, `machine`, `pillar`, `chest`, `plant`, `slab`, `stairs`, `ore` |

Cores por papel (`main`, `dark`, `belly`, `accent`, `eye`...), rostos (`normal`, `cute`, `angry`,
`sleepy`, `glow`, `beady`), material da pelagem e marcas. Partes extras ou trocadas entram por nome.

![Exemplos feitos a partir dos esqueletos: vaca-cogumelo, raposa, cavaleiro, espada de gelo, capivara e golem](docs/minecraft-examples.png)

**Texturas de mob.**
- 32 materiais procedurais com sombras matizadas, entre eles `hide`, `fur`, `feathers`,
  `scales`, `chitin`, `cloth` e `skin` para mobs, além de `stone`, `planks`, `ore`, `metal`,
  `gem` e outros.
- Iluminação pintada como nas texturas vanilla.
- Barriga mais clara e marcas: manchas, listras, faixa nas costas, meias, cabelo.
- Pixel art escrita como texto (`"art"`).

**Revisão automática (`review_model`).** Dá uma nota de 0 a 100 com correções concretas e vai
junto em todo build. Ela aponta:
- textura chapada ou "suja";
- pouco contraste;
- mob sem rosto;
- pivô fora da articulação;
- faces piscando no mesmo plano;
- cubos soltos;
- mob afundando no chão;
- membros que nunca se mexem.

**Animações com vida.** Os presets `walk`, `run`, `idle`, `attack`, `fly`, `look`, `graze`,
`wag`, `swim`, `sit`, `hop`, `swing`, `spin` e `death` já trazem:
- orelhas que balançam atrasadas;
- quadril que gira nos bípedes;
- respiração;
- ataque com antecipação e overshoot;
- rabo com atraso.

**Referência e variantes.**
- `palette_from_image` tira a paleta de um desenho ou foto.
- `make_variants` gera de uma vez variantes de cor e raridades, um set de ferramentas inteiro
  de um material, ou estados de bloco (aberto/fechado, idades de planta) num só blockstate.

**Exportação pronta para o jogo:**
- `java_resource_pack`: modelo, textura, `items/<id>.json`, blockstate e `pack.mcmeta`, mais o
  `.zip`. Com `texture_animation` (`glow`, `shimmer`, `pulse`, `hue`, `flicker`), a textura vira
  um flipbook `.mcmeta`: itens e blocos do Java ganham movimento.
- `bedrock_addon` (`.mcaddon`): mobs com entidade, IA de andar e ovo. **Itens viram
  attachables**: o modelo 3D aparece na mão e pode ser animado.
- `geckolib`: assets e classes Java (Model, Renderer, Entity/Item) para mods Fabric, Forge e
  NeoForge. É assim que **mobs e itens animados chegam ao Java**.
- `gltf` / `glb` para Blender, Unity, Godot e web, com ossos e animações. Também `java_model`,
  OBJ e `.bbmodel`.

Os exemplos ficam em [`skills/blockrust-lowpoly/assets/minecraft`](skills/blockrust-lowpoly/assets/minecraft)
e o guia completo em [`references/minecraft.md`](skills/blockrust-lowpoly/references/minecraft.md).

```sh
echo '{"name": "Porco Pirata", "template": "quadruped", "build": "pig", "face": "angry"}' > porco.json
blockrust-mcp build porco.json porco.bbmodel --png porco.png
blockrust-mcp review porco.bbmodel
blockrust-mcp export porco.bbmodel geckolib porco_mod --namespace meumod
```

## No editor: assistente IA, plugins e glTF

- **Assistente IA** (Ferramentas → Assistente IA, `Ctrl+J`): você escreve "deixa o rabo maior"
  ou "faz uma vaca de cogumelo andando" e o Claude muda o modelo aberto. Ele usa as mesmas
  ferramentas do MCP, confere com renders e a revisão, e cada resposta vira um passo de
  desfazer. Precisa de uma chave da API da Anthropic, digitada no painel (fica só na memória)
  ou na variável `ANTHROPIC_API_KEY`.
- **Plugins** (Arquivo → Extensões...): scripts [Rhai](https://rhai.rs) (`.rhai`) que mudam o
  modelo, cada ação com seu passo de desfazer.
  - Já vêm quatro: arredondar para pixels, pôr no chão e centralizar, redimensionar e renomear
    em sequência.
  - Para instalar outros, coloque os arquivos na pasta `plugins` ao lado do programa ou em
    `~/.config/blockrust/plugins` (Windows: `%APPDATA%\Blockrust\plugins`).
  - Um plugin é um cabeçalho (`// name:`, `// action: id | Nome`) e uma função
    `fn id(project, selected)` que recebe e devolve o `.bbmodel` como mapa.
- **Exportar glTF/GLB** (Arquivo → Exportar → glTF).
- **Aviso de nova versão**: o app consulta a última release no GitHub ao abrir e mostra um link
  na barra de status. Defina `BLOCKRUST_NO_UPDATE_CHECK=1` para desligar.

## Modelos low-poly com IA (MCP + Skill)

![Exemplos gerados pelo servidor MCP: raposa, pinguim, pinheiro, casa-cogumelo e cristal](docs/mcp-examples.png)

O `blockrust-mcp` deixa o Claude, o ChatGPT e outros clientes MCP criarem modelos 3D low-poly
animados ("4D": 3D + animação). O agente descreve o modelo numa spec JSON (partes → formas →
cores da paleta → animações), o servidor monta um `.bbmodel` com ossos, textura de paleta com
sombras matizadas e animações, e devolve uma **imagem de prévia** a cada passo para o agente
corrigir o que vê. A Skill `blockrust-lowpoly` ensina a direção de arte (silhueta, proporções,
paleta, pivôs, animação com peso) e o fluxo de trabalho.

**Ferramentas:** `get_guide`, `list_examples`, `get_example`, `build_model`, `edit_model`,
`get_model`, `render_preview` (vistas e quadros de animação), `review_model`, `make_variants`,
`palette_from_image`, `save_model`, `open_model`, `export_model` (packs Java/Bedrock, GeckoLib,
glTF/GLB, OBJ+MTL+PNG, Bedrock geometry/animation, PNG, bbmodel) e `open_in_app` (abre no
Blockrust, que recarrega o arquivo ao vivo a cada edição). Também há um prompt `lowpoly_model`
e recursos com o guia e os exemplos.

```sh
cargo build --release -p bb-mcp -p blockrust   # gera target/release/blockrust-mcp e blockrust
```

**Claude Desktop** (`claude_desktop_config.json`) ou **Claude Code** (`claude mcp add blockrust -- /caminho/blockrust-mcp --workdir ~/Modelos`):

```json
{"mcpServers": {"blockrust": {"command": "/caminho/para/blockrust-mcp", "args": ["--workdir", "/home/voce/Modelos"]}}}
```

**ChatGPT** (modo desenvolvedor, Configurações → Apps e conectores → Avançado): o ChatGPT só
acessa servidores remotos por HTTPS, então rode o modo HTTP e exponha com um túnel:

```sh
blockrust-mcp --http 127.0.0.1:8848 --workdir ~/Modelos --token SEGREDO
ngrok http 8848        # ou: cloudflared tunnel --url http://127.0.0.1:8848
```

Crie o conector com a URL `https://<seu-túnel>/mcp`. Os arquivos ficam salvos no computador que
roda o servidor. Sem `--token` qualquer pessoa com a URL do túnel pode usar o servidor.

**Skill:** a pasta [`skills/blockrust-lowpoly`](skills/blockrust-lowpoly) segue o padrão Agent
Skills (SKILL.md + referências + exemplos + `agents/openai.yaml`) e funciona no Claude, no
ChatGPT/Codex e em outros agentes. Sem MCP, a Skill usa a linha de comando:

```sh
blockrust-mcp build spec.json raposa.bbmodel --png previa.png --obj raposa.obj
blockrust-mcp render raposa.bbmodel andar.png --view left --animation walk --times 0,0.2,0.4,0.6
blockrust-mcp example fox      # imprime uma spec de exemplo
```

As prévias usam a GPU quando existe e um rasterizador por software (llvmpipe) quando não, então
funcionam também em servidores sem tela.

| Tela inicial | Pintura | Animação |
| --- | --- | --- |
| ![Tela inicial](docs/screenshot-start.png) | ![Modo Pintar](docs/screenshot-paint.png) | ![Modo Animar](docs/screenshot-animate.png) |

## Interface igual à do Blockbench

A interface reproduz a do Blockbench 5.2 em português do Brasil, a partir da estrutura extraída
de um Blockbench rodando (`scripts/dump_blockbench_ui.py` + `scripts/gen_ui_assets.py`):

- **Mesmo tema escuro** (cores do `dark.bbtheme`), fontes Assistant e Montserrat e os mesmos
  ícones (Material Icons, Font Awesome e a fonte de ícones do Blockbench).
- **Barra de título própria** com o logo, os menus e os botões da janela, como o Blockbench no
  Windows; **abas de projeto** (vários modelos abertos, "+" para nova aba, ponto de não salvo).
- **Tela inicial**: lista "Novo" por categoria (Geral, Minecraft, Outros), página do formato com
  alvo e observações, "Criar novo modelo", projetos recentes (lista ou grade, com busca),
  configuração rápida no primeiro uso e arte de abertura (feita com os modelos do servidor MCP).
- **Os mesmos menus** de cada modo (Arquivo, Editar, Transformar, UV, Imagem, Paint, Animação,
  Quadro-chave, Linha do tempo, Exibição, Ferramentas, Visualizar, Ajuda), com ícones e atalhos.
  As ações que o Blockrust ainda não tem aparecem desativadas (cinza), em vez de fingirem que
  funcionam.
- **Mesmas barras de ferramentas** e **seletor de modo** (Editar, Pintar, Exibição para blocos
  Java, Animar), **mesmos painéis nos mesmos lugares**: UV e Texturas à esquerda,
  Transformar/Elemento e Organizador à direita; Cor/Paleta e Camadas no Pintar; Animações,
  Quadro, Variáveis, Osso e Linha do tempo no Animar; Padrão (slots de exibição) no Exibição.
- Botões do visualizador (fotografar modelo, grade, ângulos de câmera) e o eixo XYZ no canto.

## O que já funciona

### Arquivos

- **`.bbmodel`** (Blockbench 4.x e 5.x): abrir, salvar e salvar como, incluindo malhas,
  animações e camadas de textura. O que o Blockrust ainda não edita (locators, coleções,
  configurações de display) é preservado e regravado igual.
  Arquivos antigos com grupos dentro do outliner (< 5.0) são convertidos para o layout 5.0.
- **Java Block/Item (`.json`)**: importar e exportar (texturas por id, rotação em um eixo ou
  livre, rescale, UV automático, busca de texturas no resource pack).
- **Bedrock Geometry (`.geo.json`)**: importar e exportar (ossos, box UV e UV por face,
  locators, eixo X espelhado como no Bedrock).
- **Bedrock Animation (`.animation.json`)**: importar e exportar, com pre/post, degraus,
  Catmull-Rom, efeitos (sons, partículas, scripts de timeline), curvas Bézier e IK convertidas
  em keyframes.
- **Bedrock Animation Controllers (`.animation_controllers.json`)**: importar e exportar.
- **OBJ** (`.obj` + `.mtl` + PNG) pela linha de comando e pelo servidor MCP.
- **Recarga automática:** se outro programa (por exemplo o servidor MCP) salvar o `.bbmodel`
  aberto e não houver edições pendentes, o Blockrust recarrega o arquivo mantendo a câmera.

### Modo Edit
- **Viewport wgpu** com MSAA 4x, texturas com filtro nearest, box UV, rotação de UV por face,
  faces desativadas, inflate/stretch, texturas animadas (strips) e o "rescale" dos blocos Java.
- **Hierarquia de ossos** nos formatos Bedrock, entidade modded e genérico: pivô e rotação do
  grupo passam para os filhos, na mesma ordem de Euler do Blockbench (ZYX).
- **Navegação** como no Blockbench: botão esquerdo gira, direito/meio (ou Shift + esquerdo)
  move, roda do mouse dá zoom, `F` enquadra a seleção.
- **Seleção** por clique no viewport (raycast contra cubos rotacionados) ou no outliner;
  Ctrl/Shift adiciona à seleção.
- **Gizmos de mover, redimensionar e girar** (V, S, R) para cubos, malhas, grupos e vértices,
  com snap (1 unidade, Shift = 0,25; rotação em 22,5° no Java Block e 5° nos outros formatos).
- **Malhas**: primitivas cubo, plano, cilindro, esfera (icosfera) e cone; modo de edição (Tab)
  com seleção de vértices, arestas e faces, extrusão (Shift+E), loop cut (Ctrl+R), faca (K) e
  exclusão.
- **Editor de UV**: mover e redimensionar a UV das faces de cubos, mover o offset de box UV e
  mover a UV de faces de malhas, com zoom, grade de pixels e snap em pixels inteiros.
- **Outliner** com grupos dobráveis, visibilidade, arrastar e soltar para reorganizar.
- **Painel de propriedades**: tamanho, posição, pivô, rotação (com a regra de 22,5° do Java
  Block), inflate, box UV, mirror UV, UV offset, shade; pivô e rotação de grupos.
- **Texturas**: importar PNG (embutido no arquivo), criar textura em branco, aplicar à seleção,
  excluir, miniaturas.

### Modo Paint

- **Pincel, borracha, balde e conta-gotas** (B, E, G, I), pintando direto no modelo 3D ou na
  vista 2D da textura, com cor, tamanho, opacidade e tolerância do balde.
- **Camadas** no formato do Blockbench: adicionar, excluir, reordenar, esconder, renomear,
  opacidade e modos de mesclagem (normal, multiplicar, somar, tela, escurecer, clarear,
  diferença).
- **Pincel quadrado ou redondo com suavidade**, e **seleção retangular** (M) que limita o pincel,
  o balde e a borracha; Del apaga os pixels selecionados.

### Modo Animate

- **Linha do tempo** com uma faixa por canal (rotação, posição, escala) de cada osso: clicar ou
  arrastar na régua move o tempo, arrastar keyframes muda o tempo deles, duplo clique cria um
  keyframe, Del apaga.
- **Reprodução** (Espaço) com os modos once, hold e loop, e snapping em quadros por segundo.
- **Gizmo grava keyframes**: girar ou mover um osso cria ou atualiza o keyframe no tempo atual.
- **Interpolação** linear, degrau, Catmull-Rom e Bézier, portada do Blockbench.
- **Molang** nos valores dos keyframes (por exemplo `math.sin(q.anim_time * 360) * 20`), com
  funções `math.*`, variáveis, `return`, ternário e `??`.
- **Editor de curvas** (Graph): os valores de cada eixo como curvas no tempo; arrastar keyframes
  muda tempo e valor, e as alças Bézier moldam a curva.
- **Efeitos:** faixas de som, partícula e script de timeline, editadas no painel do keyframe.
- **IK com null objects** (FABRIK, portado do Blockbench): o null object anima a posição e a
  cadeia do osso de origem até o alvo segue, com polo opcional e trava da rotação do alvo.
- **Controladores de animação:** estados com animações e pesos (blend), transições com
  condições Molang, scripts de entrada/saída, cross-fade, e prévia ao vivo no viewport com
  variáveis de teste (`q.is_moving = 1`).

### Em todos os modos

- **Desfazer/refazer** de tudo acima, incluindo pinceladas e keyframes. Um arraste inteiro vira um passo só, e o título mostra `*`
  quando há alterações não salvas, com aviso ao fechar.
- Arrastar um `.bbmodel` ou `.png` para a janela abre ou importa.

### Atalhos

| Atalho | Ação |
| --- | --- |
| Ctrl+O / Ctrl+S / Ctrl+Shift+S | Abrir / Salvar / Salvar como |
| Ctrl+Z / Ctrl+Y (ou Ctrl+Shift+Z) | Desfazer / Refazer |
| Ctrl+N / Ctrl+G | Adicionar cubo / grupo |
| Ctrl+D / Del | Duplicar / Excluir |
| Ctrl+A / Esc | Selecionar tudo / Limpar seleção |
| F | Enquadrar seleção (ou o modelo todo) |
| V / S / R | Mover / Redimensionar / Girar |
| Tab | Entrar e sair da edição de malha |
| Shift+E / Ctrl+R / K | Extrudar faces / Loop cut / Faca (edição de malha) |
| M | Seleção retangular (modo Paint) |
| B / E / G / I | Pincel / Borracha / Balde / Conta-gotas (modo Paint) |
| Espaço | Tocar e pausar a animação (modo Animate) |

## Compilar e rodar

**Windows:** baixe `Blockrust-windows-x64.zip` na página de
[Releases](https://github.com/ferronatin/Blockrust/releases) (ou nos artefatos da action
*Release*), extraia e rode `blockrust.exe`. O `blockrust-mcp.exe` é o servidor para o Claude e o
ChatGPT. Para gerar os `.exe` a partir do Linux:
`rustup target add x86_64-pc-windows-gnu && cargo build --release --target x86_64-pc-windows-gnu -p blockrust -p bb-mcp`
(precisa do `mingw-w64`).


Precisa do Rust estável (1.88 ou mais novo).

```sh
cargo run --release                       # abre o editor
cargo run --release -- modelo.bbmodel     # abre um arquivo direto
cargo test --workspace                    # testes (inclui renderização, se houver GPU)
```

No Linux, instale antes `libxkbcommon-dev` e `libwayland-dev` (Debian/Ubuntu).

Renderizar um modelo para PNG sem abrir janela:

```sh
cargo run --release -p bb-render --example render_png -- modelo.bbmodel saida.png 800 600
```

## Desempenho

Medido com `cargo run --release -p bb-render --example bench -- 10000` (10 mil cubos,
arquivo de 8,7 MB) numa máquina virtual de 2 núcleos, sem GPU:

| Etapa | Tempo |
| --- | --- |
| Abrir `.bbmodel` | ~120 ms |
| Salvar `.bbmodel` | ~130 ms |
| Gerar a malha do viewport (120 mil triângulos) | ~16 ms |
| Enviar para a GPU | ~14 ms |

O tempo por quadro no viewport depende da GPU. Nessa máquina a renderização foi por software
(llvmpipe), então o número não diz nada sobre uma placa de vídeo real.

## Arquitetura

Workspace Cargo com um crate por responsabilidade. Interface e ferramentas nunca alteram o
projeto sem passar pelo histórico de undo.

| Crate | Papel | Origem no Blockbench |
| --- | --- | --- |
| `bb-core` | Modelo de dados: projeto, cubos, malhas, grupos, texturas, animações, outliner, transformações e poses | `js/outliner/`, `js/io/project.ts`, `js/animations/animation.js` |
| `bb-formats` | Codecs (trait `Codec`): `.bbmodel`, Java Block, Bedrock geometry | `js/formats/bbmodel.js`, `java/java_block.ts`, `bedrock/bedrock.js` |
| `bb-history` | Undo/redo por "aspectos": copia só o que a edição toca | `js/undo.js` |
| `bb-render` | Malha na CPU, renderização wgpu, câmera orbital, picking (inclusive UV para pintura), modo headless | `js/preview/`, `outliner/types/cube.js`, `mesh.js` |
| `bb-texture` | Camadas, composição, pincel, borracha, balde, conta-gotas | `js/texturing/painter.js`, `layers.ts` |
| `bb-anim` | Molang, interpolação de keyframes, poses, export Bedrock animation | `js/animations/`, `bedrock_animation.js` |
| `bb-mcp` (`blockrust-mcp`) | Spec declarativa de modelos low-poly, textura de paleta, export OBJ, servidor MCP (stdio e HTTP) e CLI | — |
| `bb-app` (`blockrust`) | App eframe: modos Edit/Paint/Animate, painéis, gizmos, editor de UV, linha do tempo | `js/interface/`, `js/modeling/`, `js/animations/timeline.js` |

Decisões que afetam velocidade:

- **Sem reatividade sobre o projeto.** A interface é imediata (egui): nada observa objetos e o
  custo por quadro é o das linhas visíveis.
- **Malha só é refeita quando algo muda.** Um contador de revisão decide; orbitar a câmera só
  redesenha.
- **Transformações calculadas numa passada** pelo outliner (`TransformCache`), e não por busca
  do pai a cada cubo.
- **Undo barato:** cada passo guarda apenas os elementos, grupos ou listas declarados pela
  edição, não o projeto inteiro.
- **Faces agrupadas por textura**, uma troca de textura por lote.

## Roadmap

O plano completo está em
[Blockbench em Rust: plano de reescrita](https://claude.ai/artifact/JuiKxB7PiRD6No7XbC3x5g).

- [x] **Fase 0 · Fundação:** workspace, modelo de dados, codec `.bbmodel` com testes de ida e volta, CI
- [x] **Fase 1 · Viewport, outliner e undo** (núcleo utilizável)
- [x] **Fase 2 · Modelagem:** malhas, gizmos de girar e redimensionar, editor de UV, Java Block e Bedrock geometry
- [x] **Fase 3 · Texturas:** pincel, borracha, balde, conta-gotas, camadas
- [x] **Fase 4 · Animação:** linha do tempo, keyframes, interpolações, Molang, export Bedrock
- [x] Pendências das fases 2 a 4: arestas, loop cut, faca, seleção retangular, pincel redondo e
  suave, editor de curvas, IK, controladores de animação, efeitos e import de `.animation.json`
- [x] **Extra · IA:** servidor MCP e Skill para modelos low-poly animados (Claude e ChatGPT)
- [x] **Interface do Blockbench:** tema, tela inicial, abas, menus, barras e painéis iguais
- [x] **Minecraft com IA:** esqueletos-base, texturas de mob, revisão automática, variantes,
  GeckoLib, attachables, texturas animadas, paleta de referência
- [x] **Editor:** assistente IA, plugins Rhai, exportar glTF/GLB, aviso de atualização,
  release para Windows, Linux e macOS (Intel e Apple Silicon)
- [ ] Ações que ainda aparecem desativadas nos menus (cenas de pré-visualização, imagens de
  referência, configurações, temas claro/contraste, ...)
- [ ] **Fase 5 · Formatos:** FBX, Collada, STL, OptiFine, skins, modelos de armadura
- [ ] **Fase 6 · Plugins WASM e compatibilidade com plugins do Blockbench, versão web e beta**

## Licença

GPL-3.0-or-later, a mesma do Blockbench: este projeto porta lógica do código do Blockbench
(formato `.bbmodel`, geometria dos cubos e malhas, layout de box UV, codecs Java e Bedrock,
interpolação de keyframes, cores de marcação) e por isso é obra
derivada. Blockbench © JannisX11 e colaboradores. Blockrust é um projeto independente, sem
vínculo oficial com o Blockbench.

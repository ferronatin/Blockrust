# Blockrust

Editor de modelos 3D em blocos (estilo Minecraft) escrito em Rust: uma reescrita nativa do
[Blockbench](https://github.com/JannisX11/blockbench) com foco em velocidade.
Usa [egui](https://github.com/emilk/egui) para a interface e [wgpu](https://wgpu.rs) para o
viewport 3D, e abre e salva o formato `.bbmodel` do Blockbench sem perder dados.

![Blockrust editando um modelo Java Block](docs/screenshot.png)

> **Status: fases 0 a 4 do plano.** Modelagem com cubos e malhas, editor de UV, pintura de
> texturas com camadas, animação com keyframes e Molang, e import/export Java Block e Bedrock.
> Ainda faltam IK, controladores de animação, glTF/OBJ/FBX e plugins. Veja o [roadmap](#roadmap).

| Malhas | Pintura | Animação |
| --- | --- | --- |
| ![Editando uma malha](docs/screenshot-mesh.png) | ![Pintando a textura](docs/screenshot-paint.png) | ![Animando um osso](docs/screenshot-animate.png) |

## O que já funciona

### Arquivos

- **`.bbmodel`** (Blockbench 4.x e 5.x): abrir, salvar e salvar como, incluindo malhas,
  animações e camadas de textura. O que o Blockrust ainda não edita (locators, coleções,
  configurações de display, controladores de animação) é preservado e regravado igual.
  Arquivos antigos com grupos dentro do outliner (< 5.0) são convertidos para o layout 5.0.
- **Java Block/Item (`.json`)**: importar e exportar (texturas por id, rotação em um eixo ou
  livre, rescale, UV automático, busca de texturas no resource pack).
- **Bedrock Geometry (`.geo.json`)**: importar e exportar (ossos, box UV e UV por face,
  locators, eixo X espelhado como no Bedrock).
- **Bedrock Animation (`.animation.json`)**: exportar, com curvas Bézier convertidas em
  keyframes.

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
- **Malhas**: primitivas cubo, plano e cilindro; modo de edição (Tab) com seleção de vértices e
  faces, extrusão de faces (Shift+E) e exclusão.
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

### Modo Animate

- **Linha do tempo** com uma faixa por canal (rotação, posição, escala) de cada osso: clicar ou
  arrastar na régua move o tempo, arrastar keyframes muda o tempo deles, duplo clique cria um
  keyframe, Del apaga.
- **Reprodução** (Espaço) com os modos once, hold e loop, e snapping em quadros por segundo.
- **Gizmo grava keyframes**: girar ou mover um osso cria ou atualiza o keyframe no tempo atual.
- **Interpolação** linear, degrau, Catmull-Rom e Bézier, portada do Blockbench.
- **Molang** nos valores dos keyframes (por exemplo `math.sin(q.anim_time * 360) * 20`), com
  funções `math.*`, variáveis, `return`, ternário e `??`.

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
| Shift+E | Extrudar faces selecionadas |
| B / E / G / I | Pincel / Borracha / Balde / Conta-gotas (modo Paint) |
| Espaço | Tocar e pausar a animação (modo Animate) |

## Compilar e rodar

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
- [ ] Pendências das fases 2 a 4: seleção de arestas, loop cut e knife; seleção retangular e
  formas de pincel redondo/suave; editor de curvas, IK, controladores de animação, efeitos
  (sons, partículas) e import de `.animation.json`
- [ ] **Fase 5 · Formatos:** glTF, OBJ, FBX, Collada, STL, OptiFine, skins
- [ ] **Fase 6 · Plugins (WASM), versão web e beta**

## Licença

GPL-3.0-or-later, a mesma do Blockbench: este projeto porta lógica do código do Blockbench
(formato `.bbmodel`, geometria dos cubos e malhas, layout de box UV, codecs Java e Bedrock,
interpolação de keyframes, cores de marcação) e por isso é obra
derivada. Blockbench © JannisX11 e colaboradores. Blockrust é um projeto independente, sem
vínculo oficial com o Blockbench.

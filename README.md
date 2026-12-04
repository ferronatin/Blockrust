# Blockrust

Editor de modelos 3D em blocos (estilo Minecraft) escrito em Rust: uma reescrita nativa do
[Blockbench](https://github.com/JannisX11/blockbench) com foco em velocidade.
Usa [egui](https://github.com/emilk/egui) para a interface e [wgpu](https://wgpu.rs) para o
viewport 3D, e abre e salva o formato `.bbmodel` do Blockbench sem perder dados.

![Blockrust editando um modelo Java Block](docs/screenshot.png)

> **Status: fases 0 e 1 do plano.** Já dá para abrir, editar e salvar modelos de cubos.
> Animação, pintura de texturas, editor de UV e outros formatos ainda não existem.
> Veja o [roadmap](#roadmap).

## O que já funciona

- **Arquivos `.bbmodel`** (Blockbench 4.x e 5.x): abrir, salvar e salvar como. Tudo que o
  Blockrust ainda não edita (animações, malhas, locators, coleções, configurações de display)
  é preservado e regravado igual. Arquivos antigos com grupos dentro do outliner (< 5.0) são
  convertidos para o layout 5.0.
- **Viewport wgpu** com MSAA 4x, texturas com filtro nearest, box UV, rotação de UV por face,
  faces desativadas, inflate/stretch, texturas animadas (strips) e o "rescale" dos blocos Java.
- **Hierarquia de ossos** nos formatos Bedrock, entidade modded e genérico: pivô e rotação do
  grupo passam para os filhos, na mesma ordem de Euler do Blockbench (ZYX).
- **Navegação** como no Blockbench: botão esquerdo gira, direito/meio (ou Shift + esquerdo)
  move, roda do mouse dá zoom, `F` enquadra a seleção.
- **Seleção** por clique no viewport (raycast contra cubos rotacionados) ou no outliner;
  Ctrl/Shift adiciona à seleção.
- **Gizmo de mover** com snap de 1 unidade (Shift = 0,25; Ctrl = livre).
- **Outliner** com grupos dobráveis, visibilidade, arrastar e soltar para reorganizar.
- **Painel de propriedades**: tamanho, posição, pivô, rotação (com a regra de 22,5° do Java
  Block), inflate, box UV, mirror UV, UV offset, shade; pivô e rotação de grupos.
- **Texturas**: importar PNG (embutido no arquivo), aplicar à seleção, excluir, miniaturas.
- **Desfazer/refazer** de tudo acima. Um arraste inteiro vira um passo só, e o título mostra `*`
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
| `bb-core` | Modelo de dados: projeto, cubos, grupos, texturas, outliner, transformações | `js/outliner/`, `js/io/project.ts` |
| `bb-formats` | Codecs (trait `Codec`); por enquanto `.bbmodel` | `js/formats/bbmodel.js` |
| `bb-history` | Undo/redo por "aspectos": copia só o que a edição toca | `js/undo.js` |
| `bb-render` | Malha na CPU, renderização wgpu, câmera orbital, picking, modo headless | `js/preview/`, `outliner/types/cube.js` |
| `bb-app` (`blockrust`) | App eframe: menus, outliner, propriedades, texturas, viewport, gizmo | `js/interface/`, `js/modeling/transform*` |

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
- [ ] Gizmos de girar e escalar, redimensionar cubo pelas faces, snap configurável
- [ ] **Fase 2 · Modelagem:** malhas (vértice/aresta/face), editor de UV, export Java Block e Bedrock geometry
- [ ] **Fase 3 · Texturas:** pincel, borracha, balde, camadas
- [ ] **Fase 4 · Animação:** timeline, keyframes, Molang, controladores, IK
- [ ] **Fase 5 · Formatos:** glTF, OBJ, FBX, Collada, STL, OptiFine, skins
- [ ] **Fase 6 · Plugins (WASM), versão web e beta**

## Licença

GPL-3.0-or-later, a mesma do Blockbench: este projeto porta lógica do código do Blockbench
(formato `.bbmodel`, geometria dos cubos, layout de box UV, cores de marcação) e por isso é obra
derivada. Blockbench © JannisX11 e colaboradores. Blockrust é um projeto independente, sem
vínculo oficial com o Blockbench.

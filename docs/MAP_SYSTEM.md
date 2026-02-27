
# 🗺️ Rustball - Map & Stadium System (Data-Driven Architecture)

Este documento descreve o funcionamento do sistema de arenas personalizáveis do Rustball. Inspirado no formato `.hbs` do Haxball, o motor de jogo delega todas as propriedades físicas (tamanhos, massas, restituição) e visuais (cores, traços) para um arquivo de configuração JSON.

O motor Rustball **não possui regras de campo codificadas (hardcoded)**. O campo é um canvas em branco até que o JSON seja carregado.

---

## 1. O Paradigma Data-Driven

Separar a definição do mapa do motor de física traz três vantagens fundamentais:

1. **Modding e Comunidade:** Jogadores podem criar arenas complexas (futsal, vôlei, corrida) sem alterar o código-fonte do jogo.
2. **Determinismo Seguro:** Ao carregar os mesmos dados iniciais, garantimos que todos os clientes da sessão P2P rodem as mesmas regras físicas.
3. **Escalabilidade:** Prepara o terreno para um futuro "Editor de Mapas Visual", onde o output será apenas um arquivo JSON que o motor já sabe ler.

---

## 2. O Segredo do Determinismo: Decomposição Geométrica (Baking)

Calcular colisões entre círculos em movimento e formas matemáticas complexas (como Elipses) exige resoluções de polinômios de grau superior, o que introduz erros severos de ponto flutuante (Desync) entre diferentes CPUs/Navegadores.

Para resolver isso, o Rustball usa o conceito de **Baking Geométrico no Load Time**:

* O motor de física central (dentro do `update` a 60Hz) sabe lidar apenas com duas primitivas super otimizadas: **Círculos** e **Segmentos (Linhas)**.
* Quando o arquivo JSON declara formas complexas (`Rect`, `Poly`, `Ellipse`, `Arc`), o módulo `stadium.rs` as **decompõe** em dezenas de `Segments` perfeitamente retos *apenas uma vez*, no momento em que o mapa é carregado.
* **O Parâmetro `segments_count`:** Formas curvas exigem que o criador do mapa defina explicitamente a resolução geométrica. Se um arco tem `segments_count: 16`, o Rust calculará (usando `sin` e `cos`) 16 segmentos de reta para formar aquela curva. Isso garante que a gaiola de colisão gerada seja matematicamente idêntica no PC do Host e no PC do Cliente, abolindo o risco de *Desync*.

---

## 3. Filtro de Colisões (Bitmasks Booleanas)

Para permitir que uma "Rede de Gol" segure a bola mas deixe os jogadores passarem, o motor usa **Álgebra Booleana de Bits (Bitmasks)**. Não existem declarações `if (is_ball)` no motor; tudo é resolvido via bits.

Cada entidade física possui duas propriedades de 32-bits (tipicamente `u32`):

* `c_group` (Collision Group): **Quem eu sou?** (A qual categoria pertenço).
* `c_mask` (Collision Mask): **Com quem eu colido?**

### Constantes de Exemplo:

* `C_BALL = 1` (Bit 0)
* `C_RED = 2` (Bit 1)
* `C_BLUE = 4` (Bit 2)
* `C_WALL = 8` (Bit 3)

### A Regra de Colisão (Avaliação em O(1)):

Dois objetos (`A` e `B`) só colidem se a seguinte equação for verdadeira:

```rust
((A.c_mask & B.c_group) != 0) && ((B.c_mask & A.c_group) != 0)

```

Se a equação retornar `0` (falso), o motor de física aborta o cálculo de distância imediatamente (*Early Exit*), economizando CPU.

---

## 4. O Schema JSON do Estádio (Stadium v2)

O arquivo JSON é dividido em configurações globais, propriedades de entidades móveis (bola/players), *traits* (templates reutilizáveis) e a lista de formas geométricas (`shapes`).

### 🎮 Configuração de Física (Data-Driven Gameplay)

**IMPORTANTE:** Todos os parâmetros de física do jogo são definidos **exclusivamente no arquivo JSON do mapa**. Isso garante que:

1. **Determinismo em Multiplayer:** Todos os jogadores em uma sessão P2P usam exatamente as mesmas regras de física
2. **Modding:** Criadores de mapas podem ajustar a jogabilidade sem modificar o código-fonte
3. **Variedade:** Diferentes arenas podem ter velocidades, forças e comportamentos distintos

#### Propriedades do Jogador (`player`):

- `kick_strength`: Força do chute (impulso aplicado à bola)
- `max_speed`: Velocidade máxima de movimentação
- `acceleration`: Taxa de aceleração ao pressionar direções
- `damping`: Fricção/desaceleração natural (0.0 = para instantaneamente, 1.0 = sem fricção)
- `kick_radius`: Raio de alcance do chute
- `kick_speed_factor`: Fator de limitação de velocidade durante o chute (padrão: 0.9). Quando o jogador segura a tecla de chute, sua velocidade máxima é multiplicada por este valor, permitindo controle mais preciso durante chutes
- `radius`, `mass`: Propriedades físicas do círculo de colisão

#### Propriedades da Bola (`ball`):

- `max_speed`: Velocidade máxima permitida
- `damping`: Fricção/desaceleração natural
- `bounciness`: Coeficiente de restituição (elasticidade nas colisões)
- `radius`, `mass`: Propriedades físicas

⚠️ **Nota:** Não existem sliders ou controles in-game para modificar esses valores. Isso previne trapaças em multiplayer e mantém a integridade competitiva.

### Exemplo de Estrutura Padrão:

```json
{
  "name": "Rustball Classic",
  "width": 840.0,
  "height": 400.0,
  "bg_color": "#718c5a",

  "ball": {
    "radius": 10.0,
    "mass": 0.5,
    "damping": 0.99,
    "max_speed": 15.0,
    "bounciness": 0.5,
    "color": "#ffffff"
  },

  "player": {
    "radius": 15.0,
    "mass": 1.0,
    "acceleration": 0.1,
    "max_speed": 5.0,
    "damping": 0.96,
    "kick_strength": 5.0,
    "kick_radius": 25.0,
    "kick_speed_factor": 0.9
  },

  "traits": {
    "goalNet": {
      "physics": { "c_group": ["wall"], "c_mask": ["ball"], "bounciness": 0.1 },
      "visuals": { "visible": true, "border_color": "rgba(255,255,255,0.3)", "border_width": 2 }
    },
    "fieldLine": {
      "physics": { "collision": false },
      "visuals": { "visible": true, "border_color": "#c7e6bd", "border_width": 3 }
    }
  },

  "shapes": [
    {
      "id": "linha_meio_campo",
      "type": "segment",
      "p0": [420.0, 0.0],
      "p1": [420.0, 400.0],
      "trait": "fieldLine"
    },
    {
      "id": "circulo_central",
      "type": "circle",
      "pos": [420.0, 200.0],
      "radius": [70.0],
      "trait": "fieldLine"
    },
    {
      "id": "quina_arredondada_parede",
      "type": "arc",
      "pos": [0.0, 0.0],
      "radius": [50.0, 50.0],
      "start_angle": 180,
      "end_angle": 270,
      "segments_count": 8,
      "physics": { "c_group": ["wall"], "c_mask": ["all"], "bounciness": 0.7 }
    }
  ]
}

```

---

## 5. Pipeline de Renderização Visual vs. Física

Como a física "destrói" as formas complexas convertendo-as em segmentos retos, como o Frontend desenha um círculo perfeito?

O carregador do Estádio (`stadium.rs`) mantém duas listas em memória:

1. **`physics_colliders` (Segmentos e Círculos Primitivos):** Usada pela função `advance_frame` a 60Hz. O JS **nunca** vê esta lista.
2. **`render_shapes` (Os Objetos Originais):** Uma lista otimizada das definições originais do JSON (ex: "Desenhe um círculo no X, Y com raio R e espessura W").

Quando o mapa é carregado, o WASM envia a lista `render_shapes` **uma única vez** para o JavaScript. O arquivo `game.js` salva essa estrutura e usa a API rica do `CanvasRenderingContext2D` (`arc`, `ellipse`, `lineTo`) para desenhar o fundo perfeitamente a 144Hz, independentemente de quantos milhares de microsseguimentos a física esteja usando internamente.

---

### Resumo das Regras para o LLM

Ao implementar o `Stadium` no Rust:

* Use a *crate* `serde` e `serde_json` para o parsing.
* Respeite os valores `trait` (Herança simples). Se um `shape` declara uma propriedade e também um `trait`, a propriedade do `shape` sobrescreve a do `trait`.
* Se `collision: false` ou se `c_mask` for vazio, a forma geométrica **não deve** ser adicionada ao array de `physics_colliders`, existindo apenas no array de `render_shapes` para economizar CPU.

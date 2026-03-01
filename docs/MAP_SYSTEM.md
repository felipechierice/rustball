# 🗺️ Vector Flow - Map & Level System (Generic Architecture)

Este documento descreve a especificação técnica do sistema de mapas do **Vector Flow**.
Diferente do seu predecessor (Haxball), o Vector Flow não possui "regras de esporte" embutidas no mapa. O arquivo de mapa é um container de dados que define **Geometria Física**, **Representação Visual** e **Meta-dados para Scripting**.

O motor é agnóstico ao gênero. Um mapa pode representar um campo de futebol, uma pista de corrida, uma arena de batalha ou uma fase de plataforma.

---

## 1. Filosofia Data-Driven

O mapa (`.json`) é a única fonte de verdade para a construção do mundo estático.
Ao carregar um mapa, o motor realiza três tarefas distintas:

1. **Physics Baking:** Converte formas complexas em primitivas de colisão determinísticas (Círculos e Segmentos).
2. **Visual Extraction:** Gera uma lista de instruções de desenho (Display List) para o Frontend renderizar.
3. **Script Injection:** Carrega propriedades customizadas (`custom_properties`) que ficam disponíveis para o script Lua ler (ex: "Este chão é de gelo", "Esta região mata o jogador").

---

## 2. Determinismo e Geometria (The Bake)

Para garantir que a simulação seja idêntica em todos os clientes (Rollback Netcode), o motor proíbe cálculos geométricos complexos durante o tempo de execução (Runtime).

### O Processo de Baking (Load Time)

Quando `stadium.rs` carrega o JSON:

- **Primitivas (Círculos/Segmentos):** São passadas diretamente para a física.
- **Formas Complexas (Arcos, Elipses):** São decompostas em uma corrente de segmentos retos (_LineStrip_).
- **A Regra da Resolução Explícita:** O JSON **deve** definir `segments_count` para qualquer curva. O motor nunca "adivinha" a suavidade de uma curva baseada no raio. Se o JSON diz 8 segmentos, serão 8 segmentos em qualquer CPU.

---

## 3. Sistema de Colisão Genérico (Bitmasks)

O Vector Flow utiliza um sistema de filtragem por máscaras de bits de 32 canais. Não existem "Times" ou "Bolas" hardcoded. Existem **Camadas (Layers)**.

### Definição de Layers

O JSON define o nome das camadas e o motor as converte para bits.

- `c_group` (Quem sou eu?): Um bit único (ex: `1 << 2`).
- `c_mask` (Com quem colido?): Uma soma de bits (ex: `LAYER_WALL | LAYER_PLAYER`).

**Exemplo de Configuração Genérica:**

- **Shooter:** Layers `Wall`, `Projectile`, `TeamA`, `TeamB`.
- **Racing:** Layers `TrackBoundaries`, `Car`, `OilSpill`.

---

## 4. O Schema JSON (Vector Flow Map Format v1.0)

O arquivo é dividido em configurações globais, definições de camadas, _traits_ (prefabs) e a lista de entidades estáticas e dinâmicas.

### Estrutura Completa:

```json
{
  "meta": {
    "name": "Dungeon Arena",
    "version": "1.0",
    "author": "Community"
  },

  "world": {
    "width": 1200.0,
    "height": 800.0,
    "bg_color": "#1a1a2e",
    "gravity": { "x": 0.0, "y": 0.0 }, // Para plataforma: {x: 0, y: 10}
    "global_damping": 0.99 // Resistência do ar global
  },

  "layers": {
    "wall": 1,
    "player": 2,
    "projectile": 4,
    "trigger": 8
  },

  "traits": {
    "solid_wall": {
      "physics": {
        "c_group": ["wall"],
        "c_mask": ["player", "projectile"],
        "bounciness": 0.5
      },
      "visuals": { "border_color": "#ffffff", "border_width": 2 }
    },
    "kill_zone": {
      "physics": {
        "c_group": ["trigger"],
        "c_mask": ["player"],
        "sensor": true
      }, // Sensor = detecta toque mas não colide
      "custom_properties": { "damage": 100, "effect": "burn" }
    }
  },

  "shapes": [
    // Geometria Estática
    {
      "type": "rect",
      "p0": [0, 0],
      "size": [1200, 50],
      "trait": "solid_wall"
    },
    {
      "type": "arc",
      "pos": [600, 400],
      "radius": [100, 100],
      "start_angle": 0,
      "end_angle": 180,
      "segments_count": 16,
      "trait": "solid_wall"
    }
  ],

  "entities": [
    // Pontos de Spawn e Objetos Dinâmicos Iniciais
    {
      "type": "spawn_point",
      "pos": [100, 400],
      "radius": 15,
      "custom_properties": { "team": "red" }
    },
    {
      "type": "spawn_point",
      "pos": [1100, 400],
      "radius": 15,
      "custom_properties": { "team": "blue" }
    },
    {
      "type": "rigid_body",
      "pos": [600, 400],
      "shape": "circle",
      "radius": 20,
      "mass": 5.0,
      "physics": { "c_group": ["player"], "c_mask": ["wall", "player"] },
      "visuals": { "color": "#ffcc00" },
      "custom_properties": { "is_ball": true } // Lua lê isso para saber que é o objetivo
    }
  ]
}
```

---

## 5. Integração com Scripting (Lua Bridge)

O conceito mais poderoso do Vector Flow é o campo `custom_properties`.
O motor Rust ignora o conteúdo deste campo, mas o disponibiliza para a API Lua.

### Exemplo de Fluxo: Zonas de Perigo (Lava)

1. **No JSON:** O criador do mapa desenha um retângulo vermelho e adiciona `"custom_properties": { "type": "lava", "dps": 10 }`. Configura a física como `sensor: true` (sem colisão física, apenas evento).
2. **No Rust:** O motor detecta a sobreposição dos corpos.
3. **No Script Lua (Hook `OnCollision`):**

```lua
function OnCollision(entity_a, entity_b)
    -- O script lê a propriedade customizada vinda do JSON
    local type = entity_b:GetProperty("type")

    if type == "lava" then
        local damage = entity_b:GetProperty("dps")
        entity_a:ApplyDamage(damage)
    end
end

```

Isso permite criar modos de jogo infinitos (Gelo escorregadio, Portais de Teletransporte, Zonas de Gravidade Zero) sem alterar uma linha do código Rust.

---

## 6. Pipeline de Renderização

Para otimizar a renderização a 144Hz+, o sistema separa os dados estáticos dos dinâmicos.

1. **Static Layer (Background):**

- Ao carregar o mapa, o JS recebe a lista completa de `shapes`.
- O JS desenha isso em um Canvas "Offscreen" ou em uma camada inferior uma única vez (cache).
- Isso inclui linhas do campo, paredes e detalhes visuais.

2. **Dynamic Layer (Entidades):**

- A cada frame, o JS recebe do WASM apenas as posições e rotações das entidades móveis.
- O JS limpa a camada superior do Canvas e desenha os sprites/círculos sobre o background estático.

---

## Resumo das Diretrizes de Implementação

1. **Generics over Specifics:** Nunca use nomes como `goal`, `kick` ou `ball` nas structs do Rust. Use `Region`, `Force`, `Entity`.
2. **Map as Asset:** O mapa é passivo. Ele não contém lógica, apenas dados. A lógica reside nos Scripts Lua que leem esses dados.
3. **Strict Typing:** O parser JSON deve ser rigoroso. Se uma propriedade obrigatória (como `segments_count` em curvas) faltar, o carregamento deve falhar com um erro descritivo para o criador do mapa.
4. **Performance:** `custom_properties` são Strings/JSON. O acesso a elas deve ser otimizado (ex: HashMaps), pois scripts podem lê-las a cada frame.

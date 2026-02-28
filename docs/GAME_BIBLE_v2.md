# 🌌 Vector Flow - Game Design & Technical Bible

## 1. Visão Geral do Projeto

**Vector Flow** é uma **Engine de Jogo Multiplayer P2P Genérica** e Determinística, projetada para rodar no navegador.
Embora seja o sucessor espiritual do _Haxball_, o objetivo do Vector Flow expandiu-se drasticamente: tornar-se a **"Unity do Rollback Web"**.

O motor fornece a infraestrutura de rede e física para criar não apenas jogos de futebol, mas também **Corridas (Drift), Shooters (Top-down/Side-scrolling), Plataformas e Party Games**.

### A Promessa da Marca:

> **"Precision Physics. Seamless Flow."**
> (Física de Precisão. Fluxo sem Costuras.)

---

## 2. Princípios Fundamentais (Core Pillars)

### I. Determinismo Absoluto (Zero Desync)

A regra de ouro do motor: **Dadas as mesmas entradas e o mesmo estado inicial, a simulação deve produzir o exato mesmo resultado bit-a-bit em qualquer cliente.**

- **Proibido:** Uso de `Math.random()`, `Date.now()` ou iteração não-ordenada de HashMaps na lógica de jogo.
- **Obrigatório:** Toda lógica de script (Lua) deve rodar dentro de uma _sandbox_ determinística controlada pelo Rust.

### II. O Silêncio da Rede (Multiplayer via Inputs)

O jogo trafega **apenas Inputs** (bitmasks de teclas) e o número do Tick associado. O motor não sincroniza posições (`x, y`) pela rede. Cada cliente simula o universo inteiro localmente. O **GGRS** garante que todos concordem com o passado, corrigindo divergências via Rollback.

### III. Arquitetura "Engine-First" (Genericidade)

O Core do Rust não conhece regras de "Gol", "Chute" ou "Dano". Ele conhece apenas **Entidades** e **Gatilhos (Hooks)**.

- As regras do jogo são definidas via **Scripts Lua**.
- Os mapas e propriedades físicas são definidos via **JSON**.
- O motor deve ser agnóstico ao gênero do jogo.

---

## 3. Stack Tecnológica

- **Core & Física:** `Rust` (WASM). Motor de física 2D customizado (Círculos, AABB, Raycasting) focado em performance sem Garbage Collection.
- **Netcode (Rollback):** `GGRS`. Gerencia a máquina do tempo (Snapshots, Sync, Rollbacks).
- **Transporte (P2P):** `Matchbox` (WebRTC). Túneis de dados UDP-like entre navegadores.
- **Scripting Logic:** `Lua` (via `mlua` ou similar, compilado para WASM). Permite a criação de modos de jogo (Mods) pela comunidade de forma segura e determinística.
- **Frontend:** `JavaScript` + `HTML5 Canvas`. Renderizador passivo que desenha primitivas geométricas.

---

## 4. Arquitetura de Rede e Tempo (The Flow)

O motor resolve o problema do lag dividindo a realidade em duas camadas:

### Camada Lógica (A Verdade - 60Hz Fixo)

- Controlada pelo Rust + Lua VM.
- Roda a um Timestep fixo de `16.666ms`.
- **Hooks de Script:** A cada Tick, o Rust pergunta ao Lua: _"Quais forças aplicar?"_ e _"Alguém colidiu?"_.
- **Rollback:** Se inputs antigos chegam, o motor restaura a memória do Rust e da VM Lua para um estado anterior e re-executa os scripts até o presente.

### Camada Visual (A Previsão - 144Hz+)

- Controlada pelo JS e Extrapolação WASM.
- O jogador vê uma **Simulação do Futuro**: O Rust clona o estado atual e avança a física (sem rodar lógica pesada de Lua, apenas inércia) por `Ping + Alpha` milissegundos.
- Isso garante movimentos suaves de corpos rígidos (carros, bolas, personagens) mesmo em conexões instáveis.

---

## 5. Regras de Ouro para o LLM (Diretrizes de Desenvolvimento)

Sempre que gerar código, o Assistente deve obedecer:

1. **Separação Física vs. Lógica:** O Rust resolve a física (colisão, repulsão, velocidade). O Lua resolve a regra (gol, pontuação, morte). Nunca coloque regras de jogo hardcoded no Rust (`physics.rs`).
2. **Snapshot Total:** O estado do jogo (`GameState`) deve incluir **tudo** o que é necessário para restaurar o momento: posições das entidades Rust E o estado das variáveis globais do script Lua.
3. **Sandbox de Script:** O Lua nunca deve ter acesso a I/O, Rede ou Relógio do Sistema. Ele só pode interagir com a API fornecida pela Engine (`engine.apply_force`, `engine.spawn_entity`, etc.).
4. **Imutabilidade do Tempo:** O loop principal `update(delta_ms)` deve manter o acumulador de tempo rígido para garantir determinismo entre plataformas.
5. **Entidades Genéricas:** Evite criar structs como `Car` ou `Ball`. Use uma struct `Entity` flexível com componentes (ex: `RigidBody`, `Collider`, `ScriptData`).

---

_Vector Flow: The Universal Engine for Real-Time Multiplayer._

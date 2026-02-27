# ⚽ Rustball (Haxball Clone) - Game Design & Technical Bible

## 1. Visão Geral do Projeto

O **Rustball** é um motor de jogo projetado para replicar a mecânica, a física e a arquitetura de rede do aclamado jogo de navegador **Haxball**.
O objetivo principal não é apenas criar um jogo de futebol de botões, mas sim construir um sistema de **multiplayer competitivo P2P com latência percebida de zero milissegundos**, independentemente da distância entre os jogadores.

Para atingir isso, o jogo abandona o modelo tradicional de Servidor Autoritativo (Client-Server) e adota a arquitetura de **Lockstep com Rollback Determinístico**, combinada com uma técnica agressiva de **Predição e Extrapolação Visual do Futuro**.

---

## 2. Princípios Fundamentais (Core Pillars)

### I. Determinismo Absoluto (Zero Desync)

A regra de ouro do motor: **Dadas as mesmas entradas (inputs) e o mesmo estado inicial, a simulação deve produzir o exato mesmo resultado bit-a-bit em qualquer CPU, navegador ou sistema operacional.**

* **Proibido:** Uso de números aleatórios não-seedados (ex: `Math.random()`), referências a tempo do sistema local (ex: `Date.now()`) dentro da física.
* **Matemática Segura:** Uso de comparações por distâncias ao quadrado (`distance_squared`) para evitar raízes quadradas (`sqrt`) na detecção de colisões sempre que possível.

### II. O Silêncio da Rede (Multiplayer via Inputs)

Estados completos do jogo (posições, velocidades) **não** são trafegados pela rede durante a gameplay normal. O jogo trafega **apenas Inputs** (bitmasks de teclas) e o número do Tick associado. O motor de física local de cada jogador é responsável por calcular o resto.

### III. Data-Driven Design (Orientação a Dados)

Nada de valores físicos ou visuais "chumbados" no código (`hardcoded`). O motor deve ser agnóstico. O tamanho da bola, a cor do campo, a física de quique e as posições dos gols são carregados em tempo de execução através de um arquivo **JSON** (inspirado no formato `.hbs` do Haxball original).

---

## 3. Stack Tecnológica

* **Core & Física:** `Rust` (Compilado para WebAssembly/WASM). Escolhido pela ausência de Garbage Collector (evitando stuttering), performance bruta e rigoroso controle de memória.
* **Netcode (Rollback):** `GGRS` (Good Game Rollback Simulator). Biblioteca nativa em Rust que gerencia a máquina do tempo do jogo (Snapshots, Sync, Rollbacks).
* **Transporte (P2P):** `Matchbox` (WebRTC). Para estabelecer túneis diretos entre os navegadores dos jogadores via DataChannels.
* **Frontend & Renderização:** `JavaScript (ES6)` e `HTML5 Canvas API`. O frontend é uma camada burra e passiva; ele apenas lê posições da memória do WASM e desenha círculos e linhas na tela.

---

## 4. Arquitetura de Rede e Tempo (A Mágica do Haxball)

O motor resolve o problema do lag dividindo a realidade em duas camadas: **Lógica** e **Visual**.

### Camada Lógica (A Verdade Fria - 60Hz Fixo)

* Gerida pelo **GGRS**.
* Roda a um Timestep fixo e inegociável de `16.666ms` (60 Ticks por segundo).
* **Client-Side Prediction:** O jogador local aplica seus próprios inputs instantaneamente.
* **Rollback:** Quando os inputs remotos dos adversários chegam pela rede, o GGRS verifica se eles batem com a predição. Se houver divergência (Desync Temporal), o motor volta no tempo invisivelmente, aplica o input real e re-simula a física em microssegundos até o frame atual.

### Camada Visual (A Mentira Confortável - FPS Variável / 144Hz+)

* Gerida pelo **Frontend JS** via `requestAnimationFrame` + Função de Predição no WASM.
* **Visual Future Simulation (Extrapolação):** Para compensar a latência da internet, o Renderer clona o último estado lógico estável e faz um *Fast-Forward* da física (simula o jogo `N` frames no futuro usando os últimos inputs conhecidos).
* É este "estado fantasma do futuro" que o jogador vê na tela. É por isso que a bola quica na parede perfeitamente mesmo com 200ms de ping.

---

## 5. Regras de Ouro para o LLM (Diretrizes de Desenvolvimento)

Sempre que gerar ou modificar código para este projeto, o Assistente de IA deve obedecer estritamente a estas regras:

1. **Separação Estado vs. Render:** Nunca misture lógica de física com lógica de desenho. O `GameState` não deve conter texturas, cores ou referências ao Canvas. Cores e dados visuais pertencem à camada de configuração (JSON/Stadium) e ao Frontend (JS).
2. **Imutabilidade do Tempo:** Nunca altere a assinatura da função principal `update(delta_ms)`. O acumulador de tempo que garante o *Fixed Timestep* de 60Hz para o GGRS deve ser mantido intocável.
3. **Cuidado com State Clones:** A função de clonar o `GameState` (usada para a Extrapolação Visual a cada frame) deve ser a coisa mais rápida do jogo. Evite alocações no heap (`String`, `Vec` desnecessários) dentro das structs que sofrem cópia profunda (Deep Copy) no loop de renderização.
4. **Resolução de Colisões:** A ordem das colisões importa para o determinismo. (Ex: Sempre resolva Players vs Players, depois Players vs Bola, depois Todos vs Paredes).
5. **Serialização Rápida:** O `GameState` deve ser sempre serializável byte-a-byte (`bincode`) para que o GGRS consiga salvar snapshots em menos de 1ms.
6. **Mecânicas Data-Driven:** Todas as mecânicas de gameplay (como o fator de redução de velocidade durante chute `kick_speed_factor`) devem ser configuráveis via JSON, garantindo flexibilidade sem comprometer o determinismo.

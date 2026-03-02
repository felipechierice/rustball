# 📘 Vector Flow Scripting API (v1.0 Spec)

Esta documentação define os métodos que devem ser expostos para o ambiente Rhai. Todas as funções aqui listadas devem ser determinísticas para garantir a estabilidade do **Rollback Netcode (GGRS)**.

> **Nota:** Em Rhai, `id` refere-se sempre ao `Entity ID` (inteiro). Vetores são representados como Arrays `[x, y]`.

---

## 0. 🎮 Constantes Injetadas Automaticamente

O engine injeta automaticamente algumas constantes no escopo do script para facilitar o acesso a entidades específicas:

| Constante          | Descrição                                                                                                                                           |
| ------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `LOCAL_PLAYER_ID`  | ID da entidade controlada pelo cliente atual. Em multiplayer, cada cliente vê seu próprio jogador. Use para câmera: `camera_track(LOCAL_PLAYER_ID)` |
| `PLAYER1_ID`       | ID do jogador host (controller 0). Sempre o mesmo para todos os clientes.                                                                           |
| `PLAYER2_ID`       | ID do segundo jogador (controller 1). `-1` se não houver segundo jogador.                                                                           |
| `BALL_ID`          | ID da bola do jogo (específico do modo soccer). `-1` se não houver.                                                                                 |
| `INPUT_0`          | Estado dos inputs do controller 0 (bitfield).                                                                                                        |
| `INPUT_1`          | Estado dos inputs do controller 1 (bitfield).                                                                                                        |
| `BTN_1`, `BTN_2`... | Máscaras de bits para verificar botões pressionados.                                                                                                |

> **Importante:** Use `LOCAL_PLAYER_ID` para funcionalidades específicas de cada cliente (como câmera), e `PLAYER1_ID`/`PLAYER2_ID` para lógica de jogo determinística.

---

## 1. 🏗️ Gerenciamento de Entidades (Spawn & Lifecycle)

Permite a criação e destruição dinâmica de objetos durante a partida. Essencial para tiros, drops de itens e construção.

| Assinatura                    | Descrição                                                                                                                               |
| ----------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| `spawn_entity(type_id, x, y)` | Cria uma nova entidade baseada num _template_ definido no JSON ou um padrão (ex: `0`=Bola, `1`=Caixa). Retorna o `id` da nova entidade. |
| `destroy_entity(id)`          | Remove a entidade da simulação imediatamente.                                                                                           |
| `exists(id)`                  | Retorna `true` se a entidade ainda está viva na simulação.                                                                              |
| `get_all_entities()`          | Retorna um Array com todos os `id`s ativos na cena.                                                                                     |

---

## 2. 🚀 Transform & Movimento (Physics Core)

Controle da posição, rotação e velocidade. **Crítico para o modo de espadas (rotação).**

| Assinatura                  | Descrição                                                                          |
| --------------------------- | ---------------------------------------------------------------------------------- |
| `get_pos(id)`               | Retorna `[x, y]`.                                                                  |
| `set_pos(id, x, y)`         | Teletransporta a entidade (Hard Set). Ignora física.                               |
| `get_vel(id)`               | Retorna a velocidade linear `[vx, vy]`.                                            |
| `set_vel(id, vx, vy)`       | Define a velocidade instantânea.                                                   |
| `apply_impulse(id, ix, iy)` | Aplica uma força instantânea (pense em um empurrão ou explosão). Respeita a massa. |
| `apply_force(id, fx, fy)`   | Aplica uma força contínua (para simular vento ou gravidade artificial).            |
| `get_rotation(id)`          | Retorna o ângulo atual em **radianos**.                                            |
| `set_rotation(id, angle)`   | Define a rotação forçada. **Vital para girar espadas/armas.**                      |
| `get_angular_vel(id)`       | Retorna a velocidade de giro.                                                      |
| `set_angular_vel(id, w)`    | Define a velocidade de rotação.                                                    |

---

## 3. 🛡️ Propriedades Físicas (Material & Shape)

Permite alterar "do que o objeto é feito" e "qual o formato dele" em tempo real.

| Assinatura                          | Descrição                                                                                                 |
| ----------------------------------- | --------------------------------------------------------------------------------------------------------- |
| `set_body_type(id, type)`           | Muda entre `0` (Dynamic - move), `1` (Static - parede), `2` (Kinematic - move via script, ignora forças). |
| `set_shape_circle(id, radius)`      | Transforma a colisão da entidade em um círculo.                                                           |
| `set_shape_rect(id, width, height)` | Transforma a colisão em um retângulo. **Vital para espadas e paredes.**                                   |
| `set_restitution(id, val)`          | Define o "Bounce" (Quique). `0.0` = massinha, `1.0` = bola de borracha perfeita.                          |
| `set_mass(id, val)`                 | Define o peso. Objetos mais pesados empurram os leves.                                                    |
| `set_damping(id, linear, angular)`  | Define a resistência do ar. `linear` freia movimento, `angular` freia giro.                               |
| `set_friction(id, val)`             | Define o atrito ao deslizar em outras superfícies.                                                        |

---

## 4. ⚔️ Colisão e Filtragem (Collision Masks)

Fundamental para jogos de combate. Define quem bate em quem.

| Assinatura                            | Descrição                                                                                                                     |
| ------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| `set_collision_group(id, group_bits)` | Define a qual "time" físico a entidade pertence (ex: Players, Tiros, Paredes).                                                |
| `set_collision_mask(id, mask_bits)`   | Define com quais "times" essa entidade deve colidir.                                                                          |
| `set_sensor(id, is_sensor)`           | Se `true`, a entidade detecta colisões mas **não** empurra fisicamente (fantasma). Útil para _zonas de gol_ ou _checkpoints_. |

> **Exemplo Prático (Espada):**
>
> - A Espada tem `Group = WEAPON`.
> - A Espada tem `Mask = ENEMY`.
> - Assim, a espada atravessa o dono (Player) e as paredes, mas acerta o inimigo.

---

## 5. 👁️ Sensores e Queries (Raycast & Area)

Os "olhos" do script. Necessário para IA, tiros instantâneos (Hitscan) e detecção de área.

| Assinatura                         | Descrição                                                                                                            |
| ---------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| `raycast(sx, sy, ex, ey, mask)`    | Lança um raio de `(sx,sy)` até `(ex,ey)`. Retorna um objeto: `#{ hit: bool, id: int, point: [x,y], normal: [x,y] }`. |
| `query_circle(x, y, radius, mask)` | Retorna uma lista de `id`s que estão dentro da área circular. (Útil para explosões).                                 |
| `query_rect(x, y, w, h, mask)`     | Retorna uma lista de `id`s dentro da área retangular. (Útil para zonas de gol).                                      |

---

## 6. 🎨 Visual e Renderização (Appearance)

Personalização visual em tempo real. Essencial para feedback de jogo.

| Assinatura                  | Descrição                                                          |
| --------------------------- | ------------------------------------------------------------------ |
| `set_color(id, hex_color)`  | Muda a cor base (ex: `0xFF0000`).                                  |
| `set_opacity(id, alpha)`    | Define transparência (`0.0` a `1.0`). Útil para fantasmas/stealth. |
| `set_sprite(id, sprite_id)` | **(Futuro)** Define qual textura usar (via ID do Asset Store).     |
| `set_visible(id, bool)`     | Esconde ou mostra a entidade sem destruir a física.                |

---

## 7. 🔗 Joints e Conexões (Physics Constraints)

Para criar veículos, pontes, ragdolls ou mecânicas de "agarrar".

| Assinatura                                  | Descrição                                                               |
| ------------------------------------------- | ----------------------------------------------------------------------- |
| `create_distance_joint(id_a, id_b, length)` | Mantém duas entidades a uma distância fixa (como uma corda rígida).     |
| `create_weld_joint(id_a, id_b)`             | "Solda" duas entidades juntas. Elas se movem e giram como uma só.       |
| `create_revolute_joint(id_a, id_b)`         | Prende duas entidades por um pino, permitindo rotação (rodas, joelhos). |
| `destroy_joint(joint_id)`                   | Quebra a conexão.                                                       |

---

## 8. 🎮 Input e Jogadores

Leitura dos controles para gameplay.

| Assinatura                               | Descrição                                                                            |
| ---------------------------------------- | ------------------------------------------------------------------------------------ |
| `get_players()`                          | Retorna lista de IDs de entidades controladas por jogadores.                         |
| `is_button_down(player_index, btn_code)` | Retorna `true` se o botão está pressionado. (Use constantes `BTN_JUMP`, `BTN_KICK`). |
| `get_axis(player_index)`                 | Retorna vetor `[x, y]` do analógico ou WASD.                                         |
| `get_mouse_pos(player_index)`            | Retorna `[x, y]` da mira do mouse (convertido para coordenadas do mundo).            |

---

## 9. 💾 Estado Global e HUD

Variáveis compartilhadas e interface.

| Assinatura                                 | Descrição                                             |
| ------------------------------------------ | ----------------------------------------------------- |
| `set_global(key, value)`                   | Salva valor no GameState (sincronizado via Rollback). |
| `get_global(key)`                          | Lê valor.                                             |
| `draw_ui_text(x, y, text, color, size)`    | Envia comando para desenhar texto na tela do cliente. |
| `draw_ui_bar(x, y, w, h, fill_pct, color)` | Envia comando para desenhar barra de vida/mana.       |
| `camera_track(entity_id)`                  | Faz a câmera seguir esta entidade automaticamente.    |
| `camera_set_pos(x, y)`                     | Define posição estática da câmera (desativa tracking). |
| `camera_set_zoom(scale)`                   | Define o zoom da câmera (1.0 = padrão, 2.0 = 2x).     |
| `camera_set_smoothing(speed)`              | Define velocidade do follow (0.0-1.0): 0.0 = congelada, 0.1 = suave, 0.3 = responsiva, 1.0 = instantânea. |

---

### Exemplo de Uso: "Modo Gladiador" (Espadas)

Com essa API, o script `gladiator.rhai` seria assim:

```rust
// Ao iniciar
fn init() {
    set_global("game_active", true);
}

fn tick() {
    let players = get_players();

    for pid in players {
        // 1. INPUT: Jogador quer atacar?
        if is_button_down(pid, BTN_ATTACK) {
            // Lógica de ataque (ex: criar hitbox temporária ou girar espada)
            let sword_id = get_global(`sword_${pid}`);
            set_angular_vel(sword_id, 15.0); // Gira rápido
        }

        // 2. ATTACHMENT: Manter espada na mão
        let p_pos = get_pos(pid);
        let angle = get_aim_angle(pid); // Função helper usando get_mouse_pos

        let sword_id = get_global(`sword_${pid}`);

        // Coloca a espada levemente à frente do player
        let offset = 25.0;
        let sx = p_pos[0] + (cos(angle) * offset);
        let sy = p_pos[1] + (sin(angle) * offset);

        // Teleporta e rotaciona a espada (física Kinematic recomendada)
        set_pos(sword_id, sx, sy);
        set_rotation(sword_id, angle);
    }
}

// Evento de colisão (Callback opcional)
fn on_collision(id_a, id_b) {
   // Se espada bateu em player... remove vida
}

```

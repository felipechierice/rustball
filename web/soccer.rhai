// ============================================
// SOCCER MODE - Vector Flow Engine
// ============================================
// Script Rhai que implementa a lógica de futebol estilo Haxball
// 
// API disponível:
//   - get_pos(entity_id) -> {x, y}
//   - get_vel(entity_id) -> {x, y}
//   - get_radius(entity_id) -> float
//   - is_button_pressed(controller_id, button) -> bool
//   - get_global(key) -> float
//   - set_global(key, value)
//   - apply_impulse(entity_id, x, y)
//   - set_vel(entity_id, x, y)
//   - teleport(entity_id, x, y)
//   - distance(x1, y1, x2, y2) -> float
//   - normalize(x, y) -> {x, y}
//   - entity_exists(entity_id) -> bool
//
// Constantes disponíveis:
//   - BTN_UP, BTN_DOWN, BTN_LEFT, BTN_RIGHT
//   - BTN_1, BTN_2, BTN_3
//   - field_width, field_height
// ============================================

// IDs das entidades (definidos pelo mapa)
let PLAYER1_ID = 0;
let PLAYER2_ID = 1;
let BALL_ID = 2;

// Configurações do chute
let KICK_DISTANCE = 5.0;
let KICK_FORCE = 8.0;

// Obtém posições
let p1_pos = get_pos(PLAYER1_ID);
let p2_pos = get_pos(PLAYER2_ID);
let ball_pos = get_pos(BALL_ID);

// Early exit se a bola não existir
if ball_pos == () {
    return;
}

// === Edge Detection (usando global_vars para rastrear estado anterior) ===
// Agora usa um sistema de "já chutou enquanto segurava":
// - Se segurar o botão perto da bola, chuta UMA vez
// - Para chutar de novo, precisa soltar e apertar novamente

let p1_btn_now = is_button_pressed(0, BTN_1);
let p2_btn_now = is_button_pressed(1, BTN_1);

// Flags que indicam se já chutou enquanto mantinha o botão pressionado
let p1_kicked_while_held = get_global("p1_kicked_while_held");
let p2_kicked_while_held = get_global("p2_kicked_while_held");

// Se o botão foi solto, reseta o flag de "já chutou"
if !p1_btn_now {
    set_global("p1_kicked_while_held", 0.0);
    p1_kicked_while_held = 0.0;
}
if !p2_btn_now {
    set_global("p2_kicked_while_held", 0.0);
    p2_kicked_while_held = 0.0;
}

// Pode chutar se: botão pressionado E ainda não chutou nessa "sessão"
let p1_can_kick = p1_btn_now && (p1_kicked_while_held == 0.0);
let p2_can_kick = p2_btn_now && (p2_kicked_while_held == 0.0);

// === Chute Player 1 ===
if p1_pos != () && p1_can_kick {
    let dist = distance(p1_pos.x, p1_pos.y, ball_pos.x, ball_pos.y);
    let p1_radius = get_radius(PLAYER1_ID);
    let ball_radius = get_radius(BALL_ID);
    
    if dist < KICK_DISTANCE + p1_radius + ball_radius {
        let dir_x = ball_pos.x - p1_pos.x;
        let dir_y = ball_pos.y - p1_pos.y;
        let dir = normalize(dir_x, dir_y);
        apply_impulse(BALL_ID, dir.x * KICK_FORCE, dir.y * KICK_FORCE);
        // Marca que já chutou enquanto mantém pressionado
        set_global("p1_kicked_while_held", 1.0);
    }
}

// === Chute Player 2 ===
if p2_pos != () && p2_can_kick {
    let dist = distance(p2_pos.x, p2_pos.y, ball_pos.x, ball_pos.y);
    let p2_radius = get_radius(PLAYER2_ID);
    let ball_radius = get_radius(BALL_ID);
    
    if dist < KICK_DISTANCE + p2_radius + ball_radius {
        let dir_x = ball_pos.x - p2_pos.x;
        let dir_y = ball_pos.y - p2_pos.y;
        let dir = normalize(dir_x, dir_y);
        apply_impulse(BALL_ID, dir.x * KICK_FORCE, dir.y * KICK_FORCE);
        // Marca que já chutou enquanto mantém pressionado
        set_global("p2_kicked_while_held", 1.0);
    }
}

// === Detecção de Gol ===
let ball_radius = get_radius(BALL_ID);

// Gol do time azul (bola entrou completamente pela esquerda)
if ball_pos.x + ball_radius < 0.0 {
    let score_blue = get_global("score_blue");
    set_global("score_blue", score_blue + 1.0);
    
    // Reset da bola para o centro
    teleport(BALL_ID, field_width / 2.0, field_height / 2.0);
    set_vel(BALL_ID, 0.0, 0.0);
    
    // Reset dos jogadores para posições iniciais
    teleport(PLAYER1_ID, 200.0, 200.0);
    set_vel(PLAYER1_ID, 0.0, 0.0);
    teleport(PLAYER2_ID, 640.0, 200.0);
    set_vel(PLAYER2_ID, 0.0, 0.0);
}

// Gol do time vermelho (bola entrou completamente pela direita)
if ball_pos.x - ball_radius > field_width {
    let score_red = get_global("score_red");
    set_global("score_red", score_red + 1.0);
    
    // Reset da bola para o centro
    teleport(BALL_ID, field_width / 2.0, field_height / 2.0);
    set_vel(BALL_ID, 0.0, 0.0);
    
    // Reset dos jogadores para posições iniciais
    teleport(PLAYER1_ID, 200.0, 200.0);
    set_vel(PLAYER1_ID, 0.0, 0.0);
    teleport(PLAYER2_ID, 640.0, 200.0);
    set_vel(PLAYER2_ID, 0.0, 0.0);
}

// === Atualiza tempo de jogo ===
let game_time = get_global("game_time");
set_global("game_time", game_time + (1.0 / 60.0));

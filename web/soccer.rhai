// ============================================
// SOCCER MODE v3.2 - HOLD-TO-KICK + COOLDOWN
// ============================================
// PLAYER1_ID, PLAYER2_ID, BALL_ID injetados pelo Rust
// INPUT_0, INPUT_1, BTN_1 são i64

// === Constantes de Gameplay ===
let KICK_DISTANCE = 25.0;
let KICK_FORCE = 5.0;

// === Cores (RGBA) ===
let COLOR_P1 = 0xFF3333FF;      // Vermelho
let COLOR_P2 = 0x3333FFFF;      // Azul
let COLOR_BALL = 0xFFFF00FF;    // Amarelo
let COLOR_WHITE = 0xFFFFFFFF;   // Branco

// === Validação ===
if PLAYER1_ID < 0 || BALL_ID < 0 { return; }
let has_p2 = PLAYER2_ID >= 0;

// === CONFIGURAÇÃO DA CÂMERA ===
// Cada cliente segue seu próprio player (LOCAL_PLAYER_ID = player controlável por este cliente)
camera_track(LOCAL_PLAYER_ID);
camera_set_smoothing(0.1);    // Follow suave (10% por frame = ~0.16s para 90% da distância)
// Zoom controlado manualmente pelas teclas 1-7 (não definido por script)

// === Posições ===
let p1_pos = get_pos(PLAYER1_ID);
let ball_pos = get_pos(BALL_ID);
if p1_pos == () || ball_pos == () { return; }

let p2_pos = if has_p2 { get_pos(PLAYER2_ID) } else { () };

// === Input ===
let p1_btn = (INPUT_0 % 2) != 0;
let p2_btn = (INPUT_1 % 2) != 0;

// === Sistema "Um Chute Por Press" ===
// kicked = já chutou durante este press (resetado quando solta o botão)
let p1_kicked = get_global("p1_kicked");
let p2_kicked = get_global("p2_kicked");

// Se soltou o botão, reseta a flag de "já chutou"
if !p1_btn { p1_kicked = 0.0; set_global("p1_kicked", 0.0); }
if !p2_btn { p2_kicked = 0.0; set_global("p2_kicked", 0.0); }

// === CHUTE PLAYER 1 ===
let dist_p1 = distance(p1_pos.x, p1_pos.y, ball_pos.x, ball_pos.y);

// Chuta se: botão pressionado E ainda não chutou neste press E está perto
if p1_btn && p1_kicked == 0.0 && dist_p1 < KICK_DISTANCE {
    let dx = ball_pos.x - p1_pos.x;
    let dy = ball_pos.y - p1_pos.y;
    let dir = normalize(dx, dy);
    
    apply_impulse(BALL_ID, dir.x * KICK_FORCE, dir.y * KICK_FORCE);
    set_angular_vel(BALL_ID, 12.0);
    
    // Marca que já chutou neste press
    set_global("p1_kicked", 1.0);
}

// === CHUTE PLAYER 2 (só se existir) ===
if has_p2 && p2_pos != () {
    let dist_p2 = distance(p2_pos.x, p2_pos.y, ball_pos.x, ball_pos.y);
    
    if p2_btn && p2_kicked == 0.0 && dist_p2 < KICK_DISTANCE {
        let dx = ball_pos.x - p2_pos.x;
        let dy = ball_pos.y - p2_pos.y;
        let dir = normalize(dx, dy);
        
        apply_impulse(BALL_ID, dir.x * KICK_FORCE, dir.y * KICK_FORCE);
        set_angular_vel(BALL_ID, -12.0);
        
        set_global("p2_kicked", 1.0);
    }
}

// === Cores (DEPOIS do chute, para flash imediato) ===
// Atualiza p1_kicked/p2_kicked para checar se está segurando
p1_kicked = get_global("p1_kicked");
p2_kicked = get_global("p2_kicked");

// Define cores de preenchimento (sempre iguais)
set_color(PLAYER1_ID, COLOR_P1);
set_color(BALL_ID, COLOR_BALL);
set_border_color(BALL_ID, 0x000000FF); // Preto

// Define cores de borda (branca enquanto segura o botão antes de chutar)
if p1_btn && p1_kicked == 0.0 {
    set_border_color(PLAYER1_ID, COLOR_WHITE);
} else {
    set_border_color(PLAYER1_ID, 0x000000FF); // Preto
}

if has_p2 && p2_pos != () {
    set_color(PLAYER2_ID, COLOR_P2);
    if p2_btn && p2_kicked == 0.0 {
        set_border_color(PLAYER2_ID, COLOR_WHITE);
    } else {
        set_border_color(PLAYER2_ID, 0x000000FF); // Preto
    }
}

// === DETECÇÃO DE GOL ===
let ball_r = get_radius(BALL_ID);

// Gol esquerdo (P2 marca)
if ball_pos.x + ball_r < 0.0 {
    set_global("score_blue", get_global("score_blue") + 1.0);
    
    teleport(BALL_ID, field_width / 2.0, field_height / 2.0);
    set_vel(BALL_ID, 0.0, 0.0);
    set_angular_vel(BALL_ID, 0.0);
    
    teleport(PLAYER1_ID, 200.0, field_height / 2.0);
    set_vel(PLAYER1_ID, 0.0, 0.0);
    if has_p2 {
        teleport(PLAYER2_ID, 640.0, field_height / 2.0);
        set_vel(PLAYER2_ID, 0.0, 0.0);
    }
}

// Gol direito (P1 marca)
if ball_pos.x - ball_r > field_width {
    set_global("score_red", get_global("score_red") + 1.0);
    
    teleport(BALL_ID, field_width / 2.0, field_height / 2.0);
    set_vel(BALL_ID, 0.0, 0.0);
    set_angular_vel(BALL_ID, 0.0);
    
    teleport(PLAYER1_ID, 200.0, field_height / 2.0);
    set_vel(PLAYER1_ID, 0.0, 0.0);
    if has_p2 {
        teleport(PLAYER2_ID, 640.0, field_height / 2.0);
        set_vel(PLAYER2_ID, 0.0, 0.0);
    }
}

// === Timer ===
set_global("game_time", get_global("game_time") + (1.0 / 60.0));

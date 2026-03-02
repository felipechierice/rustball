// ============================================
// HAXBALL CLONE SCRIPT (FUTSAL PHYSICS)
// ============================================

// === Constantes Físicas do Mapa (Sincronizadas com o JSON) ===
let FIELD_W = 840.0;
let FIELD_H = 400.0;
let P_RADIUS = 15.0;
let B_RADIUS = 6.25;

// Haxball Kick: Raio Player + Raio Bola + Margem pequena (4.0)
let KICK_TRIGGER_DIST = P_RADIUS + B_RADIUS + 4.0; 
let KICK_FORCE = 7.0; // Igual ao map_props "kickStrength"

// === Cores ===
let COLOR_P1 = 0xE56E56FF;      // Vermelho Haxball (suave)
let COLOR_P2 = 0x5689E5FF;      // Azul Haxball (suave)
let COLOR_BALL = 0xFFFFFFFF;    // Bola Branca Clássica (ou amarela se preferir)
let COLOR_BALL_BORDER = 0x000000FF; // Borda Preta da Bola
let COLOR_KICK = 0xFFFFFFFF;    // Borda Branca ao chutar

// === Estado Global ===
// match_state: 0 = Jogo, 1 = Gol Marcado (Esperando Reset)
// state_timer: Conta frames para o reset
let match_state = get_global("match_state"); 
let reset_timer = get_global("reset_timer");

// === Inputs ===
let p1_btn = (INPUT_0 % 2) != 0;
let p2_btn = (INPUT_1 % 2) != 0;
let has_p2 = PLAYER2_ID >= 0;

// === Controle de Câmera ===
camera_track(LOCAL_PLAYER_ID);
camera_set_smoothing(0.15); // Um pouco mais suave que 0.1

// === Posições ===
let p1_pos = get_pos(PLAYER1_ID);
let ball_pos = get_pos(BALL_ID);
let p2_pos = if has_p2 { get_pos(PLAYER2_ID) } else { [0.0, 0.0] };

// ==========================================
// LÓGICA DE RESET (GOAL CELEBRATION)
// ==========================================
if match_state == 1.0 {
    // Incrementa timer
    reset_timer = reset_timer + 1.0;
    set_global("reset_timer", reset_timer);

    // Espera 3 segundos (180 frames a 60fps)
    if reset_timer > 180.0 {
        // --- RESETAR POSIÇÕES ---
        teleport(BALL_ID, FIELD_W / 2.0, FIELD_H / 2.0);
        set_vel(BALL_ID, 0.0, 0.0);
        set_angular_vel(BALL_ID, 0.0);
        
        teleport(PLAYER1_ID, 200.0, FIELD_H / 2.0);
        set_vel(PLAYER1_ID, 0.0, 0.0);
        
        if has_p2 {
            teleport(PLAYER2_ID, FIELD_W - 200.0, FIELD_H / 2.0);
            set_vel(PLAYER2_ID, 0.0, 0.0);
        }

        // Volta para o jogo
        set_global("match_state", 0.0);
        set_global("reset_timer", 0.0);
        
        // Reseta flags de chute para evitar disparo acidental no spawn
        set_global("p1_kicked", 1.0); 
        set_global("p2_kicked", 1.0);
    }
    
    // Durante a comemoração, permite movimento mas desabilita lógica de gol
    // O código continua abaixo para permitir cores e movimento, 
    // mas o bloco de "Detecção de Gol" será pulado.
}

// ==========================================
// LÓGICA DE CHUTE (INPUT HANDLING)
// ==========================================

// Flags de "Já chutou neste press"
let p1_kicked = get_global("p1_kicked");
let p2_kicked = get_global("p2_kicked");

// ==========================================
// LIMITAÇÃO DE VELOCIDADE AO SEGURAR CHUTE
// (Mecânica Haxball: velocidade máxima é limitada enquanto segura o botão)
// ==========================================
// Velocidade máxima de equilíbrio (calculada: accel 0.11 / (1 - damping 0.96) = 2.75)
let NORMAL_MAX_SPEED = 2.75;
// Fator de redução de velocidade ao segurar chute (0.5 = metade da velocidade máxima)
let KICK_SPEED_FACTOR = 0.917;
// Velocidade máxima permitida enquanto segura o botão de chute
let KICK_MAX_SPEED = NORMAL_MAX_SPEED * KICK_SPEED_FACTOR;
let KICK_MAX_SPEED_SQ = KICK_MAX_SPEED * KICK_MAX_SPEED;

// Player 1: Limita velocidade continuamente enquanto segura o botão
if p1_btn {
    let p1_vel = get_vel(PLAYER1_ID);
    if p1_vel != () {
        let speed_sq = p1_vel.x * p1_vel.x + p1_vel.y * p1_vel.y;
        // Se velocidade excede o limite, reduz instantaneamente para o máximo permitido
        if speed_sq > KICK_MAX_SPEED_SQ {
            let speed = distance(0.0, 0.0, p1_vel.x, p1_vel.y);
            if speed > 0.001 {
                let scale = KICK_MAX_SPEED / speed;
                set_vel(PLAYER1_ID, p1_vel.x * scale, p1_vel.y * scale);
            }
        }
    }
}

// Player 2: Limita velocidade continuamente enquanto segura o botão
if has_p2 && p2_btn {
    let p2_vel = get_vel(PLAYER2_ID);
    if p2_vel != () {
        let speed_sq = p2_vel.x * p2_vel.x + p2_vel.y * p2_vel.y;
        // Se velocidade excede o limite, reduz instantaneamente para o máximo permitido
        if speed_sq > KICK_MAX_SPEED_SQ {
            let speed = distance(0.0, 0.0, p2_vel.x, p2_vel.y);
            if speed > 0.001 {
                let scale = KICK_MAX_SPEED / speed;
                set_vel(PLAYER2_ID, p2_vel.x * scale, p2_vel.y * scale);
            }
        }
    }
}

// Resetar flag de chute ao soltar botão
if !p1_btn { p1_kicked = 0.0; set_global("p1_kicked", 0.0); }
if !p2_btn { p2_kicked = 0.0; set_global("p2_kicked", 0.0); }

// --- Player 1 Chute ---
if p1_pos != () && ball_pos != () {
    let dist_p1 = distance(p1_pos.x, p1_pos.y, ball_pos.x, ball_pos.y);
    
    // Haxball Logic: Se segurar botão E tocar na bola -> Chuta
    if p1_btn && p1_kicked == 0.0 && dist_p1 < KICK_TRIGGER_DIST {
        let dx = ball_pos.x - p1_pos.x;
        let dy = ball_pos.y - p1_pos.y;
        let dir = normalize(dx, dy); // Vetor unitário
        
        // Aplica força
        apply_impulse(BALL_ID, dir.x * KICK_FORCE, dir.y * KICK_FORCE);
        
        // Efeito visual/físico: Spin na bola (opcional, mas dá um toque legal)
        set_angular_vel(BALL_ID, 10.0);
        
        // Trava chute até soltar botão
        set_global("p1_kicked", 1.0);
    }
}

// --- Player 2 Chute ---
if has_p2 && p2_pos != () && ball_pos != () {
    let dist_p2 = distance(p2_pos.x, p2_pos.y, ball_pos.x, ball_pos.y);
    
    if p2_btn && p2_kicked == 0.0 && dist_p2 < KICK_TRIGGER_DIST {
        let dx = ball_pos.x - p2_pos.x;
        let dy = ball_pos.y - p2_pos.y;
        let dir = normalize(dx, dy);
        
        apply_impulse(BALL_ID, dir.x * KICK_FORCE, dir.y * KICK_FORCE);
        set_angular_vel(BALL_ID, -10.0);
        
        set_global("p2_kicked", 1.0);
    }
}

// ==========================================
// VISUAIS (Feedback de Chute)
// ==========================================
// Cores da bola (aplicadas no JSON e client.js, não precisam ser re-aplicadas aqui)
// set_color(BALL_ID, COLOR_BALL);
// set_border_color(BALL_ID, COLOR_BALL_BORDER);

set_color(PLAYER1_ID, COLOR_P1);
if p1_btn && p1_kicked == 0.0 {
    set_border_color(PLAYER1_ID, COLOR_KICK); // Borda Branca (Carregando/Segurando)
} else {
    set_border_color(PLAYER1_ID, 0x000000FF); // Borda Preta
}

if has_p2 {
    set_color(PLAYER2_ID, COLOR_P2);
    if p2_btn && p2_kicked == 0.0 {
        set_border_color(PLAYER2_ID, COLOR_KICK);
    } else {
        set_border_color(PLAYER2_ID, 0x000000FF);
    }
}

// ==========================================
// DETECÇÃO DE GOL
// ==========================================

// Só checa gol se a bola estiver em jogo (match_state == 0)
if match_state == 0.0 && ball_pos != () {
    
    // Gol Esquerdo (Time Azul Pontua)
    if ball_pos.x < -B_RADIUS {
        set_global("score_blue", get_global("score_blue") + 1.0);
        set_global("match_state", 1.0); // Entra em modo comemoração
        set_global("reset_timer", 0.0);
    }

    // Gol Direito (Time Vermelho Pontua)
    if ball_pos.x > FIELD_W + B_RADIUS {
        set_global("score_red", get_global("score_red") + 1.0);
        set_global("match_state", 1.0); // Entra em modo comemoração
        set_global("reset_timer", 0.0);
    }
}

// Timer de Jogo (apenas incrementa se estiver jogando, ou sempre?)
// No Haxball o tempo corre mesmo no reset, mas para competitivo, 
// geralmente para. Vamos deixar correndo.
set_global("game_time", get_global("game_time") + (1.0 / 60.0));
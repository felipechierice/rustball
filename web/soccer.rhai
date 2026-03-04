// ============================================
// HAXBALL CLONE SCRIPT (FUTSAL PHYSICS)
// ============================================
// Suporta N jogadores (1-6). Times:
// - Time 0 (Vermelho): controller_id 0, 2, 4...
// - Time 1 (Azul): controller_id 1, 3, 5...

// === Constantes Físicas do Mapa (Sincronizadas com o JSON) ===
let FIELD_W = 840.0;
let FIELD_H = 400.0;
let P_RADIUS = 15.0;
let B_RADIUS = 6.25;

// Haxball Kick: Raio Player + Raio Bola + Margem pequena (4.0)
let KICK_TRIGGER_DIST = P_RADIUS + B_RADIUS + 4.0; 
let KICK_FORCE = 7.0; // Igual ao map_props "kickStrength"

// === Cores ===
let COLOR_TEAM_RED = 0xE56E56FF;   // Vermelho Haxball (suave)
let COLOR_TEAM_BLUE = 0x5689E5FF;  // Azul Haxball (suave)
let COLOR_KICK = 0xFFFFFFFF;       // Borda Branca ao chutar

// === Estado Global ===
// match_state: 0 = Jogo, 1 = Gol Marcado (Esperando Reset)
// state_timer: Conta frames para o reset
let match_state = get_global("match_state"); 
let reset_timer = get_global("reset_timer");

// === Descobre Jogadores Dinamicamente ===
let players = get_players();  // Array de IDs de entidades com controller

// === Controle de Câmera ===
camera_track(LOCAL_PLAYER_ID);
camera_set_smoothing(0.15);

// === Posição da Bola ===
let ball_pos = get_pos(BALL_ID);

// ==========================================
// LÓGICA DE RESET (GOAL CELEBRATION)
// ==========================================
if match_state == 1.0 {
    // Incrementa timer
    reset_timer = reset_timer + 1.0;
    set_global("reset_timer", reset_timer);

    // Espera 3 segundos (180 frames a 60fps)
    if reset_timer > 180.0 {
        // --- RESETAR BOLA ---
        teleport(BALL_ID, FIELD_W / 2.0, FIELD_H / 2.0);
        set_vel(BALL_ID, 0.0, 0.0);
        set_angular_vel(BALL_ID, 0.0);
        
        // --- RESETAR TODOS OS JOGADORES ---
        for player_id in players {
            let ctrl = get_controller(player_id);
            if ctrl != () {
                let team = ctrl % 2;  // 0 = vermelho, 1 = azul
                let team_index = ctrl / 2;  // Posição vertical dentro do time
                
                // Posição X baseada no time
                let pos_x = if team == 0 { FIELD_W * 0.25 } else { FIELD_W * 0.75 };
                
                // Posição Y distribuída verticalmente
                let players_in_team = (NUM_PLAYERS + 1 - team) / 2;
                let spacing = FIELD_H / (players_in_team + 1);
                let pos_y = spacing * (team_index + 1);
                
                teleport(player_id, pos_x, pos_y);
                set_vel(player_id, 0.0, 0.0);
            }
        }

        // Volta para o jogo
        set_global("match_state", 0.0);
        set_global("reset_timer", 0.0);
        
        // Reseta flags de chute para todos os jogadores
        for i in 0..6 {
            set_global("p" + i + "_kicked", 1.0);
        }
    }
    
    // Durante a comemoração, permite movimento mas desabilita lógica de gol
    // O código continua abaixo para permitir cores e movimento, 
    // mas o bloco de "Detecção de Gol" será pulado.
}

// ==========================================
// CONSTANTES DE VELOCIDADE PARA MECÂNICA DE CHUTE
// ==========================================
let NORMAL_MAX_SPEED = 2.75;  // accel 0.11 / (1 - damping 0.96)
let KICK_SPEED_FACTOR = 0.917;
let KICK_MAX_SPEED = NORMAL_MAX_SPEED * KICK_SPEED_FACTOR;
let KICK_MAX_SPEED_SQ = KICK_MAX_SPEED * KICK_MAX_SPEED;

// ==========================================
// LÓGICA DE CHUTE E CORES (PARA CADA JOGADOR)
// ==========================================
for player_id in players {
    let ctrl = get_controller(player_id);
    if ctrl == () { continue; }
    
    let controller_id = ctrl;
    let team = controller_id % 2;
    
    // Flag de "Já chutou neste press" (por jogador)
    let kicked_key = "p" + controller_id + "_kicked";
    let player_kicked = get_global(kicked_key);
    
    // Lê input do jogador
    let player_btn = is_button_pressed(controller_id, BTN_1);
    
    // Reseta flag de chute ao soltar botão
    if !player_btn {
        set_global(kicked_key, 0.0);
        player_kicked = 0.0;
    }
    
    // === LIMITAÇÃO DE VELOCIDADE AO SEGURAR CHUTE ===
    if player_btn {
        let player_vel = get_vel(player_id);
        if player_vel != () {
            let speed_sq = player_vel.x * player_vel.x + player_vel.y * player_vel.y;
            if speed_sq > KICK_MAX_SPEED_SQ {
                let speed = distance(0.0, 0.0, player_vel.x, player_vel.y);
                if speed > 0.001 {
                    let scale = KICK_MAX_SPEED / speed;
                    set_vel(player_id, player_vel.x * scale, player_vel.y * scale);
                }
            }
        }
    }
    
    // === CHUTE ===
    let player_pos = get_pos(player_id);
    if player_pos != () && ball_pos != () {
        let dist = distance(player_pos.x, player_pos.y, ball_pos.x, ball_pos.y);
        
        if player_btn && player_kicked == 0.0 && dist < KICK_TRIGGER_DIST {
            let dx = ball_pos.x - player_pos.x;
            let dy = ball_pos.y - player_pos.y;
            let dir = normalize(dx, dy);
            
            apply_impulse(BALL_ID, dir.x * KICK_FORCE, dir.y * KICK_FORCE);
            
            // Spin na bola (direção alterna por time)
            let spin = if team == 0 { 10.0 } else { -10.0 };
            set_angular_vel(BALL_ID, spin);
            
            set_global(kicked_key, 1.0);
        }
    }
    
    // === CORES ===
    let player_color = if team == 0 { COLOR_TEAM_RED } else { COLOR_TEAM_BLUE };
    set_color(player_id, player_color);
    
    if player_btn && player_kicked == 0.0 {
        set_border_color(player_id, COLOR_KICK);
    } else {
        set_border_color(player_id, 0x000000FF);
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
/**
 * Vector Flow - Generic Game Client
 * 
 * Este módulo gerencia:
 * - Carregamento do WASM
 * - Carregamento dinâmico do Stadium (JSON)
 * - Loop de renderização (requestAnimationFrame)
 * - Captura de input do teclado
 * - Comunicação com a engine Rust
 */

// Import WASM module (ajuste o path conforme a build)
let wasm;

// Estado global
let game = null;
let canvas = null;
let ctx = null;
let lastTime = 0;
let frameCount = 0;
let lastFpsUpdate = 0;
let currentFps = 0;

// Fixed Timestep para 60Hz (determinismo)
const FIXED_TIMESTEP = 1000 / 60; // 16.666ms
const MAX_DELTA_TIME = 250; // Trava para evitar "espiral da morte"
let accumulator = 0;

// Estado do input (bitmask)
let inputState = 0;

// Cache de estados para interpolação visual
let previousState = null;
let currentState = null;

// Room ID atual (para multiplayer)
let currentRoomId = null;

// Guard de conexão: impede múltiplas chamadas simultâneas
let isConnecting = false;
let connectionLockTimeout = null;
const CONNECTION_LOCK_TIMEOUT_MS = 15000; // 15s - safety net para não travar botão para sempre

// Sistema de persistência de conexão WebRTC
let networkPollingInterval = null;
const NETWORK_POLL_INTERVAL = 50; // 20Hz de polling de rede (50ms)
let lastConnectionState = 'Disconnected';
let reconnectAttempts = 0;
const MAX_RECONNECT_ATTEMPTS = 5;
const RECONNECT_DELAY = 2000; // 2 segundos entre tentativas
let reconnectTimeout = null;
let lastSuccessfulServer = null;
let lastSuccessfulRoomId = null;
let currentServerIndex = 0;

// ==========================================
// Sistema de Background Game Loop (Web Worker)
// ==========================================
// O Web Worker garante que o game loop continue rodando mesmo
// quando a aba está inativa, mantendo a conexão WebRTC viva
// e a física sincronizada.
let tickWorker = null;
let lastWorkerTick = 0;
let workerTickAccumulator = 0;
let isTabVisible = true;
let backgroundFallbackInterval = null;

// Feedback visual de ação primária (renderização apenas, não afeta física)
let actionPressTimestamp = 0;
const ACTION_INDICATOR_MIN_DURATION = 100; // ms - tempo mínimo que o indicador de ação aparece
let wasActionPressed = false; // para detectar borda de subida do input de ação

// Constantes de input (serão definidas pelo WASM)
let INPUT_UP = 1;
let INPUT_DOWN = 2;
let INPUT_LEFT = 4;
let INPUT_RIGHT = 8;
let INPUT_ACTION = 16;

// Dados visuais do Stadium (carregados dinamicamente)
let stadiumVisuals = null;

// Cores padrão (serão sobrescritas pelo Stadium)
let COLORS = {
    background: '#2d5a27',
    backgroundLines: 'rgba(255, 255, 255, 0.2)',
    actionIndicator: 'rgba(255, 255, 255, 0.7)',
    goal: '#ffffff',
    goalNet: 'rgba(255, 255, 255, 0.3)',
};

// ==========================================
// SISTEMA DE CÂMERA LOCAL
// ==========================================
// A câmera é gerenciada inteiramente pelo JavaScript para:
// - Não ser afetada por rollbacks do GGRS
// - Ter smoothing suave no render loop (60-144Hz)
// - Cada cliente controla sua própria câmera

const camera = {
    // Posição atual da câmera (interpolada)
    x: 420,  // Centro do campo padrão
    y: 200,
    
    // Configurações vindas do script Rhai
    targetId: -1,       // ID da entidade para seguir (-1 = estático)
    smoothing: 0.1,     // Velocidade de interpolação (0.0-1.0)
    zoom: 1.4,          // Nível de zoom
    
    // Níveis de zoom para teclas 1-7
    zoomLevels: [1, 1.2, 1.4, 1.6, 1.8, 2.0, 4],
};

/**
 * Atualiza a câmera para seguir a entidade alvo
 * Deve ser chamado a cada frame de renderização
 * 
 * @param {RustballGame} game - Instância do jogo WASM
 */
function updateCamera(game) {
    if (camera.targetId < 0 || !game) {
        return; // Modo estático ou sem jogo
    }
    
    // Obtém posição REAL (não extrapolada) da entidade alvo
    const realPos = game.get_entity_real_position(camera.targetId);
    
    if (realPos && realPos.length >= 2) {
        const targetX = realPos[0];
        const targetY = realPos[1];
        
        // Aplica interpolação suave (lerp)
        // smoothing: 0.0 = não move, 1.0 = instantâneo
        const factor = Math.max(0, Math.min(1, camera.smoothing));
        camera.x += (targetX - camera.x) * factor;
        camera.y += (targetY - camera.y) * factor;
    }
}

/**
 * Sincroniza configurações de câmera do RenderState
 * Chamado a cada frame para atualizar target, smoothing, zoom do script
 */
function syncCameraSettings(renderState, game) {
    const scriptTargetId = renderState.camera_target_id();
    camera.smoothing = renderState.camera_smoothing();
    camera.zoom = renderState.camera_zoom();
    
    // Se o script setou um target_id válido (>= 0), usa ele
    // Mas verificamos se é o "local player" - nesse caso, cada cliente
    // precisa descobrir qual é SUA entidade local
    if (scriptTargetId >= 0 && game) {
        // Obtém o ID real da entidade do jogador local deste cliente
        const localEntityId = game.get_local_player_entity_id();
        
        // Se o script está tentando seguir uma entidade de jogador,
        // e temos um jogador local válido, seguimos o jogador local
        if (localEntityId >= 0) {
            camera.targetId = localEntityId;
        } else {
            camera.targetId = scriptTargetId;
        }
    } else {
        camera.targetId = scriptTargetId;
    }
}

// Configurações de interpolação
let interpolationEnabled = true;  // Se a interpolação está ativada
let interpolationAlpha = 1.0;  // Multiplicador do alpha de interpolação (0-2, 1.0 = padrão sem lag extra)

/**
 * Inicializa o módulo WASM
 */
async function initWasm() {
    try {
        // Tenta carregar o módulo WASM com cache-busting
        const timestamp = Date.now();
        wasm = await import(`../pkg/rustball.js?v=${timestamp}`);
        await wasm.default();
        
        // Obtém constantes de input
        INPUT_UP = wasm.input_up();
        INPUT_DOWN = wasm.input_down();
        INPUT_LEFT = wasm.input_left();
        INPUT_RIGHT = wasm.input_right();
        INPUT_ACTION = wasm.input_btn1();  // BTN_1 para ação primária
        
        return true;
    } catch (e) {
        return false;
    }
}

/**
 * Configuração do mapa atual carregado
 * Usado para inicialização de entidades baseada no JSON
 */
let currentMapConfig = null;

/**
 * Carrega o Stadium JSON e envia para o WASM
 * @param {string} mapPath - Caminho para o arquivo JSON do mapa
 * @returns {Promise<boolean>} - True se carregou com sucesso
 */
async function loadStadium(mapPath = 'default_map.json') {
    try {
        const response = await fetch(mapPath);
        if (!response.ok) {
            throw new Error(`Failed to fetch ${mapPath}: ${response.status}`);
        }
        const jsonStr = await response.text();
        
        // Guarda configuração do mapa para uso posterior
        currentMapConfig = JSON.parse(jsonStr);
        
        if (game && game.load_stadium) {
            game.load_stadium(jsonStr);
            
            // Obtém dados visuais do stadium
            stadiumVisuals = game.get_stadium_visuals();
            
            // Atualiza cores baseadas no stadium
            if (stadiumVisuals) {
                COLORS.background = stadiumVisuals.bg_color || COLORS.background;
            }
            
            // Configura spawn de peer para multiplayer (propriedades de física do JSON)
            const playerConfig = currentMapConfig.player || {};
            game.set_peer_spawn_config(
                playerConfig.radius ?? 15.0,
                playerConfig.mass ?? 1.0,
                playerConfig.restitution ?? 0.0,
                playerConfig.acceleration ?? 0.1,
                playerConfig.max_speed ?? 5.0,
                playerConfig.damping ?? 0.96
            );
        }
        return true;
    } catch (e) {
        console.error(`Failed to load stadium: ${e.message}`);
        return false;
    }
}

/**
 * Converte cor hexadecimal (#RRGGBB) para RGBA u32 (0xRRGGBBAA)
 * @param {string} hexColor - Cor em formato #RRGGBB ou #RRGGBBAA
 * @returns {number} - Cor como u32 RGBA
 */
function parseColorToRGBA(hexColor) {
    if (!hexColor || typeof hexColor !== 'string') return 0xFFFFFFFF;
    const hex = hexColor.replace('#', '');
    if (hex.length === 6) {
        return parseInt(hex + 'FF', 16);
    } else if (hex.length === 8) {
        return parseInt(hex, 16);
    }
    return 0xFFFFFFFF;
}

/**
 * Carrega um script de lógica de jogo (Rhai) e envia para o WASM
 * @param {string} scriptPath - Caminho para o script Rhai
 */
async function loadGameScript(scriptPath) {
    if (!scriptPath) {
        console.warn('⚠️ No game script path provided');
        return false;
    }
    try {
        const timestamp = Date.now();
        const response = await fetch(`${scriptPath}?v=${timestamp}`);
        if (!response.ok) {
            throw new Error(`Failed to fetch ${scriptPath}: ${response.status}`);
        }
        const scriptStr = await response.text();
        
        if (game && game.load_game_script) {
            game.load_game_script(scriptStr);
            console.log(`✅ Game script loaded: ${scriptPath}`);
        }
        return true;
    } catch (e) {
        console.warn(`⚠️ Could not load game script: ${e.message}`);
        return false;
    }
}

/**
 * Inicializa entidades baseado na configuração do mapa
 * Cria entidades definidas no JSON (ex: player1, player2, ball, etc.)
 * Entidades adicionais podem ser criadas via late-join em multiplayer
 */
function initGameEntities() {
    if (!game || !game.add_entity || !currentMapConfig) return;
    
    const entities = currentMapConfig.entities;
    if (!entities) {
        console.warn('No entities defined in map config');
        return;
    }
    
    // Cria entidade do player 1 se definida
    if (entities.player1) {
        const p1 = entities.player1;
        const color = parseColorToRGBA(p1.color);
        const c_group = p1.c_group ?? 1;
        const c_mask = p1.c_mask ?? 0xFFFFFFFF;
        const p1Id = game.add_entity(p1.x, p1.y, p1.radius, p1.mass, color, p1.controller_id, c_group, c_mask);
        console.log(`Creating player1: id=${p1Id}, c_group=${c_group}, c_mask=${c_mask}`);
        
        // Aplica configurações de física do jogador do JSON
        const playerConfig = currentMapConfig.player;
        if (playerConfig) {
            const restitution = playerConfig.restitution ?? 0.0;
            const damping = playerConfig.damping ?? 0.96;
            const max_speed = playerConfig.max_speed ?? 5.0;
            const acceleration = playerConfig.acceleration ?? 0.1;
            game.set_entity_physics(p1Id, restitution, damping, max_speed, acceleration);
            console.log(`Player1 physics: damping=${damping}, max_speed=${max_speed}, acceleration=${acceleration}`);
        }
    }
    
    // Cria bola se definida
    if (entities.ball) {
        const ball = entities.ball;
        const color = parseColorToRGBA(ball.color);
        const c_group = ball.c_group ?? 4;
        const c_mask = ball.c_mask ?? 0xFFFFFFFF;
        const ballId = game.add_entity(ball.x, ball.y, ball.radius, ball.mass, color, ball.controller_id, c_group, c_mask);
        console.log(`Creating ball: id=${ballId}, c_group=${c_group}, c_mask=${c_mask}`);
        
        // Aplica configurações de física da bola do JSON
        const ballConfig = currentMapConfig.ball;
        if (ballConfig) {
            const restitution = ballConfig.bounciness ?? 0.5;
            const damping = ballConfig.damping ?? 0.99;
            const max_speed = ballConfig.max_speed ?? 15.0;
            game.set_entity_physics(ballId, restitution, damping, max_speed, 0.0);
            console.log(`Ball physics: restitution=${restitution}, damping=${damping}, max_speed=${max_speed}`);
            
            // Aplica cor da borda da bola se definida
            if (ballConfig.border_color) {
                const borderColor = parseColorToRGBA(ballConfig.border_color);
                game.set_entity_border_color(ballId, borderColor);
                console.log(`Ball border color: ${ballConfig.border_color}`);
            }
        }
    }
    
    // Inicializa variáveis globais do mapa
    const globalVars = currentMapConfig.global_vars;
    if (globalVars) {
        for (const [key, value] of Object.entries(globalVars)) {
            game.set_global_var(key, value);
        }
    }
    
    console.log(`✅ Game entities initialized (${game.entity_count()} entities)`);
}

/**
 * Cria uma nova instância do jogo
 */
function createGame() {
    // Tenta criar instância WASM, com fallback para demo mode se falhar
    if (wasm && wasm.RustballGame) {
        try {
            game = new wasm.RustballGame();
            game.set_offline_mode(true);
            
            // Define viewport da câmera
            if (canvas && game.set_camera_viewport) {
                game.set_camera_viewport(canvas.width, canvas.height);
            }
            
            // Aplica username inicial
            const usernameInput = document.getElementById('username-input');
            if (usernameInput && game.set_username) {
                game.set_username(usernameInput.value.trim() || 'Player');
            }
            
            // Aplica configurações salvas
            const savedExtrapolation = localStorage.getItem('rustball_extrapolation');
            if (savedExtrapolation !== null && game.set_extrapolation) {
                game.set_extrapolation(parseInt(savedExtrapolation));
            }
            
            const savedInputDelay = localStorage.getItem('rustball_input_delay');
            if (savedInputDelay !== null && game.set_input_delay) {
                game.set_input_delay(parseInt(savedInputDelay));
            }
            
            return;
        } catch (e) {
        }
    }
    
    // Modo demo sem WASM (fallback)
    game = createDemoGame();
}

/**
 * Modo demo quando WASM não está disponível
 */
function createDemoGame() {
    return {
        tick: 0,
        globalVars: {},
        entities: [
            { id: 0, x: 200, y: 200, radius: 15, color: 0xFF3333FF },  // Player 1
            { id: 1, x: 640, y: 200, radius: 15, color: 0x3333FFFF },  // Player 2
            { id: 2, x: 420, y: 200, radius: 10, color: 0xFFFFFFFF },  // Ball
        ],
        _currentInput: 0,
        
        set_input(input) {
            this._currentInput = input;
            // Move primeira entidade baseado no input
            const speed = 3;
            if (input & INPUT_UP) this.entities[0].y -= speed;
            if (input & INPUT_DOWN) this.entities[0].y += speed;
            if (input & INPUT_LEFT) this.entities[0].x -= speed;
            if (input & INPUT_RIGHT) this.entities[0].x += speed;
        },
        
        update(dt) {
            this.tick++;
            // Simula física simples da "bola" (terceira entidade)
            const player = this.entities[0];
            const ball = this.entities[2];
            const dx = ball.x - player.x;
            const dy = ball.y - player.y;
            const dist = Math.sqrt(dx * dx + dy * dy);
            if (dist < 25) {
                ball.x += dx / dist * 5;
                ball.y += dy / dist * 5;
            }
            
            // Bounce off walls
            if (ball.x < 10 || ball.x > 830) {
                ball.x = Math.max(10, Math.min(830, ball.x));
            }
            if (ball.y < 10 || ball.y > 390) {
                ball.y = Math.max(10, Math.min(390, ball.y));
            }
        },
        
        get_render_state() {
            const self = this;
            return {
                entity_count: () => self.entities.length,
                entity_id: (i) => self.entities[i].id,
                entity_x: (i) => self.entities[i].x,
                entity_y: (i) => self.entities[i].y,
                entity_radius: (i) => self.entities[i].radius,
                entity_color: (i) => self.entities[i].color,
                tick: () => self.tick,
            };
        },
        
        field_width: () => 840,
        field_height: () => 400,
        goal_width: () => 10,
        goal_height: () => 140,
        current_tick: () => this.tick,
        score: () => {
            const scoreRed = Math.floor(this.globalVars?.score_red || 0);
            const scoreBlue = Math.floor(this.globalVars?.score_blue || 0);
            return `${scoreRed}-${scoreBlue}`;
        },
        reset() {
            this.tick = 0;
            this.entities = [
                { id: 0, x: 200, y: 200, radius: 15, color: 0xFF3333FF },
                { id: 1, x: 640, y: 200, radius: 15, color: 0x3333FFFF },
                { id: 2, x: 420, y: 200, radius: 10, color: 0xFFFFFFFF },
            ];
        },
        set_offline_mode() {},
        connection_state: () => 'Disconnected',
        set_global_var(key, value) {
            this.globalVars[key] = value;
        },
        get_global_var(key) {
            return this.globalVars[key] || 0;
        },
    };
}

/**
 * Gera um Room ID aleatório
 */
function generateRoomId() {
    const adjectives = ['swift', 'brave', 'cool', 'epic', 'mega', 'super', 'ultra', 'blazing'];
    const nouns = ['falcon', 'tiger', 'dragon', 'phoenix', 'thunder', 'storm', 'comet', 'rocket'];
    const adj = adjectives[Math.floor(Math.random() * adjectives.length)];
    const noun = nouns[Math.floor(Math.random() * nouns.length)];
    const number = Math.floor(Math.random() * 1000);
    return `${adj}-${noun}-${number}`;
}

/**
 * Desabilita os botões de conexão e mostra estado de "Conectando"
 * Inclui safety timeout para nunca travar a UI permanentemente.
 */
function lockConnectionUI() {
    isConnecting = true;

    // Limpa timeout anterior se existir
    if (connectionLockTimeout) {
        clearTimeout(connectionLockTimeout);
    }

    // Safety net: desbloqueia automaticamente após timeout.
    // Também desconecta a sessão morta para que a próxima tentativa comece limpa.
    connectionLockTimeout = setTimeout(() => {
        if (isConnecting) {
            console.warn('[Rustball] Connection lock timeout — desconectando sessão e desbloqueando UI');
            if (game && game.disconnect) {
                stopNetworkPolling();
                cancelReconnect();
                game.disconnect();
            }
            unlockConnectionUI();
            updateConnectionStatus('⚠️ Timeout — tente novamente', 'disconnected');
        }
    }, CONNECTION_LOCK_TIMEOUT_MS);

    const btnJoin = document.getElementById('btn-join-room');
    const btnDisconnect = document.getElementById('btn-disconnect');
    if (btnJoin) {
        btnJoin.disabled = true;
        btnJoin._originalText = btnJoin._originalText || btnJoin.textContent;
        btnJoin.textContent = '⏳ Conectando...';
    }
    if (btnDisconnect) {
        btnDisconnect.disabled = true;
        btnDisconnect._originalText = btnDisconnect._originalText || btnDisconnect.textContent;
        btnDisconnect.textContent = '⏳ Aguarde...';
    }
}

/**
 * Reabilita os botões de conexão e restaura texto original
 */
function unlockConnectionUI() {
    isConnecting = false;

    if (connectionLockTimeout) {
        clearTimeout(connectionLockTimeout);
        connectionLockTimeout = null;
    }

    const btnJoin = document.getElementById('btn-join-room');
    const btnDisconnect = document.getElementById('btn-disconnect');
    if (btnJoin) {
        btnJoin.disabled = false;
        btnJoin.textContent = btnJoin._originalText || '➡️ Entrar';
    }
    if (btnDisconnect) {
        btnDisconnect.disabled = false;
        btnDisconnect.textContent = btnDisconnect._originalText || '🔄 Criar Nova Sala';
    }
}

/**
 * Cria uma sala automaticamente e conecta ao servidor
 * Esta é a função principal de inicialização de rede
 */
async function autoCreateRoom() {
    if (isConnecting) {
        console.warn('[Rustball] autoCreateRoom ignorado: já conectando');
        return;
    }

    if (!game || !game.connect) {
        console.error('WASM não carregado, não é possível criar sala');
        updateConnectionStatus('❌ WASM não carregado', 'disconnected');
        return;
    }

    lockConnectionUI();

    const roomId = generateRoomId();
    currentRoomId = roomId;
    
    // Atualiza a UI
    document.getElementById('room-id-display').textContent = roomId;
    
    const server = window.MATCHBOX_SERVERS[currentServerIndex];
    
    try {
        updateConnectionStatus(`🟡 Conectando (${server.includes('localhost') ? 'local' : 'online'})...`, 'connecting');
        
        await game.create_room(server, roomId);
        
        // Salva informações para reconexão
        lastSuccessfulServer = server;
        lastSuccessfulRoomId = roomId;
        reconnectAttempts = 0;
        
        // Inicia polling de rede independente
        startNetworkPolling();
        
        updateConnectionStatus('🟡 Aguardando jogador 2...', 'connecting');
        console.log(`Sala criada: ${roomId} no servidor ${server}`);

        // Host: sala criada com sucesso — podemos desbloquear a UI
        unlockConnectionUI();
    } catch (e) {
        console.error('Erro ao criar sala:', e);
        updateConnectionStatus('❌ Erro: ' + (server.includes('localhost') ? 'Servidor local offline' : 'Servidor público offline'), 'disconnected');
        
        // Tenta próximo servidor
        if (currentServerIndex < window.MATCHBOX_SERVERS.length - 1) {
            currentServerIndex++;
            // Desbloqueia antes de chamar recursivamente (a próxima chamada vai travar de novo)
            unlockConnectionUI();
            await autoCreateRoom();
            return;
        } else {
            // Todos os servidores falharam
            currentServerIndex = 0;
            updateConnectionStatus('❌ Todos servidores offline. Recarregue a página.', 'disconnected');
            unlockConnectionUI();
        }
    }
}

/**
 * Copia texto para o clipboard
 */
async function copyToClipboard(text) {
    try {
        await navigator.clipboard.writeText(text);
        return true;
    } catch (err) {
        return false;
    }
}

/**
 * Mostra/esconde o modal de multiplayer
 */
function toggleModal() {
    const modal = document.getElementById('modal-overlay');
    modal.classList.toggle('visible');
}

function showModal() {
    document.getElementById('modal-overlay').classList.add('visible');
}

function hideModal() {
    document.getElementById('modal-overlay').classList.remove('visible');
}

// ==========================================
// Sistema de Background Game Loop (Web Worker)
// ==========================================

/**
 * Inicializa o Web Worker para game loop em background
 * O Worker envia ticks de 60Hz que não são throttled pelo navegador
 */
function initTickWorker() {
    try {
        tickWorker = new Worker('tick-worker.js');
        
        tickWorker.onmessage = function(e) {
            const { type, timestamp, delta } = e.data;
            
            if (type === 'tick') {
                // Processa tick do Worker (principalmente para background)
                handleWorkerTick(delta);
            }
        };
        
        tickWorker.onerror = function(err) {
            console.warn('[Rustball] Web Worker error, using fallback:', err.message);
            startBackgroundFallback();
        };
        
        console.log('[Rustball] ✅ Web Worker initialized for background game loop');
        return true;
    } catch (err) {
        console.warn('[Rustball] Web Worker not available, using fallback:', err.message);
        startBackgroundFallback();
        return false;
    }
}

/**
 * Fallback usando setInterval para navegadores sem Worker
 * Nota: será throttled para ~1Hz em background, mas mantém rede viva
 */
function startBackgroundFallback() {
    if (backgroundFallbackInterval) return;
    
    backgroundFallbackInterval = setInterval(() => {
        // Só processa se a aba estiver em background
        // (quando visível, o requestAnimationFrame cuida de tudo)
        if (!isTabVisible && game) {
            handleWorkerTick(FIXED_TIMESTEP);
        }
    }, FIXED_TIMESTEP);
    
    console.log('[Rustball] ⚠️ Using setInterval fallback for background processing');
}

/**
 * Processa um tick vindo do Worker ou fallback
 * Este é o coração do sistema de background - mantém física e rede rodando
 */
function handleWorkerTick(delta) {
    // Só processa ticks do Worker quando a aba está em BACKGROUND
    // Quando a aba está visível, o requestAnimationFrame processa tudo
    // para manter a interpolação visual funcionando corretamente
    if (isTabVisible) return;
    
    if (!game) return;
    
    // Polling de rede - CRÍTICO para manter WebRTC vivo em background
    if (game.poll_network) {
        const justConnected = game.poll_network();
        if (justConnected) {
            workerTickAccumulator = 0;
        }
    }
    
    // Processa física em background
    workerTickAccumulator += delta;
    
    // Limita catch-up para evitar espiral da morte
    if (workerTickAccumulator > MAX_DELTA_TIME) {
        workerTickAccumulator = MAX_DELTA_TIME;
    }
    
    while (workerTickAccumulator >= FIXED_TIMESTEP) {
        game.set_input(inputState);
        game.update(FIXED_TIMESTEP);
        workerTickAccumulator -= FIXED_TIMESTEP;
    }
}

/**
 * Handler para mudança de visibilidade da aba
 * Sincroniza os accumulators quando a aba volta ao foco
 */
function handleVisibilityChange() {
    const wasVisible = isTabVisible;
    isTabVisible = !document.hidden;
    
    if (!wasVisible && isTabVisible) {
        // Aba voltou ao foco - sincroniza o accumulator
        // O Worker já processou os ticks em background,
        // então resetamos o accumulator do render loop
        accumulator = workerTickAccumulator;
        lastTime = performance.now();
        
        // Atualiza os snapshots para evitar interpolação com estado antigo
        // Isso previne "teleporte" visual quando a aba volta
        if (game) {
            previousState = captureSnapshot(game);
            currentState = captureSnapshot(game);
        }
        
        console.log('[Rustball] Tab visible - synced accumulators');
    } else if (wasVisible && !isTabVisible) {
        // Aba perdeu foco - sincroniza para o Worker
        workerTickAccumulator = accumulator;
        console.log('[Rustball] Tab hidden - Worker taking over');
    }
}

// ==========================================
// Sistema de Persistência de Conexão WebRTC
// ==========================================

/**
 * Inicia o polling de rede independente do requestAnimationFrame.
 *
 * NECESSÁRIO porque quando a aba está inativa o navegador throttle
 * requestAnimationFrame (~0 fps) e até postMessage de Workers (~1/s).
 * Um setInterval na main thread é throttled a mínimo ~1 Hz em background,
 * mas isso é suficiente para:
 *   - pump do socket WebRTC (update_peers / ICE candidates)
 *   - processar LobbyJoin / enviar LobbyAck
 *   - manter a conexão P2P viva
 *
 * Quando a aba está ATIVA, o requestAnimationFrame já chama poll_network()
 * a 60 Hz. As chamadas extras deste interval são no-ops baratos (JS é
 * single-threaded, sem race conditions).
 */
function startNetworkPolling() {
    // Evita múltiplos intervals
    stopNetworkPolling();

    networkPollingInterval = setInterval(() => {
        if (!game || !game.poll_network) return;

        const justConnected = game.poll_network();
        if (justConnected) {
            // Transição crítica de estado — reseta accumulators
            accumulator = 0;
            workerTickAccumulator = 0;
        }
    }, NETWORK_POLL_INTERVAL); // 50 ms → 20 Hz quando ativo, ~1 Hz em background

    console.log(`[Rustball] Network polling started (${NETWORK_POLL_INTERVAL}ms interval)`);
}

/**
 * Para o polling de rede
 */
function stopNetworkPolling() {
    if (networkPollingInterval) {
        clearInterval(networkPollingInterval);
        networkPollingInterval = null;
        console.log('[Rustball] Network polling stopped');
    }
}

/**
 * Verifica o estado da conexão e tenta reconectar se necessário
 */
function checkConnectionState(state) {
    // Detecta transição de conectado para desconectado
    if (lastConnectionState.includes('Connected') && state.includes('Disconnected')) {
        console.log('[Rustball] Connection lost! Attempting reconnect...');
        attemptReconnect();
    }
    lastConnectionState = state;
}

/**
 * Tenta reconectar ao servidor
 */
async function attemptReconnect() {
    // Não tenta reconectar se não temos informações do servidor
    if (!lastSuccessfulServer || !lastSuccessfulRoomId) {
        console.log('[Rustball] No server info for reconnect');
        return;
    }
    
    // Verifica limite de tentativas
    if (reconnectAttempts >= MAX_RECONNECT_ATTEMPTS) {
        console.log('[Rustball] Max reconnect attempts reached');
        updateConnectionStatus('❌ Conexão perdida (tentativas esgotadas)', 'disconnected');
        stopNetworkPolling();
        cancelReconnect();
        return;
    }
    
    reconnectAttempts++;
    updateConnectionStatus(`🟡 Reconectando... (${reconnectAttempts}/${MAX_RECONNECT_ATTEMPTS})`, 'connecting');
    
    // Desconecta sessão anterior
    if (game && game.disconnect) {
        game.disconnect();
    }
    
    // Aguarda um pouco antes de reconectar
    reconnectTimeout = setTimeout(async () => {
        try {
            console.log(`[Rustball] Reconnect attempt ${reconnectAttempts}/${MAX_RECONNECT_ATTEMPTS}`);
            
            // Recarrega stadium para garantir estado limpo
            await loadStadium('default_map.json');
            await loadGameScript('soccer.rhai');
            initGameEntities();
            
            // Tenta reconectar (como criador da sala)
            await game.create_room(lastSuccessfulServer, lastSuccessfulRoomId);
            
            // Sucesso - reinicia polling
            startNetworkPolling();
            reconnectAttempts = 0;
            updateConnectionStatus('🟡 Reconectando ao peer...', 'connecting');
            
        } catch (e) {
            console.log(`[Rustball] Reconnect failed: ${e}`);
            // Tenta novamente após delay
            attemptReconnect();
        }
    }, RECONNECT_DELAY);
}

/**
 * Cancela tentativa de reconexão pendente
 */
function cancelReconnect() {
    if (reconnectTimeout) {
        clearTimeout(reconnectTimeout);
        reconnectTimeout = null;
    }
    reconnectAttempts = 0;
}

/**
 * Configura os event listeners de input
 */
function setupInput() {
    const keyMap = {
        // WASD
        'KeyW': INPUT_UP,
        'KeyS': INPUT_DOWN,
        'KeyA': INPUT_LEFT,
        'KeyD': INPUT_RIGHT,
        // Arrow keys
        'ArrowUp': INPUT_UP,
        'ArrowDown': INPUT_DOWN,
        'ArrowLeft': INPUT_LEFT,
        'ArrowRight': INPUT_RIGHT,
        // Primary action
        'Space': INPUT_ACTION,
        'KeyX': INPUT_ACTION,
    };

    window.addEventListener('keydown', (e) => {
        // Tecla ESC para abrir/fechar modal
        if (e.code === 'Escape') {
            toggleModal();
            e.preventDefault();
            return;
        }
        
        // Teclas de zoom (1-7)
        if (e.code >= 'Digit1' && e.code <= 'Digit7') {
            const zoomIndex = parseInt(e.code.charAt(5)) - 1;  // 'Digit1' -> 0, 'Digit7' -> 6
            if (zoomIndex >= 0 && zoomIndex < camera.zoomLevels.length) {
                const newZoom = camera.zoomLevels[zoomIndex];
                // Atualiza zoom local e no WASM (para que o script possa ler)
                camera.zoom = newZoom;
                if (game && game.set_camera_zoom) {
                    game.set_camera_zoom(newZoom);
                }
            }
            e.preventDefault();
            return;
        }
        
        // Ignora input de jogo se modal estiver aberto
        const modalVisible = document.getElementById('modal-overlay').classList.contains('visible');
        if (modalVisible) {
            return;
        }
        
        if (keyMap[e.code]) {
            // Detecta borda de subida da tecla de ação para feedback visual
            if ((keyMap[e.code] & INPUT_ACTION) && !(inputState & INPUT_ACTION)) {
                actionPressTimestamp = performance.now();
            }
            inputState |= keyMap[e.code];
            e.preventDefault();
        }
    });

    window.addEventListener('keyup', (e) => {
        if (keyMap[e.code]) {
            inputState &= ~keyMap[e.code];
            e.preventDefault();
        }
    });

    // Reset input when window loses focus
    window.addEventListener('blur', () => {
        inputState = 0;
    });
}

/**
 * Configura os botões da UI
 */
function setupUI() {
    // Detecta se está rodando localmente ou em produção
    const isLocalhost = window.location.hostname === 'localhost' || window.location.hostname === '127.0.0.1';
    const currentHost = window.location.hostname;
    const isVercel = currentHost.includes('vercel.app');
    
    // Servidores Matchbox - ordem de prioridade baseada no ambiente
    // Variável global para uso nas funções de reconexão
    window.MATCHBOX_SERVERS = isLocalhost 
        ? ['ws://localhost:3536']
        : ['wss://central-grouse-gradually.ngrok-free.app'];

    // Botão fechar modal
    document.getElementById('btn-close-modal').addEventListener('click', () => {
        hideModal();
    });

    // Fechar modal clicando fora do painel
    document.getElementById('modal-overlay').addEventListener('click', (e) => {
        if (e.target.id === 'modal-overlay') {
            hideModal();
        }
    });
    
    // Campo de username - atualiza o username quando o usuário digita
    document.getElementById('username-input').addEventListener('input', (e) => {
        const username = e.target.value.trim() || 'Player';
        if (game && game.set_username) {
            game.set_username(username);
        }
    });
    
    // Define o username inicial ao carregar
    const initialUsername = document.getElementById('username-input').value.trim() || 'Player';
    if (game && game.set_username) {
        game.set_username(initialUsername);
    }

    // Botão Reset
    document.getElementById('btn-reset').addEventListener('click', async () => {
        if (game) {
            // Recria o estado do jogo mantendo a conexão
            await loadStadium('default_map.json');
            await loadGameScript('soccer.rhai');
            initGameEntities();
        }
    });

    // Botão Entrar em Outra Sala (sai da sala atual e entra em outra)
    document.getElementById('btn-join-room').addEventListener('click', async () => {
        const roomId = document.getElementById('room-id-input').value.trim();
        if (!roomId) {
            updateConnectionStatus('❌ Digite um ID de sala', 'disconnected');
            return;
        }
        
        await attemptJoinRoom(roomId, 0);
    });
    
    /**
     * Tenta entrar em uma sala específica com retry em múltiplos servidores
     * @param {string} roomId - ID da sala para entrar
     * @param {number} serverIndex - Índice do servidor atual na tentativa
     */
    async function attemptJoinRoom(roomId, serverIndex) {
        // Guard: impede múltiplas chamadas simultâneas
        if (isConnecting) {
            console.warn('[Rustball] Join ignorado: já conectando');
            return;
        }

        if (!game || !game.connect) {
            updateConnectionStatus('❌ WASM não carregado', 'disconnected');
            return;
        }

        lockConnectionUI();
        
        // Desconecta da sala atual
        if (game.disconnect) {
            stopNetworkPolling();
            cancelReconnect();
            game.disconnect();
        }

        currentRoomId = roomId;
        document.getElementById('room-id-display').textContent = roomId;
        
        const server = window.MATCHBOX_SERVERS[serverIndex];
        
        try {
            updateConnectionStatus(`🟡 Conectando (${server.includes('localhost') ? 'local' : 'online'})...`, 'connecting');
            
            // IMPORTANTE: NÃO recarregar stadium nem criar entidades aqui!
            // O peer vai RECEBER o estado completo do host via late join.
            // Apenas carregamos o script para que esteja disponível após conexão.
            await loadGameScript('soccer.rhai');
            
            await game.join_room(server, roomId);
            
            // Salva informações para reconexão
            lastSuccessfulServer = server;
            lastSuccessfulRoomId = roomId;
            reconnectAttempts = 0;
            currentServerIndex = serverIndex;
            
            // Inicia polling de rede independente
            startNetworkPolling();
            
            updateConnectionStatus('🟡 Conectando ao host...', 'connecting');
            // NÃO desbloqueamos aqui! O join_room() resolveu apenas o signaling WebRTC.
            // O lobby join (aceite pelo host) acontece de forma assíncrona via polling.
            // O unlock será feito pelo polling de status ao detectar InLobby/Connected.
        } catch (e) {
            console.error(`Erro ao conectar no servidor ${serverIndex}:`, e);
            updateConnectionStatus('❌ Erro ao conectar', 'disconnected');
            
            // Tenta próximo servidor
            if (serverIndex < window.MATCHBOX_SERVERS.length - 1) {
                unlockConnectionUI();
                await attemptJoinRoom(roomId, serverIndex + 1);
                return;
            } else {
                // Todos os servidores falharam — reseta índice e mostra erro
                currentServerIndex = 0;
                updateConnectionStatus(`❌ Não foi possível conectar à sala "${roomId}". Todos servidores falharam. Tente novamente.`, 'disconnected');
                unlockConnectionUI();
            }
        }
    }

    // Botão Copiar Room ID
    document.getElementById('btn-copy-room').addEventListener('click', async () => {
        if (currentRoomId) {
            const success = await copyToClipboard(currentRoomId);
            if (success) {
                const btn = document.getElementById('btn-copy-room');
                const originalText = btn.textContent;
                btn.textContent = '✅ Copiado!';
                setTimeout(() => {
                    btn.textContent = originalText;
                }, 2000);
            }
        }
    });

    // Botão Desconectar (cria nova sala própria)
    document.getElementById('btn-disconnect').addEventListener('click', async () => {
        // Guard: impede cliques duplos durante conexão
        if (isConnecting) {
            console.warn('[Rustball] Disconnect ignorado: já conectando');
            return;
        }

        if (game && game.disconnect) {
            stopNetworkPolling();
            cancelReconnect();
            game.disconnect();
            
            // Cria uma nova sala automaticamente
            await autoCreateRoom();
        }
    });

    // Botão Começar Partida (apenas host pode usar)
    document.getElementById('btn-start-game').addEventListener('click', () => {
        if (game && game.start_game) {
            console.log('🎮 Host starting game...');
            game.start_game();
        }
    });

    // Polling para atualizar status de conexão e sincronizar timing
    // Polling para atualizar status de conexão (só visual, sem reset de timing)
    // O reset de timing agora é feito de forma síncrona no game loop via poll_network()
    setInterval(() => {
        if (game && game.connection_state && currentRoomId) {
            const state = game.connection_state();
            
            // Estados válidos do enum ConnectionState em network.rs:
            // Disconnected, Connecting, InLobby, StartingGame, Synchronizing, Connected, Error
            
            if (state.includes('Connected')) {
                updateConnectionStatus('🟢 Conectado! Jogando...', 'connected');
                hideLobbySection();
                // Conexão estabelecida — garante que UI esteja desbloqueada
                if (isConnecting) unlockConnectionUI();
            } else if (state.includes('Synchronizing')) {
                updateConnectionStatus('🟡 Sincronizando com peer...', 'connecting');
            } else if (state.includes('StartingGame')) {
                updateConnectionStatus('🟡 Iniciando partida...', 'connecting');
            } else if (state.includes('InLobby')) {
                const playerCount = game.lobby_player_count ? game.lobby_player_count() : 1;
                updateConnectionStatus(`🟢 No lobby (${playerCount} jogador${playerCount > 1 ? 'es' : ''})`, 'connected');
                updateLobbyUI();
                // Entrou no lobby — desbloqueia UI
                if (isConnecting) unlockConnectionUI();
            } else if (state.includes('Connecting')) {
                updateConnectionStatus('🟡 Conectando...', 'connecting');
            } else if (state.includes('Disconnected')) {
                // Desconectou — desbloqueia para permitir nova tentativa
                if (isConnecting) unlockConnectionUI();
            } else if (state.includes('Error')) {
                updateConnectionStatus('❌ Erro de conexão', 'disconnected');
                if (isConnecting) unlockConnectionUI();
            }
        }
    }, 500);

    // ==========================================
    // Tab System
    // ==========================================
    document.querySelectorAll('.modal-tab').forEach(tab => {
        tab.addEventListener('click', () => {
            // Remove active de todas as abas
            document.querySelectorAll('.modal-tab').forEach(t => t.classList.remove('active'));
            document.querySelectorAll('.tab-content').forEach(c => c.classList.remove('active'));
            
            // Ativa a aba clicada
            tab.classList.add('active');
            const tabId = tab.dataset.tab;
            document.getElementById(`tab-${tabId}`).classList.add('active');
        });
    });

    // ==========================================
    // Settings Handlers
    // ==========================================
    
    // Extrapolation slider e input
    const extrapolationSlider = document.getElementById('setting-extrapolation');
    const extrapolationValue = document.getElementById('extrapolation-value');
    
    extrapolationSlider.addEventListener('input', (e) => {
        const value = parseInt(e.target.value);
        extrapolationValue.value = value;
        localStorage.setItem('rustball_extrapolation', value);
        if (game && game.set_extrapolation) {
            game.set_extrapolation(value);
        }
    });
    
    extrapolationValue.addEventListener('input', (e) => {
        let value = parseInt(e.target.value) || 0;
        value = Math.max(0, Math.min(500, value));
        extrapolationSlider.value = value;
        localStorage.setItem('rustball_extrapolation', value);
        if (game && game.set_extrapolation) {
            game.set_extrapolation(value);
        }
    });

    // Input delay (handicap) slider e input
    const handicapSlider = document.getElementById('setting-handicap');
    const handicapValue = document.getElementById('handicap-value');
    
    handicapSlider.addEventListener('input', (e) => {
        const value = parseInt(e.target.value);
        handicapValue.value = value;
        localStorage.setItem('rustball_input_delay', value);
        if (game && game.set_input_delay) {
            game.set_input_delay(value);
        }
    });
    
    handicapValue.addEventListener('input', (e) => {
        let value = parseInt(e.target.value) || 0;
        value = Math.max(0, Math.min(10, value));
        handicapSlider.value = value;
        localStorage.setItem('rustball_input_delay', value);
        if (game && game.set_input_delay) {
            game.set_input_delay(value);
        }
    });

    // Debug info toggle
    const debugInfoToggle = document.getElementById('setting-debug-info');
    const debugInfoDiv = document.getElementById('debug-info');
    
    debugInfoToggle.addEventListener('change', (e) => {
        debugInfoDiv.style.display = e.target.checked ? 'block' : 'none';
        localStorage.setItem('rustball_show_debug', e.target.checked);
    });

    // Interpolação toggle
    const interpolationToggle = document.getElementById('setting-interpolation-enabled');
    const interpolationAlphaRow = document.getElementById('interpolation-alpha-row');
    
    interpolationToggle.addEventListener('change', (e) => {
        interpolationEnabled = e.target.checked;
        interpolationAlphaRow.style.display = e.target.checked ? 'flex' : 'none';
        localStorage.setItem('rustball_interpolation_enabled', e.target.checked);
    });

    // Interpolation alpha slider e input
    const interpolationAlphaSlider = document.getElementById('setting-interpolation-alpha');
    const interpolationAlphaValue = document.getElementById('interpolation-alpha-value');
    
    interpolationAlphaSlider.addEventListener('input', (e) => {
        const value = parseFloat(e.target.value);
        interpolationAlphaValue.value = value;
        interpolationAlpha = value;
        localStorage.setItem('rustball_interpolation_alpha', value);
    });
    
    interpolationAlphaValue.addEventListener('input', (e) => {
        let value = parseFloat(e.target.value) || 0;
        value = Math.max(0, Math.min(2, value));
        interpolationAlphaSlider.value = value;
        interpolationAlpha = value;
        localStorage.setItem('rustball_interpolation_alpha', value);
    });

    // Load saved settings from localStorage
    const savedExtrapolation = localStorage.getItem('rustball_extrapolation');
    if (savedExtrapolation !== null) {
        extrapolationSlider.value = savedExtrapolation;
        extrapolationValue.value = savedExtrapolation;
        if (game && game.set_extrapolation) {
            game.set_extrapolation(parseInt(savedExtrapolation));
        }
    }

    const savedInputDelay = localStorage.getItem('rustball_input_delay');
    if (savedInputDelay !== null) {
        const delayValue = parseInt(savedInputDelay);
        handicapSlider.value = delayValue;
        handicapValue.value = delayValue;
        if (game && game.set_input_delay) {
            game.set_input_delay(delayValue);
        }
    }

    const savedShowDebug = localStorage.getItem('rustball_show_debug');
    if (savedShowDebug !== null) {
        const showDebug = savedShowDebug === 'true';
        debugInfoToggle.checked = showDebug;
        debugInfoDiv.style.display = showDebug ? 'block' : 'none';
    }

    const savedInterpolationEnabled = localStorage.getItem('rustball_interpolation_enabled');
    if (savedInterpolationEnabled !== null) {
        interpolationEnabled = savedInterpolationEnabled === 'true';
        interpolationToggle.checked = interpolationEnabled;
        interpolationAlphaRow.style.display = interpolationEnabled ? 'flex' : 'none';
    }

    const savedInterpolationAlpha = localStorage.getItem('rustball_interpolation_alpha');
    if (savedInterpolationAlpha !== null) {
        interpolationAlpha = parseFloat(savedInterpolationAlpha);
        interpolationAlphaSlider.value = interpolationAlpha;
        interpolationAlphaValue.value = interpolationAlpha;
    }
}

/**
 * Atualiza o status de conexão na UI
 */
function updateConnectionStatus(text, state) {
    const statusEl = document.getElementById('connection-status');
    statusEl.textContent = text;
    statusEl.className = `status-${state}`;
}

/**
 * Atualiza a UI do lobby com a lista de jogadores
 */
function updateLobbyUI() {
    const lobbySection = document.getElementById('lobby-section');
    const playersList = document.getElementById('lobby-players-list');
    const startBtn = document.getElementById('btn-start-game');
    
    if (!game || !game.get_lobby_players_json) {
        lobbySection.style.display = 'none';
        return;
    }
    
    // Mostra a seção do lobby
    lobbySection.style.display = 'block';
    
    // Obtém lista de jogadores do WASM
    try {
        const playersJson = game.get_lobby_players_json();
        const players = JSON.parse(playersJson);
        
        // Limpa e reconstrói a lista
        playersList.innerHTML = '';
        
        for (const player of players) {
            const playerDiv = document.createElement('div');
            playerDiv.className = `lobby-player team-${player.team}${player.is_local ? ' is-you' : ''}`;
            
            let badges = '';
            if (player.is_host) {
                badges += '<span class="lobby-player-badge host">HOST</span>';
            }
            if (player.is_local) {
                badges += '<span class="lobby-player-badge you">VOCÊ</span>';
            }
            
            playerDiv.innerHTML = `
                <span class="lobby-player-name">${escapeHtml(player.name)}</span>
                ${badges}
            `;
            
            playersList.appendChild(playerDiv);
        }
        
        // Mostra botão de começar apenas para o host
        const isHost = game.is_host ? game.is_host() : false;
        startBtn.style.display = isHost ? 'block' : 'none';
        
    } catch (e) {
        console.error('Failed to parse lobby players:', e);
    }
}

/**
 * Esconde a seção do lobby
 */
function hideLobbySection() {
    const lobbySection = document.getElementById('lobby-section');
    if (lobbySection) {
        lobbySection.style.display = 'none';
    }
}

/**
 * Escapa HTML para evitar XSS
 */
function escapeHtml(str) {
    const div = document.createElement('div');
    div.textContent = str;
    return div.innerHTML;
}

/**
 * Desenha o campo
 */
function drawField(fieldWidth, fieldHeight, goalWidth, goalHeight) {
    // Desenha shapes visuais do Stadium em duas passagens
    if (stadiumVisuals && stadiumVisuals.shapes) {
        // Primeira passagem: desenha tudo exceto círculos
        for (const shape of stadiumVisuals.shapes) {
            if (!shape.visible || shape.shape_type === 'circle') continue;
            drawStadiumShape(shape);
        }
    } else {
        // Fallback: linhas padrão do background
        drawDefaultBackgroundLines(fieldWidth, fieldHeight);
    }

    // Gols (desenhados antes dos círculos)
    drawGoals(fieldWidth, fieldHeight, goalWidth, goalHeight);

    // Bordas do campo (desenhadas antes dos círculos)
    ctx.strokeStyle = COLORS.backgroundLines;
    ctx.lineWidth = 3;
    ctx.strokeRect(0, 0, fieldWidth, fieldHeight);
    
    // Segunda passagem: desenha apenas os círculos (por cima de tudo)
    if (stadiumVisuals && stadiumVisuals.shapes) {
        for (const shape of stadiumVisuals.shapes) {
            if (!shape.visible || shape.shape_type !== 'circle') continue;
            drawStadiumShape(shape);
        }
    }
}

/**
 * Desenha uma shape do Stadium
 */
function drawStadiumShape(shape) {
    ctx.save();
    
    const color = shape.color || null;
    const borderColor = shape.border_color || COLORS.backgroundLines;
    const borderWidth = shape.border_width || 2;
    
    ctx.strokeStyle = borderColor;
    ctx.lineWidth = borderWidth;
    
    if (color) {
        ctx.fillStyle = color;
    }
    
    switch (shape.shape_type) {
        case 'segment':
            if (shape.p0 && shape.p1) {
                ctx.beginPath();
                ctx.moveTo(shape.p0[0], shape.p0[1]);
                ctx.lineTo(shape.p1[0], shape.p1[1]);
                ctx.stroke();
            }
            break;
            
        case 'circle':
            if (shape.pos && shape.radius) {
                const r = shape.radius[0];
                ctx.beginPath();
                ctx.arc(shape.pos[0], shape.pos[1], r, 0, Math.PI * 2);
                if (color) ctx.fill();
                ctx.stroke();
            }
            break;
            
        case 'arc':
            if (shape.pos && shape.radius && shape.start_angle !== undefined && shape.end_angle !== undefined) {
                const rx = shape.radius[0];
                const ry = shape.radius.length > 1 ? shape.radius[1] : rx;
                const startRad = shape.start_angle * Math.PI / 180;
                const endRad = shape.end_angle * Math.PI / 180;
                
                ctx.beginPath();
                if (rx === ry) {
                    // Arco circular
                    ctx.arc(shape.pos[0], shape.pos[1], rx, startRad, endRad);
                } else {
                    // Arco elíptico
                    ctx.ellipse(shape.pos[0], shape.pos[1], rx, ry, 0, startRad, endRad);
                }
                if (color) ctx.fill();
                ctx.stroke();
            }
            break;
            
        case 'ellipse':
            if (shape.pos && shape.radius) {
                const rx = shape.radius[0];
                const ry = shape.radius.length > 1 ? shape.radius[1] : rx;
                ctx.beginPath();
                ctx.ellipse(shape.pos[0], shape.pos[1], rx, ry, 0, 0, Math.PI * 2);
                if (color) ctx.fill();
                ctx.stroke();
            }
            break;
            
        case 'rect':
            if (shape.p0 && shape.p1) {
                const x = shape.p0[0];
                const y = shape.p0[1];
                const w = shape.p1[0] - shape.p0[0];
                const h = shape.p1[1] - shape.p0[1];
                if (color) {
                    ctx.fillRect(x, y, w, h);
                }
                ctx.strokeRect(x, y, w, h);
            }
            break;
            
        case 'poly':
            if (shape.vertices && shape.vertices.length >= 2) {
                ctx.beginPath();
                ctx.moveTo(shape.vertices[0][0], shape.vertices[0][1]);
                for (let i = 1; i < shape.vertices.length; i++) {
                    ctx.lineTo(shape.vertices[i][0], shape.vertices[i][1]);
                }
                ctx.closePath();
                if (color) ctx.fill();
                ctx.stroke();
            }
            break;
    }
    
    ctx.restore();
}

/**
 * Desenha linhas padrão do background (fallback)
 */
function drawDefaultBackgroundLines(fieldWidth, fieldHeight) {
    ctx.strokeStyle = COLORS.backgroundLines;
    ctx.lineWidth = 2;

    // Linha central
    ctx.beginPath();
    ctx.moveTo(fieldWidth / 2, 0);
    ctx.lineTo(fieldWidth / 2, fieldHeight);
    ctx.stroke();

    // Círculo central
    ctx.beginPath();
    ctx.arc(fieldWidth / 2, fieldHeight / 2, 70, 0, Math.PI * 2);
    ctx.stroke();

    // Ponto central
    ctx.fillStyle = COLORS.backgroundLines;
    ctx.beginPath();
    ctx.arc(fieldWidth / 2, fieldHeight / 2, 5, 0, Math.PI * 2);
    ctx.fill();
}

/**
 * Desenha os gols
 */
function drawGoals(fieldWidth, fieldHeight, goalWidth, goalHeight) {
    const goalYStart = (fieldHeight - goalHeight) / 2;
    
    // Gol esquerdo
    ctx.fillStyle = COLORS.goalNet;
    ctx.fillRect(-goalWidth, goalYStart, goalWidth, goalHeight);
    ctx.strokeStyle = COLORS.goal;
    ctx.lineWidth = 3;
    ctx.beginPath();
    ctx.moveTo(0, goalYStart);
    ctx.lineTo(-goalWidth, goalYStart);
    ctx.lineTo(-goalWidth, goalYStart + goalHeight);
    ctx.lineTo(0, goalYStart + goalHeight);
    ctx.stroke();

    // Gol direito
    ctx.fillStyle = COLORS.goalNet;
    ctx.fillRect(fieldWidth, goalYStart, goalWidth, goalHeight);
    ctx.strokeStyle = COLORS.goal;
    ctx.beginPath();
    ctx.moveTo(fieldWidth, goalYStart);
    ctx.lineTo(fieldWidth + goalWidth, goalYStart);
    ctx.lineTo(fieldWidth + goalWidth, goalYStart + goalHeight);
    ctx.lineTo(fieldWidth, goalYStart + goalHeight);
    ctx.stroke();
}

/**
 * Desenha um jogador
 */
function drawPlayer(x, y, radius, team, holdingKick, kickRadius, isLocalPlayer, username) {
    const color = team === 0 ? COLORS.playerRed : COLORS.playerBlue;

    // Indicador de jogador local (círculo branco semi-transparente)
    if (isLocalPlayer) {
        ctx.strokeStyle = 'rgba(255, 255, 255, 0.5)';
        ctx.lineWidth = 3;
        ctx.beginPath();
        ctx.arc(x, y, radius + 6, 0, Math.PI * 2);
        ctx.stroke();
    }

    // Sombra
    ctx.fillStyle = 'rgba(0, 0, 0, 0.3)';
    ctx.beginPath();
    ctx.ellipse(x + 2, y + 4, radius, radius * 0.5, 0, 0, Math.PI * 2);
    ctx.fill();

    // Corpo
    ctx.fillStyle = color;
    ctx.beginPath();
    ctx.arc(x, y, radius, 0, Math.PI * 2);
    ctx.fill();

    // Outline (branca se chute está pronto, preta caso contrário)
    ctx.strokeStyle = holdingKick ? 'rgba(255, 255, 255, 0.9)' : '#000000';
    ctx.lineWidth = holdingKick ? 3 : 2;
    ctx.stroke();

    // Brilho
    ctx.fillStyle = 'rgba(255, 255, 255, 0.3)';
    ctx.beginPath();
    ctx.arc(x - radius * 0.3, y - radius * 0.3, radius * 0.4, 0, Math.PI * 2);
    ctx.fill();
    
    // Desenha o username abaixo do jogador (apenas para jogadores remotos)
    if (username && !isLocalPlayer) {
        ctx.save();
        ctx.fillStyle = 'rgba(255, 255, 255, 0.8)';
        ctx.font = 'bold 12px Arial';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'top';
        
        const textY = y + radius + 8;
        
        // Texto branco
        ctx.fillText(username, x, textY);
        
        ctx.restore();
    }
}

/**
 * Desenha a bola
 */
function drawBall(x, y, radius) {
    // Sombra
    ctx.fillStyle = 'rgba(0, 0, 0, 0.3)';
    ctx.beginPath();
    ctx.ellipse(x + 2, y + 3, radius, radius * 0.5, 0, 0, Math.PI * 2);
    ctx.fill();

    // Bola
    ctx.fillStyle = COLORS.ball;
    ctx.beginPath();
    ctx.arc(x, y, radius, 0, Math.PI * 2);
    ctx.fill();

    // Outline
    ctx.strokeStyle = '#000000';
    ctx.lineWidth = 2;
    ctx.stroke();
}

/**
 * Desenha um anel indicador semi-transparente ao redor do jogador local
 * @param {number} x - Posição X
 * @param {number} y - Posição Y
 * @param {number} radius - Raio da entidade
 */
function drawLocalPlayerIndicator(x, y, radius) {
    const ringRadius = radius + 8;
    const ringWidth = 3;
    
    ctx.beginPath();
    ctx.arc(x, y, ringRadius, 0, Math.PI * 2);
    ctx.strokeStyle = 'rgba(255, 255, 255, 0.5)';
    ctx.lineWidth = ringWidth;
    ctx.stroke();
}

/**
 * Interpolação linear entre dois valores
 */
function lerp(a, b, t) {
    return a + (b - a) * t;
}

/**
 * Interpolação linear de ângulos (lida com wrap-around em ±π)
 * Ex: lerp de -3.0 para 3.0 deve ir pelo caminho curto (via 3.14...)
 */
function lerpAngle(a, b, t) {
    // Normaliza diferença para range [-π, π]
    let diff = b - a;
    while (diff > Math.PI) diff -= Math.PI * 2;
    while (diff < -Math.PI) diff += Math.PI * 2;
    return a + diff * t;
}

/**
 * Interpolação linear "inteligente" que detecta mudanças bruscas de direção
 * e desativa a interpolação nesses casos (evita tremor em quiques)
 */
function smartLerp(prevPos, currPos, prevVel, currVel, t, threshold = 2.0) {
    // Se a velocidade mudou de sinal (quique), não interpola
    // Isso evita o "efeito elástico" quando a bola/jogador muda de direção
    const velocityReversed = (prevVel * currVel < 0) && (Math.abs(prevVel) > threshold || Math.abs(currVel) > threshold);
    
    if (velocityReversed) {
        // Snap direto para posição atual em caso de quique
        return currPos;
    }
    
    return lerp(prevPos, currPos, t);
}

/**
 * Captura um snapshot do estado do jogo em um objeto JS puro
 * (para evitar problemas com o WASM lifecycle)
 */
function captureSnapshot(game) {
    const state = game.get_render_state();
    
    // Sincroniza configurações de câmera do script (target, smoothing, zoom)
    syncCameraSettings(state, game);
    
    // Atualiza posição da câmera (seguindo entidade)
    updateCamera(game);
    
    // Extrai dados das entidades genéricas
    const snapshot = {
        tick: state.tick(),
        entities: [],
        camera: {
            x: camera.x,       // Posição local da câmera (com smoothing)
            y: camera.y,
            zoom: camera.zoom  // Zoom do script
        }
    };
    
    // Captura dados de todas as entidades
    const entityCount = state.entity_count();
    for (let i = 0; i < entityCount; i++) {
        snapshot.entities.push({
            id: state.entity_id(i),
            x: state.entity_x(i),
            y: state.entity_y(i),
            radius: state.entity_radius(i),
            width: state.entity_width(i),
            height: state.entity_height(i),
            rotation: state.entity_rotation(i),
            shapeType: state.entity_shape_type(i), // 0 = Circle, 1 = Box
            color: state.entity_color(i),
            borderColor: state.entity_border_color(i),
            controllerId: state.entity_controller_id(i)
        });
    }
    
    // Libera recursos do RenderState WASM
    if (state.free) {
        state.free();
    }
    
    return snapshot;
}

/**
 * Redimensiona o canvas para preencher a janela
 */
function resizeCanvas() {
    canvas.width = window.innerWidth;
    canvas.height = window.innerHeight;
    
    // Atualiza a viewport da câmera no WASM para cálculo de limites
    if (game && game.set_camera_viewport) {
        game.set_camera_viewport(canvas.width, canvas.height);
    }
}

/**
 * Loop principal de renderização
 * 
 * Implementa Fixed Timestep Accumulator para garantir determinismo:
 * - Física roda em passos fixos de 60Hz (16.666ms)
 * - Renderização roda livremente (taxa do monitor)
 * - Evita desync entre clientes com diferentes refresh rates
 */
function gameLoop(timestamp) {
    let deltaTime = timestamp - lastTime;
    lastTime = timestamp;

    // Trava deltaTime para evitar "espiral da morte" se a aba perder foco
    if (deltaTime > MAX_DELTA_TIME) {
        deltaTime = MAX_DELTA_TIME;
    }

    // Calcula FPS
    frameCount++;
    if (timestamp - lastFpsUpdate >= 1000) {
        currentFps = frameCount;
        frameCount = 0;
        lastFpsUpdate = timestamp;
    }

    if (game) {
        // IMPORTANTE: Atualiza o estado da rede ANTES do loop de física
        // O polling de WebRTC precisa rodar a cada frame de renderização,
        // independentemente do timestep fixo de física. Isso permite que
        // as mensagens de sinalização ICE sejam processadas continuamente
        // para estabelecer conexões P2P.
        if (game.poll_network) {
            const justConnected = game.poll_network();
            // Se acabou de conectar, reseta o accumulator do JS para sincronizar
            // com o Rust (que também resetou seu accumulator interno)
            if (justConnected) {
                accumulator = 0;
                console.log(`[SYNC] JS accumulator resetado! timestamp: ${Date.now()}`);
            }
        }
        
        // Acumula tempo real passado
        accumulator += deltaTime;

        // Inicializa currentState na primeira iteração
        if (currentState === null) {
            currentState = captureSnapshot(game);
        }

        // Processa física em passos fixos de 60Hz
        while (accumulator >= FIXED_TIMESTEP) {
            // Salva estado atual como anterior antes de atualizar
            previousState = currentState;
            
            game.set_input(inputState);
            game.update(FIXED_TIMESTEP);
            
            // Captura novo estado após atualização
            currentState = captureSnapshot(game);
            accumulator -= FIXED_TIMESTEP;
        }

        // Calcula alpha para interpolação (0.0 a 1.0)
        const alpha = accumulator / FIXED_TIMESTEP;

        // Renderização visual (roda livremente)
        
        // Obtém dimensões do campo
        const fieldWidth = game.field_width();
        const fieldHeight = game.field_height();
        const goalWidth = stadiumVisuals?.goal_width || 10;
        const goalHeight = stadiumVisuals?.goal_height || 140;

        // Limpa tela inteira
        ctx.clearRect(0, 0, canvas.width, canvas.height);

        // Preenche tela inteira com a cor de fundo
        ctx.fillStyle = COLORS.background;
        ctx.fillRect(0, 0, canvas.width, canvas.height);

        // === NOVA LÓGICA DE CÂMERA (usando dados do RenderState) ===
        
        // Interpola câmera entre estados para suavidade
        let cameraRenderX, cameraRenderY, cameraRenderZoom;
        
        if (previousState && previousState.camera && interpolationEnabled) {
            const effectiveAlpha = alpha * interpolationAlpha;
            cameraRenderX = lerp(previousState.camera.x, currentState.camera.x, effectiveAlpha);
            cameraRenderY = lerp(previousState.camera.y, currentState.camera.y, effectiveAlpha);
            cameraRenderZoom = lerp(previousState.camera.zoom, currentState.camera.zoom, effectiveAlpha);
        } else {
            cameraRenderX = currentState.camera.x;
            cameraRenderY = currentState.camera.y;
            cameraRenderZoom = currentState.camera.zoom;
        }
        
        // Aplica transformação da câmera
        // A câmera é centralizada no canvas, depois translada para mostrar o mundo ao redor do ponto focal
        ctx.save();
        
        // 1. Move a origem para o centro do canvas
        ctx.translate(canvas.width / 2, canvas.height / 2);
        
        // 2. Aplica zoom
        ctx.scale(cameraRenderZoom, cameraRenderZoom);
        
        // 3. Move para mostrar a posição da câmera no centro
        ctx.translate(-cameraRenderX, -cameraRenderY);

        // Desenha campo
        drawField(fieldWidth, fieldHeight, goalWidth, goalHeight);

        // === PASSADA 1: Desenha indicadores (anéis) por baixo das entidades ===
        const localPlayerIndex = game.local_player_index ? game.local_player_index() : 0;
        for (let i = 0; i < currentState.entities.length; i++) {
            const current = currentState.entities[i];
            if (current.controllerId === localPlayerIndex) {
                const previous = (previousState && previousState.entities && previousState.entities[i]) 
                    ? previousState.entities[i] 
                    : current;
                
                let renderX, renderY;
                if (interpolationEnabled) {
                    const effectiveAlpha = alpha * interpolationAlpha;
                    renderX = lerp(previous.x, current.x, effectiveAlpha);
                    renderY = lerp(previous.y, current.y, effectiveAlpha);
                } else {
                    renderX = current.x;
                    renderY = current.y;
                }
                
                drawLocalPlayerIndicator(renderX, renderY, current.radius);
                break; // Só há um jogador local
            }
        }

        // === PASSADA 2: Desenha todas as entidades ===
        for (let i = 0; i < currentState.entities.length; i++) {
            const current = currentState.entities[i];
            const previous = (previousState && previousState.entities && previousState.entities[i]) 
                ? previousState.entities[i] 
                : current;
            
            // Interpola posições usando as configurações do usuário
            let renderX, renderY, renderRotation;
            
            if (interpolationEnabled) {
                // Aplica interpolação configurável (linear padrão)
                const effectiveAlpha = alpha * interpolationAlpha;
                renderX = lerp(previous.x, current.x, effectiveAlpha);
                renderY = lerp(previous.y, current.y, effectiveAlpha);
                // Interpola rotação (cuidado com wrap-around de ângulos)
                renderRotation = lerpAngle(previous.rotation || 0, current.rotation || 0, effectiveAlpha);
            } else {
                // Sem interpolação: snap direto para a posição física atual
                renderX = current.x;
                renderY = current.y;
                renderRotation = current.rotation || 0;
            }
            
            // Converte cor u32 RRGGBBAA para hex RGB (extrai os primeiros 24 bits)
            const colorHex = '#' + ((current.color >>> 8) & 0xFFFFFF).toString(16).padStart(6, '0');
            
            // Converte border_color se existir (0 = sem cor de borda customizada)
            const borderColorHex = current.borderColor && current.borderColor !== 0
                ? '#' + ((current.borderColor >>> 8) & 0xFFFFFF).toString(16).padStart(6, '0')
                : 'rgba(0, 0, 0, 0.3)';
            
            // Desenha baseado no tipo de forma
            if (current.shapeType === 1) {
                // === BOX (Retângulo com rotação) ===
                const w = current.width;
                const h = current.height;
                
                ctx.save();
                ctx.translate(renderX, renderY);
                ctx.rotate(renderRotation);
                
                // Desenha retângulo centrado
                ctx.beginPath();
                ctx.rect(-w / 2, -h / 2, w, h);
                ctx.fillStyle = colorHex;
                ctx.fill();
                
                // Borda (customizada ou padrão)
                ctx.strokeStyle = borderColorHex;
                ctx.lineWidth = 2;
                ctx.stroke();
                
                ctx.restore();
            } else {
                // === CIRCLE (padrão) ===
                // Círculos podem ter rotação visual (ex: indicador de direção)
                if (renderRotation !== 0) {
                    ctx.save();
                    ctx.translate(renderX, renderY);
                    ctx.rotate(renderRotation);
                    
                    // Desenha círculo
                    ctx.beginPath();
                    ctx.arc(0, 0, current.radius, 0, Math.PI * 2);
                    ctx.fillStyle = colorHex;
                    ctx.fill();
                    
                    // Borda (customizada ou padrão)
                    ctx.strokeStyle = borderColorHex;
                    ctx.lineWidth = 2;
                    ctx.stroke();
                    
                    // Indicador de direção (linha do centro até a borda)
                    ctx.beginPath();
                    ctx.moveTo(0, 0);
                    ctx.lineTo(current.radius * 0.8, 0);
                    ctx.strokeStyle = 'rgba(0, 0, 0, 0.5)';
                    ctx.lineWidth = 2;
                    ctx.stroke();
                    
                    ctx.restore();
                } else {
                    // Sem rotação - renderização simples (mais rápida)
                    ctx.beginPath();
                    ctx.arc(renderX, renderY, current.radius, 0, Math.PI * 2);
                    ctx.fillStyle = colorHex;
                    ctx.fill();
                    
                    // Borda (customizada ou padrão)
                    ctx.strokeStyle = borderColorHex;
                    ctx.lineWidth = 2;
                    ctx.stroke();
                }
            }
        }

        ctx.restore();

        // Calcula velocidades genéricas para debug (primeira entidade)
        let entitySpeed = 0;
        if (previousState && previousState.entities && previousState.entities.length > 0 && currentState.entities.length > 0) {
            const current = currentState.entities[0];
            const previous = previousState.entities[0];
            const dx = current.x - previous.x;
            const dy = current.y - previous.y;
            entitySpeed = Math.sqrt(dx * dx + dy * dy);
        }

        // Atualiza debug info
        document.getElementById('debug-tick').textContent = currentState.tick;
        document.getElementById('debug-fps').textContent = currentFps;
        document.getElementById('debug-input').textContent = inputState.toString(2).padStart(5, '0');
        document.getElementById('debug-player-speed').textContent = entitySpeed.toFixed(2);
        document.getElementById('debug-ball-speed').textContent = currentState.entities.length.toString();
        
        // Atualiza placar
        if (game.get_global_var) {
            const scoreRed = Math.floor(game.get_global_var('score_red'));
            const scoreBlue = Math.floor(game.get_global_var('score_blue'));
            document.getElementById('score-red').textContent = scoreRed;
            document.getElementById('score-blue').textContent = scoreBlue;
        }
        
        // Atualiza ping (apenas em modo online)
        const ping = game.get_ping();
        document.getElementById('debug-ping').textContent = ping >= 0 ? `${ping}ms` : '--';
        
        // Atualiza estatísticas de rollback (se disponível)
        const rollbackEl = document.getElementById('debug-rollback');
        if (rollbackEl && game.get_rollback_count) {
            const rollbackCount = game.get_rollback_count();
            const maxRollback = game.get_max_rollback_frames();
            rollbackEl.textContent = rollbackCount > 0 ? `${rollbackCount} (max: ${maxRollback}f)` : '--';
        }
    }

    requestAnimationFrame(gameLoop);
}

/**
 * Inicialização principal
 */
async function main() {
    // Obtém referências do DOM
    canvas = document.getElementById('game-canvas');
    ctx = canvas.getContext('2d');
    
    // Configura canvas fullscreen
    resizeCanvas();
    window.addEventListener('resize', resizeCanvas);

    // Inicializa WASM
    const wasmLoaded = await initWasm();
    
    // Cria jogo
    createGame();

    // IMPORTANTE: Carrega o stadium ANTES de fazer qualquer coisa
    // Isso garante que as cores e configurações corretas sejam aplicadas
    await loadStadium('default_map.json');
    
    // Carrega o script de lógica do jogo
    await loadGameScript('soccer.rhai');
    
    // Inicializa entidades baseado na configuração do mapa
    initGameEntities();

    // Configura input e UI
    setupInput();
    setupUI();

    // ==========================================
    // Sistema de Background Game Loop
    // ==========================================
    // Inicializa Web Worker para manter o jogo rodando em background
    initTickWorker();
    
    // Listener de visibilidade para sincronizar quando a aba volta ao foco
    document.addEventListener('visibilitychange', handleVisibilityChange);
    
    // Inicializa estado de visibilidade
    isTabVisible = !document.hidden;

    // ARQUITETURA "SEMPRE ONLINE": Cria sala automaticamente ao iniciar
    // Isso elimina a necessidade de um botão "Criar Sala" separado
    await autoCreateRoom();

    // Inicia loop de renderização
    requestAnimationFrame(gameLoop);
}

// Inicia quando o DOM estiver pronto
if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', main);
} else {
    main();
}

/**
 * Tick Worker - Background Game Loop Timer
 * 
 * Este Web Worker fornece um timer preciso de 60Hz que continua
 * rodando mesmo quando a aba do navegador está inativa.
 * 
 * Web Workers não são throttled pelo navegador como setInterval/setTimeout
 * na thread principal, permitindo que o jogo continue processando
 * física e rede em background.
 */

const TARGET_FPS = 60;
const TICK_INTERVAL = 1000 / TARGET_FPS; // 16.666ms

let lastTickTime = 0;
let tickCount = 0;
let running = false;
let intervalId = null;

/**
 * Loop principal do Worker
 * Usa setInterval interno que não é throttled em Workers
 */
function startLoop() {
    if (running) return;
    running = true;
    lastTickTime = performance.now();
    
    intervalId = setInterval(() => {
        const now = performance.now();
        const elapsed = now - lastTickTime;
        
        // Envia tick para a thread principal
        tickCount++;
        self.postMessage({
            type: 'tick',
            timestamp: now,
            delta: elapsed,
            tickCount: tickCount
        });
        
        lastTickTime = now;
    }, TICK_INTERVAL);
}

function stopLoop() {
    if (!running) return;
    running = false;
    if (intervalId !== null) {
        clearInterval(intervalId);
        intervalId = null;
    }
}

// Escuta mensagens da thread principal
self.onmessage = function(e) {
    const { type } = e.data;
    
    switch (type) {
        case 'start':
            startLoop();
            self.postMessage({ type: 'started' });
            break;
            
        case 'stop':
            stopLoop();
            self.postMessage({ type: 'stopped' });
            break;
            
        case 'ping':
            // Usado para verificar se o Worker está vivo
            self.postMessage({ type: 'pong', timestamp: performance.now() });
            break;
    }
};

// Inicia automaticamente quando o Worker é criado
startLoop();

#!/bin/bash
# Script para hospedar Matchbox Server com ngrok
# O jogo pode ser acessado via Vercel, só precisamos do matchbox para multiplayer

set -e

# Cores para output
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
CYAN='\033[0;36m'
RED='\033[0;31m'
NC='\033[0m'

echo -e "${CYAN}╔════════════════════════════════════════════╗${NC}"
echo -e "${CYAN}║    🎮 Rustball - Matchbox Server + Ngrok   ║${NC}"
echo -e "${CYAN}╚════════════════════════════════════════════╝${NC}"
echo ""

# Verifica dependências
if ! command -v ngrok &> /dev/null; then
    echo -e "${RED}❌ ngrok não encontrado. Instale com:${NC}"
    echo -e "   ${CYAN}snap install ngrok${NC}"
    echo -e "   ${CYAN}ngrok config add-authtoken SEU_TOKEN${NC}"
    exit 1
fi

if ! command -v matchbox_server &> /dev/null; then
    echo -e "${RED}❌ matchbox_server não encontrado. Instale com:${NC}"
    echo -e "   ${CYAN}cargo install matchbox_server${NC}"
    exit 1
fi

# Mata processos anteriores se existirem
pkill -f "matchbox_server" 2>/dev/null || true
pkill -f "ngrok" 2>/dev/null || true

sleep 1

# Inicia matchbox_server local
echo -e "${YELLOW}Iniciando Matchbox Server na porta 3536...${NC}"
matchbox_server 127.0.0.1:3536 &
MATCHBOX_PID=$!
sleep 1

# Subdomínio fixo do ngrok
NGROK_DOMAIN="central-grouse-gradually.ngrok-free.app"
WSS_URL="wss://${NGROK_DOMAIN}"

# Inicia ngrok para o matchbox (WebSocket) com subdomínio fixo
echo -e "${YELLOW}Iniciando ngrok tunnel (${NGROK_DOMAIN})...${NC}"
ngrok http --url=${NGROK_DOMAIN} 3536 --log=stdout > /tmp/ngrok.log 2>&1 &
NGROK_PID=$!
sleep 3

echo ""
echo -e "${GREEN}════════════════════════════════════════════════════════════${NC}"
echo -e "${GREEN}✅ Matchbox Server rodando!${NC}"
echo ""
echo -e "🔌 ${CYAN}Matchbox URL:${NC} ${WSS_URL}"
echo ""
echo -e "${YELLOW}Para jogar:${NC}"
echo -e "  1. Atualize MATCHBOX_SERVERS em web/game.js com a URL acima"
echo -e "  2. Faça deploy: ${CYAN}vercel --prod${NC}"
echo -e "  3. Ou rode localmente: ${CYAN}python3 -m http.server 8080${NC}"
echo ""
echo -e "Pressione ${CYAN}Ctrl+C${NC} para parar."
echo -e "${GREEN}════════════════════════════════════════════════════════════${NC}"

# Função para limpar ao sair
cleanup() {
    echo ""
    echo -e "${YELLOW}Parando servidores...${NC}"
    kill $MATCHBOX_PID 2>/dev/null || true
    kill $NGROK_PID 2>/dev/null || true
    pkill -f "ngrok" 2>/dev/null || true
    echo -e "${GREEN}✅ Parado.${NC}"
    exit 0
}

trap cleanup SIGINT SIGTERM

# Mantém o script rodando
wait

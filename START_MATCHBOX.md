# Como Rodar Servidor Matchbox Local

O servidor público pode estar offline. Para testar multiplayer localmente, você precisa rodar um servidor Matchbox.

## Opção 1: Usando Docker (Mais Fácil)

```bash
docker run -p 3536:3536 ghcr.io/johanhelsing/matchbox_server:latest
```

## Opção 2: Instalar via Cargo

```bash
# Instala o servidor Matchbox
cargo install matchbox_server

# Roda o servidor
matchbox_server
```

O servidor estará rodando em `ws://localhost:3536`

## Testando

1. Deixe o servidor rodando em um terminal
2. Abra o jogo em dois navegadores (ou abas)
3. No Client 1: Clique em "Criar Sala"
4. No Client 2: Cole o ID e clique em "Entrar"

O código já está configurado para tentar `localhost:3536` primeiro!

## Alternativa: Servidor Público

Se você quiser usar um servidor público que esteja funcionando, edite `web/game.js` e adicione o servidor na lista `MATCHBOX_SERVERS`.

Servidores públicos conhecidos:
- `wss://match.gd` (experimental)
- `wss://matchbox.johanhelsing.studio` (pode estar offline)

## Troubleshooting

Se o erro persistir, verifique:
1. Se o servidor Matchbox está rodando (`lsof -i:3536`)
2. Se não há firewall bloqueando a porta 3536
3. Se ambos os clientes estão usando o mesmo servidor

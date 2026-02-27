# Matchbox Server para Rustball

Para o multiplayer funcionar em produção, você precisa de um servidor de sinalização WebRTC (matchbox_server).

## Opção 1: Hospedar no Fly.io (Gratuito)

1. Instale o Fly CLI:
```bash
curl -L https://fly.io/install.sh | sh
```

2. Faça login:
```bash
fly auth signup  # ou fly auth login
```

3. Crie o app:
```bash
mkdir matchbox-server && cd matchbox-server
fly launch --image ghcr.io/johanhelsing/matchbox_server:main --internal-port 3536 --name rustball-matchbox
```

4. Configure para WebSocket (edite o fly.toml gerado):
```toml
[http_service]
  internal_port = 3536
  force_https = true
  auto_stop_machines = false
  auto_start_machines = true
  min_machines_running = 1

[[services]]
  internal_port = 3536
  protocol = "tcp"

  [[services.ports]]
    port = 443
    handlers = ["tls", "http"]

  [[services.ports]]
    port = 80
    handlers = ["http"]
```

5. Deploy:
```bash
fly deploy
```

6. Seu servidor estará em: `wss://rustball-matchbox.fly.dev`

## Opção 2: Hospedar no Railway (Gratuito com limites)

1. Vá em https://railway.app
2. New Project → Deploy from Docker Image
3. Use: `ghcr.io/johanhelsing/matchbox_server:main`
4. Configure a porta: 3536
5. Copie a URL gerada

## Opção 3: Servidor Local (Desenvolvimento)

```bash
cargo install matchbox_server
matchbox_server 127.0.0.1:3536
```

## Atualizando o game.js

Após hospedar, atualize a URL em `web/game.js`:

```javascript
const MATCHBOX_SERVERS = isLocalhost 
    ? ['ws://localhost:3536', 'wss://SEU-SERVIDOR.fly.dev']
    : ['wss://SEU-SERVIDOR.fly.dev'];
```

#!/bin/bash
# Script de build para Rustball

set -e

echo "🔨 Building Rustball WASM..."

# Build WASM com wasm-pack
wasm-pack build --target web --out-dir pkg

echo "✅ Build complete!"
echo ""
echo "📦 Output in ./pkg/"
echo ""
echo "To run locally:"
echo "  python3 -m http.server 8080"
echo "  Then open http://localhost:8080/web/index.html"

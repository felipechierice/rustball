#!/bin/bash
# Script de build para Rustball

set -e

echo "🔨 Building Rustball WASM..."

# Desabilita reference-types para compatibilidade com navegadores mais antigos
# Rust 1.82+ ativa reference-types por padrão, o que quebra navegadores antigos
# -C target-cpu=mvp força o WASM a usar apenas features básicas
export RUSTFLAGS="-C target-cpu=mvp"

# Build WASM com cargo
cargo build --target wasm32-unknown-unknown --release

echo "🔗 Running wasm-bindgen..."

# Gera os bindings JS/TS
wasm-bindgen \
    --target web \
    --out-dir pkg \
    target/wasm32-unknown-unknown/release/rustball.wasm

echo "📦 Optimizing with wasm-opt..."
if command -v wasm-opt &> /dev/null; then
    wasm-opt -O3 -o pkg/rustball_bg.wasm pkg/rustball_bg.wasm
    echo "   ✓ wasm-opt applied"
else
    echo "   ⚠ wasm-opt not found, skipping optimization"
fi

echo ""
echo "✅ Build complete!"
echo ""
echo "📦 Output in ./pkg/"
echo ""
echo "To run locally:"
echo "  python3 -m http.server 8080"
echo "  Then open http://localhost:8080/web/index.html"

echo "✅ Build complete!"
echo ""
echo "📦 Output in ./pkg/"
echo ""
echo "To run locally:"
echo "  python3 -m http.server 8080"
echo "  Then open http://localhost:8080/web/index.html"

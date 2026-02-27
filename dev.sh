#!/bin/bash
# Script para desenvolvimento local

set -e

# Build
./build.sh

# Start server
echo "🚀 Starting development server..."
echo "   Open http://localhost:8080/web/index.html"
echo ""

python3 -m http.server 8080

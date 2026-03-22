#!/bin/bash

# Tiny Code Agent Launcher

set -e

# Check for .env file
if [ ! -f .env ]; then
    echo "⚠️  Warning: .env file not found"
    echo "📝 Creating .env from .env.example..."
    
    if [ -f .env.example ]; then
        cp .env.example .env
        echo "✅ Created .env file"
        echo ""
        echo "⚠️  Please edit .env and add your OPENAI_API_KEY"
        echo "   Required variables:"
        echo "   - OPENAI_API_KEY: Your OpenAI API key"
        echo "   - OPENAI_BASE_URL: API base URL (optional, defaults to https://api.openai.com/v1)"
        echo "   - MODEL_NAME: Model to use (optional, defaults to gpt-4o)"
        echo ""
        read -p "Press Enter after you've configured .env, or Ctrl+C to exit..."
    else
        echo "❌ Error: .env.example not found"
        exit 1
    fi
fi

# Load environment variables
export $(cat .env | grep -v '^#' | grep -v '^$' | xargs)

# Check for OPENAI_API_KEY
if [ -z "$OPENAI_API_KEY" ]; then
    echo "❌ Error: OPENAI_API_KEY not set in .env"
    echo "Please add your API key to the .env file"
    exit 1
fi

# Build if necessary
if [ ! -f target/release/tiny-code-agent ]; then
    echo "🔨 Building tiny-code-agent..."
    cargo build --release
fi

# Run the agent
echo ""
echo "🚀 Starting Tiny Code Agent..."
echo "   Workspace: $(pwd)"
echo "   Model: ${MODEL_NAME:-gpt-4o}"
echo ""
echo "Type your prompt or use .exit to quit"
echo "--------------------------------------------------"
echo ""

# Pass any arguments to the agent, or run in REPL mode
./target/release/tiny-code-agent "$@"
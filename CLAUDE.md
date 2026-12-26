# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Development Commands

### Build and Development
```bash
# Install dependencies
npm install

# Development mode (auto-reload)
npm run tauri dev

# Production build
npm run tauri build

# Frontend only development
npm run dev

# Build frontend only
npm run build

# Preview built frontend
npm run preview
```

### Testing
```bash
# Run all tests
cargo test --lib

# Run specific test module
cargo test database::tests --lib
cargo test queue_manager::tests --lib
cargo test ai_service::tests --lib
cargo test config::tests --lib

# Run single test
cargo test test_database_initialization --lib

# Run tests with output
cargo test --lib -- --nocapture

# Run provider tests (comprehensive existing coverage)
cargo test providers::tests --lib
```

### Linting and Type Checking
```bash
# Rust linting and formatting
cargo fmt
cargo clippy
cargo check

# TypeScript type checking
npx tsc --noEmit

# Frontend build (includes TypeScript compilation)
npm run build
```

## Architecture Overview

### Core Application Structure
This is a **Tauri-based desktop application** that enhances productivity through AI-powered clipboard management and multimodal AI integration. The architecture follows a **modular provider pattern** with clear separation between backend (Rust) and frontend (TypeScript).

### Key Architectural Components

#### 1. Provider System (`src-tauri/src/providers/`)
**Central abstraction layer** that enables pluggable implementations:
- **AI Providers**: OpenAI, Anthropic, Local AI models with unified interface
- **Screenshot Providers**: Cross-platform screen capture (XCap for real, Mock for testing)
- **Text Processors**: Content analysis, entity extraction, and text manipulation
- **Embedding Providers**: Vector embeddings for semantic search and context matching
- **Queue Providers**: Background task processing and job management

The registry pattern (`DefaultProviderRegistry`) allows runtime selection and switching between implementations.

#### 2. Database Layer (`src-tauri/src/database.rs`)
**SQLite-based persistence** with:
- **Copy Contexts**: Stores clipboard history with embeddings and screenshots
- **Action Logs**: Comprehensive logging of user interactions (copy/paste/long_paste)
- **Processing Queue**: Background task queue for AI operations
- **FTS5 Integration**: Full-text search capabilities across clipboard content
- **Migration System**: Versioned database schema evolution

#### 3. Queue Management (`src-tauri/src/queue_manager.rs`)
**Async processing pipeline** that handles:
- **Embedding Generation**: Background vector embedding creation
- **Context Analysis**: AI-powered content analysis
- **Paste Suggestions**: Intelligent paste recommendations based on context
- **Channel-based Communication**: Uses async-channel for reliable message passing

#### 4. AI Service Integration (`src-tauri/src/ai_service.rs`)
**Multi-provider AI abstraction** supporting:
- **Provider Switching**: Runtime switching between OpenAI, Anthropic, Local
- **Multimodal Support**: Text and image analysis capabilities
- **Request/Response Handling**: Unified interface despite different API structures
- **Error Handling**: Graceful degradation and fallback mechanisms

#### 5. Configuration Management (`src-tauri/src/config.rs`)
**Layered configuration system**:
- **Base Configuration**: Application defaults (`CrailConfig`)
- **User Overrides**: API keys, model preferences, custom settings (`UserAIConfig`)
- **Effective Configuration**: Runtime merging of base + user settings
- **Persistence**: JSON-based configuration file storage

### Core Workflow
1. **Global Shortcuts**: Alt+C/Alt+V trigger clipboard operations
2. **Context Capture**: Screenshot + app context captured during copy operations
3. **Background Processing**: Queue manager handles AI analysis and embedding generation
4. **Intelligent Paste**: AI suggests context-aware paste content
5. **Persistence**: All operations logged and contexts stored for future reference

### Platform Integration
- **macOS**: CoreGraphics for screen capture permissions and cursor tracking
- **Linux**: GTK/WebKit2 integration with XCap for screen capture
- **Windows**: WebView2 integration with native Windows APIs
- **Cross-platform**: Enigo for keyboard simulation, Tauri for native APIs

### Data Flow
```
User Action (Alt+C/V) → Global Shortcut Handler → Context Capture → Database Storage → Queue Processing → AI Analysis → User Notification/Suggestion
```

### Testing Architecture
Comprehensive test coverage using:
- **rstest**: Parameterized testing with fixtures
- **tokio-test**: Async testing support
- **tempfile**: Isolated test environments
- **Mock Providers**: Reliable testing without external dependencies

Key test modules:
- `database::tests` - CRUD operations, search, migrations
- `queue_manager::tests` - Async processing, concurrency
- `ai_service::tests` - Provider integration, serialization
- `config::tests` - Configuration management, persistence
- `providers::tests` - Provider implementations (already well-tested)

### Important Implementation Notes

#### State Management
The application uses Tauri's state management with `Arc<Mutex<T>>` for thread-safe shared state across:
- `DatabaseManager`: SQLite connection pool
- `ConfigManager`: Configuration access
- `QueueManager`: Background processing
- `DefaultProviderRegistry`: Provider instances

#### Global Shortcuts
Platform-specific keyboard hook implementations:
- Uses `tauri-plugin-global-shortcut` for cross-platform support
- Alt+C: Enhanced copy with context capture
- Alt+V: Smart paste (short press) vs AI toolbar (long press)

#### Screenshot Integration
Screen capture requires platform-specific permissions:
- macOS: Requires Screen Recording permission (handled in app)
- Linux: Uses XCap library with GTK integration
- Windows: Uses native Windows APIs through WebView2

#### Database Migrations
Uses custom migration system (`migrations_simple.rs`) for schema evolution with:
- Version tracking in `migration_history` table
- Checksum validation for migration integrity
- Forward-only migration support

When working with this codebase, remember that the provider system is the key abstraction - most functionality can be extended by implementing the appropriate traits and registering new providers with the registry.
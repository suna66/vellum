# AGENTS.md

本リポジトリは、Rust と `wgpu`（v30系）を用いた Three.js 風の軽量 2D 描画ライブラリおよびアプリケーションのプロジェクトです。
ネイティブ環境および WebAssembly（`wasm32-unknown-unknown` / Web Worker `OffscreenCanvas`）の両方で動作することを前提とします。

## 1. 開発・検証コマンド（必須実行）

コードを変更した際は、完了前に必ず以下のコマンドを順に実行し、エラーおよび警告がないことを確認してください。

```bash
# 1. フォーマット適用（4スペースインデント）
cargo fmt

# 2. ネイティブビルドチェック
cargo check --all-targets

# 3. WebAssembly ターゲットのビルドチェック（Wasm互換性の検証）
cargo check --target wasm32-unknown-unknown

# 4. 静的解析（警告をエラーとして扱う）
cargo clippy --all-targets -- -D warnings

# 5. ユニットテスト実行
cargo test

## 2.ウィンドウ管理（winit）の扱いに関する仕様
- **ライブラリ本体（`src/`）は `winit` に依存させないこと。** 描画先の受け取りには `wgpu::SurfaceTarget`（および Wasm 用の `HtmlCanvasElement` / `OffscreenCanvas`）を使用し、特定のウィンドウシステムやイベントループに縛られない設計にする。
- ネイティブ環境での動作確認用として、`[dev-dependencies]` に `winit = "0.30"` と `pollster` を追加し、`examples/demo.rs` に `winit` のウィンドウ上で `Mesh` と `InstancedMesh` を描画・回転・反転させる最小デモを実装すること。


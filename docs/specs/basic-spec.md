Rustと `wgpu`（バージョン 30系）を使用して、Three.js風の直感的なAPIを持つ軽量2D描画ライブラリクレートを作成してください。
ネイティブ環境と WebAssembly（`wasm32-unknown-unknown`）の両方で動作する実用構成にしてください。

### 1. 技術スタックと依存関係（Cargo.toml）
- `wgpu = "30"`（Wasm向けに `features = ["webgpu", "webgl"]` 等を適切に設定）
- `glam`（行列・ベクトル演算、`bytemuck` feature有効化）
- `bytemuck`（`Pod`, `Zeroable` によるバッファ転送）
- `image`（`default-features = false, features = ["png", "jpeg"]` でWasmでもコンパイル可能にする）
- `#[cfg(target_arch = "wasm32")]` 用の依存関係：
  - `wasm-bindgen`, `wasm-bindgen-futures`, `js-sys`
  - `web-sys`（`Window`, `HtmlCanvasElement`, `OffscreenCanvas` などの必要なfeaturesを有効化）

### 2. Three.js風APIの設計要件
以下の構造体・メソッドをモジュール分割して実装してください。

1. **`Renderer`**
   - `pub async fn new(...) -> Result<Self, ...>`：Wasm環境での `request_adapter` / `request_device` に対応するため必ず `async` で実装する。
   - ネイティブのウィンドウハンドルだけでなく、Wasm向けに `web_sys::HtmlCanvasElement` および Web Worker内の `web_sys::OffscreenCanvas` から初期化できるコンストラクタ（`from_canvas`, `from_offscreen_canvas`）を用意する。
   - `pub fn resize(&mut self, width: u32, height: u32)`：幅・高さ0のガード処理を含め、Surfaceの安全な再構成を行う。
   - `pub fn render(&mut self, scene: &Scene, camera: &OrthographicCamera)`：背景クリア色を指定して、シーン内の全 `Mesh` および `InstancedMesh` を描画する。
   - アルファブレンディング（標準的な透過合成 `ALPHA_BLENDING`）を有効にする。

2. **`OrthographicCamera`**
   - `new(left, right, top, bottom, near, far)` で正射影行列を構築する。
   - `position: Vec3`、`rotation_z: f32`（ラジアン）、`scale: Vec2`（または `flip_x: bool`, `flip_y: bool`）を持ち、カメラ自身の移動・Z軸回転・左右反転をビュー行列に反映できる。
   - 射影範囲（`left, right, top, bottom`）を動的に更新するメソッドを持つ。

3. **`PlaneGeometry`**
   - `new(width: f32, height: f32)`：中心を原点 `(0, 0, 0)` とし、適切なUV座標 `(0.0..1.0)` を持つ4頂点・6インデックスの板ポリゴンを生成する。

4. **`Texture` と `MeshBasicMaterial`**
   - `Texture`：Wasm環境でファイルシステムに依存しないよう、**生のRGBAバイト列（`&[u8]`, width, height）から生成するメソッド**と、**PNG/JPEGのバイトスライス（`&[u8]`）をデコードして生成するメソッド**の両方を用意する。サンプラー設定（Linear / Nearest）も指定可能にする。
   - `MeshBasicMaterial`：乗算カラー（`color: [f32; 4]`）、不透明度（`opacity: f32`）、オプションの `Texture`（未指定時は1x1の白テクスチャをフォールバックとして使用し、単一シェーダーで扱えるようにする）を持つ。
      - ブレンドモード（blending: BlendMode)
          - Normal（通常）：標準のアルファブレンド
          - Additive（加算）：光・エフェクト・パーティクル表現
          - Multiply（乗算）：影の落とし込み、線画の上からの着色・マーカー重ね塗り
      - V オフセット＆リピート（uv_offset: Vec2, uv_repeat: Vec2）
          - 1枚の大きな画像（テクスチャアトラス／スプライトシート）から特定のコマだけを切り出して描画したり、背景パターンをタイル状に敷き詰めたりする用途で利用
   - `ShaderMaterial`: 任意の WGSL フラグメントシェーダーとカスタム Uniform を渡せるマテリアル。グリッド背景、ブラシの質感生成、アウトライン、UVスクロール、色調補正など、2D特有の表現をライブラリ本体に手を加えず実装できるようにする。
   - `LineBasicMaterial`: 選択枠、ガイド線、ベクターパス、デバッグ用の当たり判定枠などの描画用（LineList / LineStrip トポロジー）

5. **`Mesh`（通常メッシュ）**
   - `new(geometry, material)` で生成する。
   - `position: Vec3`、`rotation_z: f32`、`scale: Vec2`、`visible: bool` を持つ。`scale.x` に負の値（例: `-1.0`）を設定することで簡単に左右反転できる。

6. **`InstancedMesh`（インスタンス描画メッシュ）**
   - `new(geometry, material, max_count: u32)` で最大インスタンス数を指定して生成する。
   - `pub count: u32`：実際に描画する有効インスタンス数を動的に変更できる（`0..=max_count`）。
   - `set_transform_at(&mut self, index: u32, position: Vec3, rotation_z: f32, scale: Vec2)`（または `set_matrix_at`）：インスタンスごとの位置・Z軸回転・左右反転（負のスケール）を設定できる。
   - `set_color_at(&mut self, index: u32, color: [f32; 4])`：インスタンスごとの乗算カラー・アルファ値を個別に設定できる（デフォルトは白 `[1.0, 1.0, 1.0, 1.0]`）。
   - インスタンスデータ変更時に dirty フラグ等で管理し、描画時に必要な範囲だけを効率よくGPUのインスタンスバッファ（`VertexStepMode::Instance`）へ転送する。
   - `InstancedMesh` 自体にも全体の基準となる `position: Vec3`、`rotation_z: f32`、`scale: Vec2`、`visible: bool` を持たせる。

7. **`Scene`**
   - `Mesh` と `InstancedMesh` の両方を追加・保持・削除できるシンプルなフラット構造（例：`add_mesh`, `add_instanced_mesh` または統一トレイト/Enumで管理）。

### 3. 実装上の必須ルール（バグ防止）
- **背面カリングの無効化**：ポリゴン・インスタンス・カメラを左右反転（マイナススケール）させた際に頂点の巻き順が反転して消えるのを防ぐため、`PrimitiveState` では必ず `cull_mode: None` を指定すること。
- **パイプラインとシェーダーの統一設計**：通常の `Mesh` も内部的には「要素数1のインスタンスバッファ（単位行列＋白カラー）」として扱うなどして、`Mesh` と `InstancedMesh` でレンダーパイプラインおよびWGSLシェーダーを共通化し、コードの重複とバグを防ぐこと。
- **複数オブジェクトの独立描画**：1フレーム内で複数の `Mesh` や `InstancedMesh` を描画した際、バッファのデータ競合（最後のオブジェクトの値で上書きされるバグ）が起きないよう、オブジェクトごとに独立したインスタンスバッファおよびマテリアル用 `BindGroup` を保持して描画すること。
- **WGSLシェーダー**：`Projection * View * MeshModel * InstanceModel` の順で座標変換し、`TextureColor * MaterialColor * MaterialOpacity * InstanceColor` を出力するクリーンなWGSLを記述すること。

### 4. 出力形式
- ディレクトリ構成案と `Cargo.toml` の全記述
- 各モジュールの完全なRustソースコードとWGSLシェーダーコード（省略や `todo!()` なし）
- Wasm（`wasm-pack` または `cargo check --target wasm32-unknown-unknown`）でのビルド確認コマンドと、通常 `Mesh` と `InstancedMesh` の両方を使った簡単な利用例



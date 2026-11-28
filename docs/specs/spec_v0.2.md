## 追加要件

本ライブラリは、ゲームだけでなくスケッチブック（お絵描き）エンジンとしても利用したいと考えているので、それに必要な機能を追加する。

## 追加機能
1. オフスクリーン描画（RenderTarget）
  -  必要な API イメージ
  -  RenderTarget::new(width, height)：描画先にもなり、Texture としてマテリアルに貼ることもできるテクスチャリソース。
  -  renderer.set_render_target(Some(&layer_target)) / None（画面に戻す）。
  -  renderer.clear()：画面だけでなく、現在の RenderTarget を透明 [0.0, 0.0, 0.0, 0.0] でクリアする機能（ストローク確定前の一時レイヤー初期化に必須）。

2. ブレンドモードの追加
  - MeshBasicMaterial / ShaderMaterial のブレンド設定に追加
  - Normal：通常のアルファブレンド
  - Erase（消しゴム / DestinationOut）：描画したアルファ値の分だけ、描き込み先のアルファ値を削って透明にするブレンド
  - Max（比較・明 / 濃さ上限）：同じストローク内でスタンプが重なっても不透明度が上限以上に濃くならない合成
  - Multiply（乗算）：レイヤー焼き付けや、線画の下からの着色用

3. テクスチャの部分更新とピクセル読み出し
  - 保存（PNG/PSD出力）や、タイル単位（例：256×256px）でのメモリ効率の良い Undo/Redo を実現するため
  - Texture::write_region(x, y, width, height, rgba_bytes)
     - queue.write_texture をラップしたメソッド。Undo/Redo 時に変更があったタイル領域だけを GPU テクスチャへ書き戻したり、動的に生成したブラシ先端テクスチャを流し込んだりするのに使います
  - RenderTarget::read_pixels(x, y, width, height) -> Vec<u8>（非同期）
     - ステージングバッファ経由で GPU テクスチャから RGBA バイト列を読み出すメソッド。Wasm（WebGPU）ではバッファのマップが非同期になるため、最初から async fn としてライブラリ内に隠蔽しておくとネイティブ・Wasm 両方で同じコードで保存・差分取得ができます

4. 描画範囲の制限
  - renderer.set_scissor_rect(Some([x, y, width, height]))
     - 最小矩形（Dirty Rect）だけに GPU の書き込み範囲を制限する機能 

5. InstancedMesh へのカスタムデータ枠（vec4）の追加
  - set_custom_at(&mut self, index: u32, data: [f32; 4])
     - インスタンスバッファに汎用的な vec4<f32> を1つ追加しておきます。ここに [筆圧(pressure), 傾きX, 傾きY, ランダムシード] などを詰めて渡せば、ShaderMaterial 側で鉛筆の粒状感（紙の凹凸との干渉）やペン先の角度・太さ変化を 1 ドローコールで計算できます

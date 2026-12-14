// Render one frame of a film with the WASM CPU core. No browser needed:
// Node's V8 engine executes the same module a browser would.
//
// Build first:
//   cargo build --release --target wasm32-unknown-unknown --no-default-features
// Usage:
//   node examples/wasm-render.mjs <path-to-wasm> [film_index] [frame] [width] [height] [out.ppm]
import { readFileSync, writeFileSync } from 'node:fs';

const [wasmPath, filmArg = '0', frameArg = '36', wArg = '480', hArg = '270', outArg = 'frame.ppm'] =
  process.argv.slice(2);
const film = Number(filmArg);
const frame = Number(frameArg);
const width = Number(wArg);
const height = Number(hArg);

const bytes = readFileSync(wasmPath);
const { instance } = await WebAssembly.instantiate(bytes);
const { memory, er0s_film_count, er0s_render_frame, er0s_frame_bytes } = instance.exports;

console.log('films:', er0s_film_count());
const ptr = er0s_render_frame(film, frame, width, height);
if (!ptr) {
  console.error('render failed');
  process.exit(1);
}
const len = er0s_frame_bytes();
const rgb = new Uint8Array(memory.buffer, ptr, len);
const header = Buffer.from(`P6\n${width} ${height}\n255\n`);
writeFileSync(outArg, Buffer.concat([header, Buffer.from(rgb)]));
console.log(`wrote ${outArg} (${width}x${height}, ${len} bytes)`);

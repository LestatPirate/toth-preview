// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// Efeitos sobre píxeis (pixelização e desfoque), em RGBA de 8 bits.

/// Pixeliza a imagem com células de lado aproximado `cell`: cada célula é a média dos píxeis que cobre.
/// O número de colunas/linhas é arredondado e a região divide-se por igual, por isso não sobram faixas finas nas bordas.
export function pixelate(img: ImageData, cell: number): ImageData {
  const { width: w, height: h, data: src } = img;
  const out = new ImageData(w, h);
  const dst = out.data;
  const cols = Math.max(1, Math.round(w / Math.max(cell, 1)));
  const rows = Math.max(1, Math.round(h / Math.max(cell, 1)));
  for (let cy = 0; cy < rows; cy++) {
    const y0 = Math.floor((cy * h) / rows);
    const y1 = Math.floor(((cy + 1) * h) / rows);
    for (let cx = 0; cx < cols; cx++) {
      const x0 = Math.floor((cx * w) / cols);
      const x1 = Math.floor(((cx + 1) * w) / cols);
      let r = 0, g = 0, b = 0, a = 0;
      for (let y = y0; y < y1; y++) {
        for (let x = x0; x < x1; x++) {
          const o = (y * w + x) * 4;
          r += src[o]; g += src[o + 1]; b += src[o + 2]; a += src[o + 3];
        }
      }
      const n = Math.max(1, (y1 - y0) * (x1 - x0));
      const half = n >> 1;
      const ar = ((r + half) / n) | 0, ag = ((g + half) / n) | 0, ab = ((b + half) / n) | 0, aa = ((a + half) / n) | 0;
      for (let y = y0; y < y1; y++) {
        for (let x = x0; x < x1; x++) {
          const o = (y * w + x) * 4;
          dst[o] = ar; dst[o + 1] = ag; dst[o + 2] = ab; dst[o + 3] = aa;
        }
      }
    }
  }
  return out;
}

/// Larguras de três médias móveis que, seguidas, aproximam um desfoque gaussiano de desvio `sigma`.
function boxSizes(sigma: number): number[] {
  const n = 3;
  const ideal = Math.sqrt((12 * sigma * sigma) / n + 1);
  let low = Math.floor(ideal);
  if (low % 2 === 0) low--;
  low = Math.max(1, low);
  const high = low + 2;
  const m = Math.round((12 * sigma * sigma - n * low * low - 4 * n * low - 3 * n) / (-4 * low - 4));
  return [0, 1, 2].map((i) => (i < m ? low : high));
}

/// Média móvel numa direção, com as bordas estendidas (sem margens transparentes).
function boxPass(src: Float32Array, dst: Float32Array, w: number, h: number, radius: number, horizontal: boolean): void {
  const lines = horizontal ? h : w;
  const length = horizontal ? w : h;
  const step = horizontal ? 4 : w * 4;
  const window = radius * 2 + 1;
  for (let line = 0; line < lines; line++) {
    const start = horizontal ? line * w * 4 : line * 4;
    for (let c = 0; c < 4; c++) {
      let sum = 0;
      for (let k = -radius; k <= radius; k++) {
        const i = Math.min(length - 1, Math.max(0, k));
        sum += src[start + i * step + c];
      }
      for (let i = 0; i < length; i++) {
        dst[start + i * step + c] = sum / window;
        const leaving = Math.max(0, i - radius);
        const entering = Math.min(length - 1, i + radius + 1);
        sum += src[start + entering * step + c] - src[start + leaving * step + c];
      }
    }
  }
}

/// Desfoque gaussiano de desvio `sigma` (em píxeis da imagem dada).
export function gaussianBlur(img: ImageData, sigma: number): ImageData {
  const { width: w, height: h } = img;
  if (sigma <= 0 || w < 1 || h < 1) return img;
  let a: Float32Array = new Float32Array(img.data);
  let b: Float32Array = new Float32Array(a.length);
  for (const size of boxSizes(sigma)) {
    const radius = (size - 1) >> 1;
    if (radius < 1) continue;
    boxPass(a, b, w, h, radius, true);
    boxPass(b, a, w, h, radius, false);
  }
  const out = new ImageData(w, h);
  for (let i = 0; i < a.length; i++) out.data[i] = a[i] + 0.5;
  return out;
}

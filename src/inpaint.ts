// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// Reparo por preenchimento: a região é preenchida a partir do que a rodeia. A conta faz-se no núcleo (é pesada),
// fora do desenho: o desenho pede o resultado; se ainda não existe, fica pedido e o desenho repete-se quando chegar.
// Como no Mac, nada disto se guarda na captura: recalcula-se quando o que está por baixo muda.

import { invoke } from "@tauri-apps/api/core";
import type { Rect } from "./types";

/// Resultados já calculados (os mais recentes), pela impressão digital do que estava por baixo.
const cache = new Map<string, ImageData>();
const pending = new Map<string, Promise<void>>();
const CACHE_LIMIT = 48;
let onReady: (() => void) | null = null;

/// Quem quer saber quando um preenchimento pedido fica pronto (para voltar a desenhar).
export function setEffectListener(listener: (() => void) | null): void {
  onReady = listener;
}

/// Espera por todos os preenchimentos pedidos (para exportar só com tudo calculado).
export async function effectsSettled(): Promise<boolean> {
  if (pending.size === 0) return false;
  await Promise.all([...pending.values()]);
  return true;
}

function fingerprint(data: Uint8ClampedArray): number {
  const words = new Uint32Array(data.buffer, data.byteOffset, data.byteLength >> 2);
  let h = 0x811c9dc5;
  for (let i = 0; i < words.length; i++) h = Math.imul(h ^ words[i], 0x01000193);
  return h >>> 0;
}

/// A região `hole` de `below` (o que já está desenhado, com margem à volta) preenchida a partir da vizinhança.
/// `mask`: cobertura dentro do buraco (0…255), ou `null` para o buraco todo. Devolve `null` enquanto não estiver
/// calculado.
export function inpainted(below: ImageData, hole: Rect, mask: Uint8Array | null, maskName: string): ImageData | null {
  const key = `${below.width}x${below.height}:${hole.x},${hole.y},${hole.width},${hole.height}:${maskName}:${fingerprint(below.data)}`;
  const done = cache.get(key);
  if (done) {
    // (volta para o fim: é o usado mais recentemente)
    cache.delete(key);
    cache.set(key, done);
    return done;
  }
  if (!pending.has(key)) {
    const body = new Uint8Array(below.data.length + (mask?.length ?? 0));
    body.set(below.data, 0);
    if (mask) body.set(mask, below.data.length);
    const headers = { w: String(below.width), h: String(below.height), hx: String(hole.x), hy: String(hole.y), hw: String(hole.width), hh: String(hole.height), mask: mask ? "1" : "0" };
    const job = invoke<ArrayBuffer | number[]>("inpaint_region", body, { headers })
      .then((raw) => {
        const bytes = raw instanceof ArrayBuffer ? new Uint8ClampedArray(raw) : Uint8ClampedArray.from(raw);
        cache.set(key, new ImageData(bytes, hole.width, hole.height));
        while (cache.size > CACHE_LIMIT) cache.delete(cache.keys().next().value as string);
      })
      .catch(() => undefined)
      .finally(() => {
        pending.delete(key);
        onReady?.();
      });
    pending.set(key, job);
  }
  return null;
}

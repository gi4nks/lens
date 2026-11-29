import type { CommandRecord } from '../db/LensDB.js';

export function cosineSimilarity(a: number[] | Float32Array, b: number[] | Float32Array): number {
  if (a.length === 0 || a.length !== b.length) return 0;
  let dotProduct = 0;
  let normA = 0;
  let normB = 0;
  for (let i = 0; i < a.length; i++) {
    dotProduct += a[i] * b[i];
    normA += a[i] * a[i];
    normB += b[i] * b[i];
  }
  const denominator = Math.sqrt(normA) * Math.sqrt(normB);
  return denominator === 0 ? 0 : dotProduct / denominator;
}

export function rankByCosine(query: number[] | Float32Array, records: CommandRecord[]): Array<{ record: CommandRecord; score: number }> {
  if (query.length === 0) return [];

  return records.flatMap(record => {
    if (!record.embedding || record.embedding.byteLength % Float32Array.BYTES_PER_ELEMENT !== 0) return [];
    const vector = new Float32Array(
      record.embedding.buffer,
      record.embedding.byteOffset,
      record.embedding.byteLength / Float32Array.BYTES_PER_ELEMENT,
    );
    const score = cosineSimilarity(query, vector);
    return Number.isFinite(score) ? [{ record, score }] : [];
  }).sort((a, b) => b.score - a.score);
}

import { afterEach, describe, expect, it } from 'vitest';
import { LensDB } from '../../db/LensDB.js';
import { rankByCosine, cosineSimilarity } from '../SemanticSearch.js';

function embedding(values: number[]): Buffer {
  return Buffer.from(new Float32Array(values).buffer);
}

describe('semantic history ranking', () => {
  let db: LensDB | undefined;

  afterEach(() => {
    db?.close();
    db = undefined;
  });

  it('finds a semantically related command when a text query has no FTS match', () => {
    db = new LensDB(':memory:');
    db.append({ command: 'git branch --show-current', output: '', exit_code: 0, cwd: '/tmp', timestamp: 1, embedding: embedding([1, 0]) });
    db.append({ command: 'git status --short', output: '', exit_code: 0, cwd: '/tmp', timestamp: 2, embedding: embedding([0.7, 0.7]) });
    db.append({ command: 'npm test', output: '', exit_code: 0, cwd: '/tmp', timestamp: 3, embedding: embedding([0, 1]) });

    const query = [0.99, 0.01]; // synthetic vector for “which branch am I on?”
    const semantic = rankByCosine(query, db.withEmbeddings())[0];
    const lexical = db.searchFts('which branch am I on');

    expect(semantic?.record.command).toBe('git branch --show-current');
    expect(semantic?.score).toBeGreaterThan(0.6);
    expect(lexical).toEqual([]);
  });

  it('returns no rank for empty, mismatched, or zero-norm vectors', () => {
    expect(cosineSimilarity([], [])).toBe(0);
    expect(cosineSimilarity([1, 0], [1])).toBe(0);
    expect(cosineSimilarity([0, 0], [1, 0])).toBe(0);
    expect(rankByCosine([], [])).toEqual([]);
  });
});

/**
 * Simple fuzzy matching — checks if all characters of the query appear
 * in order within the target string, and scores by proximity.
 */
export function fuzzyMatch(query: string, target: string): number | null {
  if (!query || !target) return null;
  const q = query.toLowerCase();
  const t = target.toLowerCase();

  let qi = 0;
  let score = 0;
  let prevIdx = -1;

  for (let ti = 0; ti < t.length && qi < q.length; ti++) {
    if (t[ti] === q[qi]) {
      // Bonus for consecutive matches
      if (prevIdx === ti - 1) score += 10;
      // Bonus for matching at word boundaries
      if (ti === 0 || t[ti - 1] === ' ' || t[ti - 1] === '/' || t[ti - 1] === '-') score += 5;
      // Bonus for matching the start of the target
      if (ti === 0) score += 15;
      // Base score per match
      score += 1;
      prevIdx = ti;
      qi++;
    }
  }

  if (qi < q.length) return null;

  // Normalize by target length and query length
  return score / (t.length + q.length);
}

/**
 * Score against multiple fields and return the best score.
 */
export function fuzzyMatchMulti(query: string, fields: string[]): number | null {
  let best: number | null = null;
  for (const field of fields) {
    const s = fuzzyMatch(query, field);
    if (s !== null && (best === null || s > best)) best = s;
  }
  return best;
}

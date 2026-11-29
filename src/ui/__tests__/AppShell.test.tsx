import { describe, expect, it } from 'vitest';
import { sliceHistoryForViewport } from '../AppShell.js';
import type { HistoryEntry } from '../../store/index.js';

describe('sliceHistoryForViewport', () => {
  it('budgets wrapped history lines so the prompt keeps its reserved viewport', () => {
    const history: HistoryEntry[] = Array.from({ length: 12 }, (_, index) => ({
      id: String(index),
      type: 'ai',
      content: 'A'.repeat(100),
      timestamp: index + 1,
    }));

    const narrow = sliceHistoryForViewport(history, 8, 0, 40);
    const wide = sliceHistoryForViewport(history, 8, 0, 140);

    expect(narrow.visibleHistory).toHaveLength(1);
    expect(wide.visibleHistory.length).toBeGreaterThan(narrow.visibleHistory.length);
    expect(narrow.visibleHistory.at(-1)?.id).toBe('11');
    expect(wide.visibleHistory.at(-1)?.id).toBe('11');
  });
});

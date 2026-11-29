import { afterEach, describe, expect, it, vi } from 'vitest';
import { execSync } from 'child_process';
import os from 'os';

vi.mock('child_process', () => ({ execSync: vi.fn() }));

import { copyToClipboard } from '../clipboard.js';

describe('copyToClipboard', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    vi.clearAllMocks();
  });

  it('uses pbcopy on macOS without shell interpolation', () => {
    vi.spyOn(os, 'platform').mockReturnValue('darwin');
    expect(copyToClipboard("output with $(touch /tmp/should-not-run)")).toBe(true);
    expect(execSync).toHaveBeenCalledWith('pbcopy', { input: "output with $(touch /tmp/should-not-run)" });
  });

  it('does not invoke a clipboard command for empty content', () => {
    expect(copyToClipboard('  ')).toBe(false);
    expect(execSync).not.toHaveBeenCalled();
  });
});

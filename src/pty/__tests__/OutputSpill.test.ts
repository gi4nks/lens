import fs from 'fs';
import os from 'os';
import path from 'path';
import { afterEach, describe, expect, it } from 'vitest';
import { OutputSpill } from '../OutputSpill.js';

const tempDirs: string[] = [];

afterEach(() => {
  for (const dir of tempDirs.splice(0)) fs.rmSync(dir, { recursive: true, force: true });
});

describe('OutputSpill', () => {
  it('preserves the complete output when spilling after the in-memory limit', async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-output-spill-'));
    tempDirs.push(dir);
    const filePath = path.join(dir, 'session', 'command.log');
    const writer = new OutputSpill(filePath);
    const lines = Array.from({ length: 750 }, (_, index) => `synthetic output ${index + 1}`);
    let output = '';

    lines.forEach((line, index) => {
      output += `${line}\n`;
      if (index >= 500) writer.append(line, output);
    });
    await writer.finish();

    expect(fs.readFileSync(filePath, 'utf8').split('\n').filter(Boolean)).toEqual(lines);
  });

  it('does not create a spill file unless the caller crosses its in-memory limit', async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'lens-output-spill-'));
    tempDirs.push(dir);
    const filePath = path.join(dir, 'session', 'command.log');
    const writer = new OutputSpill(filePath);

    await writer.finish();

    expect(fs.existsSync(filePath)).toBe(false);
  });
});

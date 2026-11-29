import fs from 'fs';
import path from 'path';

/** Stores the complete command output once the in-memory history limit is crossed. */
export class OutputSpill {
  private stream: fs.WriteStream | null = null;

  constructor(private readonly filePath: string) {}

  append(line: string, completeOutputSoFar: string): boolean {
    if (!this.stream) {
      fs.mkdirSync(path.dirname(this.filePath), { recursive: true });
      this.stream = fs.createWriteStream(this.filePath, { flags: 'a' });
      this.stream.write(completeOutputSoFar.endsWith('\n') ? completeOutputSoFar : `${completeOutputSoFar}\n`);
      return true;
    }

    this.stream.write(`${line}\n`);
    return false;
  }

  finish(): Promise<void> {
    if (!this.stream) return Promise.resolve();
    const stream = this.stream;
    this.stream = null;
    return new Promise((resolve, reject) => {
      stream.once('error', reject);
      stream.end(resolve);
    });
  }

  close(): void {
    this.stream?.end();
    this.stream = null;
  }
}

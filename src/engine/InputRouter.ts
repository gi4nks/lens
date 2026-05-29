import { ContextParser } from '../modules/ContextParser.js';

export type InputMode = 'shell' | 'ai' | 'slash';

export class InputRouter {
  async classify(input: string): Promise<InputMode> {
    if (input.startsWith('/')) return 'slash';
    const isShell = await ContextParser.isShellCommand(input);
    return isShell ? 'shell' : 'ai';
  }
}

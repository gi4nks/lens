import { LensPlugin } from '../PluginSystem.js';
import { safetyChecker } from '../../safety/SafetyChecker.js';
import { useAppStore } from '../../store/index.js';

export const safetyPlugin: LensPlugin = {
  name: 'safety',
  version: '1.0.0',
  description: 'Detects and confirms dangerous commands before execution',

  onCommand(command: string): string | null | undefined {
    const result = safetyChecker.check(command);
    if (result.isDangerous) {
      useAppStore.getState().setPendingSafetyCheck({ command, reason: result.reason });
      return null;
    }
    return undefined;
  },
};

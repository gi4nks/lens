import { LensPlugin } from '../PluginSystem.js';
import { ProjectAnalyzer } from '../../analyzer/ProjectAnalyzer.js';
import { useAppStore } from '../../store/index.js';

export const projectAnalyzerPlugin: LensPlugin = {
  name: 'project-analyzer',
  version: '1.0.0',
  description: 'Injects project type, structure, and symbol context into AI prompts',

  onSystemPrompt(prompt: string): string {
    const cwd = useAppStore.getState().cwd;
    const context = ProjectAnalyzer.getContext(cwd);
    return `${prompt}\n\n${context}`;
  },
};

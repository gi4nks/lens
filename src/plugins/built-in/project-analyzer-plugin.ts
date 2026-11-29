import { LensPlugin } from '../PluginSystem.js';
import { ProjectAnalyzer } from '../../analyzer/ProjectAnalyzer.js';
import { useAppStore } from '../../store/index.js';

export const projectAnalyzerPlugin: LensPlugin = {
  name: 'project-analyzer',
  version: '1.0.0',
  description: 'Injects project type, structure, and symbol context into AI prompts',

  onSystemPrompt(prompt: string): string {
    const state = useAppStore.getState();
    const activeSession = state.sessions.find(s => s.id === state.activeSessionId) || state.sessions[0];
    const cwd = activeSession?.cwd || state.cwd;
    const context = ProjectAnalyzer.getContext(cwd);
    return `${prompt}\n\nProject Context:\n${context}`;
  },
};

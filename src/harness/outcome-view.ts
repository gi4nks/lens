import type { RunOutcome } from './engine/index.js';

type AddHistory = (entry: { type: 'system' | 'ai' | 'shell'; content: string }) => void;

/**
 * Renders a harness RunOutcome into lens history entries (SPEC-101 §4.5).
 */
export function renderOutcome(outcome: RunOutcome, addHistory: AddHistory): void {
  switch (outcome.status) {
    case 'DONE': {
      const goals = outcome.state.satisfiedGoals.length > 0
        ? outcome.state.satisfiedGoals.join(', ')
        : '(no predicates)';
      addHistory({ type: 'system', content: `[Goal] ✅ DONE — satisfied: ${goals}` });
      const facts = Object.entries(outcome.state.facts);
      if (facts.length > 0) {
        const summary = facts
          .map(([k, f]) => `${k}=${JSON.stringify(f.value)}`)
          .join(' · ')
          .slice(0, 400);
        addHistory({ type: 'system', content: `[Goal] Facts: ${summary}` });
      }
      break;
    }
    case 'ESCALATED': {
      const intent = outcome.intent;
      addHistory({
        type: 'system',
        content: `[Goal] ⚠️ ESCALATED (${intent.reason}) — ${intent.purpose}`,
      });
      if (outcome.state.recovery.level > 0) {
        addHistory({ type: 'system', content: `[Goal] recovery level: ${outcome.state.recovery.level}` });
      }
      break;
    }
    case 'ABORTED': {
      addHistory({ type: 'system', content: `[Goal] ⛔ ABORTED — ${outcome.reason}` });
      break;
    }
  }
}

import { useSyncExternalStore } from 'react';
import type { InputEngine } from '../engine/InputEngine.js';
import type { InputState } from '../engine/InputState.js';

export function useInputEngine(engine: InputEngine): InputState {
  return useSyncExternalStore(
    (cb) => engine.subscribe(cb),
    () => engine.getSnapshot(),
    () => engine.getSnapshot(),
  );
}

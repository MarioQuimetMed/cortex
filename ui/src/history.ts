import { useCallback, useRef, useState } from 'react';
import type { Settings, Word } from './api';

export interface Doc { words: Word[]; settings: Settings }
interface State { past: Doc[]; doc: Doc | null; future: Doc[] }

const LIMIT = 200;

/** Documento con deshacer. Los cambios seguidos con la misma `key` (un deslizador) cuentan como uno. */
export function useHistory() {
  const [state, setState] = useState<State>({ past: [], doc: null, future: [] });
  const last = useRef({ key: '', time: 0 });

  const reset = useCallback((doc: Doc | null) => {
    last.current = { key: '', time: 0 };
    setState({ past: [], doc, future: [] });
  }, []);

  const change = useCallback((edit: (doc: Doc) => Doc, key = '') => {
    const now = Date.now();
    const merge = key !== '' && last.current.key === key && now - last.current.time < 900;
    last.current = { key, time: now };
    setState((s) => {
      if (!s.doc) return s;
      const doc = edit(s.doc);
      if (doc === s.doc) return s;
      return { past: merge ? s.past : [...s.past.slice(-LIMIT), s.doc], doc, future: [] };
    });
  }, []);

  const undo = useCallback(() => {
    last.current.key = '';
    setState((s) => (s.doc && s.past.length ? { past: s.past.slice(0, -1), doc: s.past.at(-1)!, future: [s.doc, ...s.future] } : s));
  }, []);
  const redo = useCallback(() => {
    last.current.key = '';
    setState((s) => (s.doc && s.future.length ? { past: [...s.past, s.doc], doc: s.future[0]!, future: s.future.slice(1) } : s));
  }, []);

  return { doc: state.doc, canUndo: state.past.length > 0, canRedo: state.future.length > 0, reset, change, undo, redo };
}

import { useEffect, useState } from 'react';
import { getDictationState, on } from '../bridge';
import type { DictationState } from '../types/ipc';

export interface UseDictationStateResult {
  state: DictationState | null;
  loading: boolean;
  error: unknown;
}

export function useDictationState(): UseDictationStateResult {
  const [state, setState] = useState<DictationState | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<unknown>(null);

  useEffect(() => {
    let active = true;

    const unlisten = on('dictation:state', (snapshot) => {
      if (!active) return;
      setState(snapshot);
      setLoading(false);
    });

    void getDictationState()
      .then((initial) => {
        if (!active) return;
        setState(initial);
        setError(null);
      })
      .catch((err: unknown) => {
        if (!active) return;
        setError(err);
      })
      .finally(() => {
        if (active) {
          setLoading(false);
        }
      });

    return () => {
      active = false;
      unlisten();
    };
  }, []);

  return {
    state,
    loading,
    error,
  };
}

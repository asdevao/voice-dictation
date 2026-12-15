import { getDictationState, on } from '../../bridge';

/** How long a retry may stay in the processing phase before history is re-read anyway. */
const RETRY_SETTLE_TIMEOUT_MS = 30_000;

/**
 * `retryDictation` can resolve as soon as processing *starts*. In that case the
 * history must not be re-read until the processing phase is over, otherwise the
 * record would still show its failed state and the user would be told the retry
 * failed while it is still running.
 *
 * Resolves immediately when no processing phase is running.
 */
export async function waitForRetryToSettle(): Promise<void> {
  const snapshot = await getDictationState().catch(() => null);
  if (!snapshot || snapshot.phase !== 'processing') {
    return;
  }
  await new Promise<void>((resolve) => {
    let unsubscribe: (() => void) | null = null;
    const finish = () => {
      clearTimeout(timer);
      unsubscribe?.();
      resolve();
    };
    const timer = setTimeout(finish, RETRY_SETTLE_TIMEOUT_MS);
    unsubscribe = on('dictation:state', (state) => {
      if (state.phase !== 'processing') {
        finish();
      }
    });
  });
}

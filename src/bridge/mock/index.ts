import type { Bridge } from '../types';
import { createMockAppDomain } from './app';
import { createMockDevicesDomain } from './devices';
import { createMockDiagnosticsDomain } from './diagnostics';
import { createMockDictationDomain } from './dictation';
import { createMockHistoryDomain } from './history';
import { createMockHotWordsDomain } from './hotwords';
import { createMockSettingsDomain } from './settings';
import { MockStore, type MockStoreOptions } from './store';
import { createMockUsageDomain } from './usage';

export function createMockBridge(options?: MockStoreOptions): Bridge {
  const store = new MockStore(options);

  return {
    ...createMockAppDomain(store),
    ...createMockDictationDomain(store),
    ...createMockSettingsDomain(store),
    ...createMockDevicesDomain(store),
    ...createMockHistoryDomain(store),
    ...createMockHotWordsDomain(store),
    ...createMockUsageDomain(store),
    ...createMockDiagnosticsDomain(store),
    on: (event, handler) => store.on(event, handler),
  };
}

export { MOCK_STORAGE_PREFIX, MockStore, createDefaultSettings, createIdleDictationState } from './store';
export {
  MOCK_CONNECTING_MS,
  MOCK_PROCESSING_MS,
  MOCK_RECORDING_TICK_MS,
  VOICE_ACTIVE_THRESHOLD,
} from './dictation';
export { createMockWavBytes } from './devices';
export { MOCK_NOTIFICATION_PREVIEW_DELAY_MS } from './diagnostics';

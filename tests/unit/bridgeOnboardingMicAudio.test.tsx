import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { readMicTestAudio, setOnboardingActive } from '../../src/bridge/index';
import { createMockBridge, createMockWavBytes } from '../../src/bridge/mock';
import type { LogEntry, MicTestAudio } from '../../src/types/ipc';

const MOCK_AUDIO_PATH = 'C:\\MockData\\VoiceDictation\\mic-test.wav';

function readAscii(bytes: number[], start: number, end: number): string {
  return String.fromCharCode(...bytes.slice(start, end));
}

describe('onboarding flag and mic test playback audio (IPC contract v1.3, mock bridge)', () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  afterEach(() => {
    window.localStorage.clear();
  });

  it('accepts the onboarding active flag and records each change in the log', async () => {
    const bridge = createMockBridge();

    await expect(bridge.setOnboardingActive({ active: true })).resolves.toBeUndefined();
    await expect(bridge.setOnboardingActive({ active: false })).resolves.toBeUndefined();

    const logs: LogEntry[] = await bridge.listLogs({ limit: 20 });
    expect(logs.some((entry) => entry.message === 'Onboarding active: true.')).toBe(true);
    expect(logs.some((entry) => entry.message === 'Onboarding active: false.')).toBe(true);
  });

  it('returns a structurally valid WAV for the mic test recording', async () => {
    const bridge = createMockBridge();

    const audio: MicTestAudio = await bridge.readMicTestAudio({ path: MOCK_AUDIO_PATH });

    expect(readAscii(audio.bytes, 0, 4)).toBe('RIFF');
    expect(readAscii(audio.bytes, 8, 12)).toBe('WAVE');
    expect(readAscii(audio.bytes, 12, 16)).toBe('fmt ');
    expect(readAscii(audio.bytes, 36, 40)).toBe('data');

    const view = new DataView(Uint8Array.from(audio.bytes).buffer);
    expect(view.getUint32(4, true)).toBe(audio.bytes.length - 8);
    expect(view.getUint32(16, true)).toBe(16);
    expect(view.getUint16(20, true)).toBe(1);
    expect(view.getUint16(22, true)).toBe(1);
    expect(view.getUint32(24, true)).toBe(16_000);
    expect(view.getUint16(34, true)).toBe(16);
    expect(view.getUint32(40, true)).toBe(audio.bytes.length - 44);
  });

  it('rejects a path outside the mic test folder with fileNotFound', async () => {
    const bridge = createMockBridge();

    await expect(bridge.readMicTestAudio({ path: 'C:\\Windows\\win.ini' })).rejects.toMatchObject({
      code: 'fileNotFound',
    });
  });

  it('exposes both commands through the default bridge module', async () => {
    await expect(setOnboardingActive({ active: true })).resolves.toBeUndefined();
    await expect(readMicTestAudio({ path: MOCK_AUDIO_PATH })).resolves.toMatchObject({
      bytes: expect.any(Array),
    });
  });

  it('builds deterministic mock WAV bytes (0.4 s mono 16 kHz tone)', () => {
    const first = createMockWavBytes();
    const second = createMockWavBytes();
    expect(first).toEqual(second);
    expect(first).toHaveLength(44 + 16_000 * 0.4 * 2);
  });
});

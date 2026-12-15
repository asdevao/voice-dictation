import type {
  InputDevice,
  MicTestAudio,
  ReadMicTestAudioRequest,
  StartMicTestRequest,
  TestResult,
} from '../../types/ipc';
import { createIpcError, type MockStore } from './store';

const MOCK_DEVICES: InputDevice[] = [
  { id: 'mock-mic-default', name: 'Default Microphone (Mock)', isDefault: true },
  { id: 'mock-mic-usb', name: 'USB Condenser Microphone (Mock)', isDefault: false },
];

const MIC_TEST_LEVELS = [0.04, 0.12, 0.25, 0.36, 0.22, 0.1, 0.05] as const;
const MIC_TEST_TICK_MS = 200;
const MIC_TEST_MAX_MS = 10_000;
const MOCK_AUDIO_PATH = 'C:\\MockData\\VoiceDictation\\mic-test.wav';

// Synthetic playback content: 16 kHz, 16-bit PCM, mono, a 0.4 s 440 Hz tone.
const MOCK_WAV_SAMPLE_RATE = 16_000;
const MOCK_WAV_DURATION_MS = 400;
const MOCK_WAV_HEADER_SIZE = 44;

/** Builds a complete WAV file as raw bytes so the mock can exercise real decoding and playback. */
export function createMockWavBytes(): number[] {
  const sampleCount = Math.round((MOCK_WAV_SAMPLE_RATE * MOCK_WAV_DURATION_MS) / 1000);
  const dataSize = sampleCount * 2;
  const bytes = new Array<number>(MOCK_WAV_HEADER_SIZE + dataSize).fill(0);

  const writeString = (offset: number, text: string) => {
    for (let i = 0; i < text.length; i += 1) {
      bytes[offset + i] = text.charCodeAt(i);
    }
  };
  const writeUint32 = (offset: number, value: number) => {
    for (let i = 0; i < 4; i += 1) {
      bytes[offset + i] = (value >>> (i * 8)) & 0xff;
    }
  };
  const writeUint16 = (offset: number, value: number) => {
    bytes[offset] = value & 0xff;
    bytes[offset + 1] = (value >>> 8) & 0xff;
  };

  writeString(0, 'RIFF');
  writeUint32(4, 36 + dataSize);
  writeString(8, 'WAVE');
  writeString(12, 'fmt ');
  writeUint32(16, 16);
  writeUint16(20, 1); // PCM
  writeUint16(22, 1); // mono
  writeUint32(24, MOCK_WAV_SAMPLE_RATE);
  writeUint32(28, MOCK_WAV_SAMPLE_RATE * 2);
  writeUint16(32, 2);
  writeUint16(34, 16);
  writeString(36, 'data');
  writeUint32(40, dataSize);
  for (let i = 0; i < sampleCount; i += 1) {
    const sample = Math.round(Math.sin((2 * Math.PI * 440 * i) / MOCK_WAV_SAMPLE_RATE) * 8000);
    writeUint16(MOCK_WAV_HEADER_SIZE + i * 2, sample & 0xffff);
  }
  return bytes;
}

export function createMockDevicesDomain(store: MockStore) {
  let micTimer: ReturnType<typeof setInterval> | null = null;

  function stopTimer(): void {
    if (micTimer !== null) {
      clearInterval(micTimer);
      micTimer = null;
    }
  }

  return {
    async listInputDevices(): Promise<InputDevice[]> {
      return structuredClone(MOCK_DEVICES);
    },

    async startMicTest(req: StartMicTestRequest): Promise<void> {
      stopTimer();
      let tick = 0;
      store.appendLog(
        'info',
        'mock::devices',
        `Started mic test (deviceId=${req.deviceId ?? 'default'}).`,
      );

      const emitStep = () => {
        const elapsedMs = tick * MIC_TEST_TICK_MS;
        const level = MIC_TEST_LEVELS[tick % MIC_TEST_LEVELS.length];
        if (elapsedMs >= MIC_TEST_MAX_MS) {
          stopTimer();
          store.emit('mic-test:update', {
            state: 'done',
            level: 0,
            elapsedMs: MIC_TEST_MAX_MS,
            hasVoice: true,
            audioPath: MOCK_AUDIO_PATH,
          });
          return;
        }
        store.emit('mic-test:update', {
          state: 'recording',
          level,
          elapsedMs,
          hasVoice: level > 0.08,
          audioPath: null,
        });
        tick += 1;
      };

      emitStep();
      micTimer = setInterval(emitStep, MIC_TEST_TICK_MS);
    },

    async stopMicTest(): Promise<void> {
      if (micTimer === null) {
        return;
      }
      stopTimer();
      store.emit('mic-test:update', {
        state: 'done',
        level: 0,
        elapsedMs: 1000,
        hasVoice: true,
        audioPath: MOCK_AUDIO_PATH,
      });
    },

    async readMicTestAudio(req: ReadMicTestAudioRequest): Promise<MicTestAudio> {
      if (req.path !== MOCK_AUDIO_PATH) {
        throw createIpcError('fileNotFound', 'Mic test audio was not found.');
      }
      const bytes = createMockWavBytes();
      store.appendLog('debug', 'mock::devices', `Read mic test audio (${bytes.length} bytes).`);
      return { bytes };
    },

    async checkMicrophone(): Promise<TestResult> {
      return {
        ok: true,
        code: 'ok',
        message: 'Mock microphone check passed.',
        elapsedMs: 65,
      };
    },
  };
}

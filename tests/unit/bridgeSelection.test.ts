import { describe, expect, it, vi } from 'vitest';
import { createBridgeController, hasTauriRuntime } from '../../src/bridge';
import { createMockBridge } from '../../src/bridge/mock';
import type { Bridge } from '../../src/bridge/types';

describe('bridge runtime selection logic', () => {
  it('detects Tauri runtime strictly via __TAURI_INTERNALS__ in window', () => {
    expect(hasTauriRuntime({})).toBe(false);
    expect(hasTauriRuntime(undefined)).toBe(false);
    expect(hasTauriRuntime({ __TAURI_INTERNALS__: {} })).toBe(true);
  });

  it('selects mock bridge when Tauri runtime is absent and never loads tauriBridge', async () => {
    const loadTauriBridge = vi.fn<() => Promise<Bridge>>();
    const createMock = vi.fn(() => createMockBridge());

    const controller = createBridgeController({
      isTauri: false,
      loadTauriBridge,
      createMock,
    });

    expect(controller.isMockBridge()).toBe(true);
    const first = await controller.getBridge();
    const second = await controller.getBridge();

    expect(first).toBe(second);
    expect(createMock).toHaveBeenCalledTimes(1);
    expect(loadTauriBridge).not.toHaveBeenCalled();
  });

  it('dynamically loads tauriBridge once when Tauri runtime is present and never falls back to mock', async () => {
    const fakeTauriBridge = {
      ...createMockBridge(),
      getAppInfo: vi.fn(async () => ({
        name: 'VoiceDictation',
        version: '1.0.0',
        dataDir: 'C:\\RealData',
        logDir: 'C:\\RealLogs',
      })),
      getSettings: vi.fn(async () => {
        throw { code: 'dbError', message: 'Simulated Rust IPC failure' };
      }),
    } satisfies Bridge;

    const loadTauriBridge = vi.fn(async () => fakeTauriBridge);
    const createMock = vi.fn(() => createMockBridge());

    const controller = createBridgeController({
      isTauri: true,
      loadTauriBridge,
      createMock,
    });

    expect(controller.isMockBridge()).toBe(false);
    const b1 = await controller.getBridge();
    const b2 = await controller.getBridge();

    expect(b1).toBe(fakeTauriBridge);
    expect(b2).toBe(fakeTauriBridge);
    expect(loadTauriBridge).toHaveBeenCalledTimes(1);
    expect(createMock).not.toHaveBeenCalled();

    // Command errors must propagate rather than falling back to mock data
    await expect(b1.getSettings()).rejects.toEqual({
      code: 'dbError',
      message: 'Simulated Rust IPC failure',
    });
  });

  it('safely unsubscribes events even if unsubscribed before async Tauri bridge resolves', async () => {
    const innerUnsub = vi.fn();
    const onSpy = vi.fn(() => innerUnsub);
    let resolveLoad!: (bridge: Bridge) => void;
    const loadPromise = new Promise<Bridge>((resolve) => {
      resolveLoad = resolve;
    });

    const controller = createBridgeController({
      isTauri: true,
      loadTauriBridge: () => loadPromise,
      createMock: () => createMockBridge(),
    });

    const unsubEarly = controller.on('app:navigate', vi.fn());
    unsubEarly();

    const unsubLater = controller.on('app:navigate', vi.fn());

    resolveLoad({
      ...createMockBridge(),
      on: onSpy,
    });
    await loadPromise;
    await Promise.resolve();

    // Early-unsubscribed listener is never attached; active listener is attached and cleaned up
    expect(onSpy).toHaveBeenCalledTimes(1);
    unsubLater();
    expect(innerUnsub).toHaveBeenCalledTimes(1);
  });
});

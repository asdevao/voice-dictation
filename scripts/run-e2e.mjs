#!/usr/bin/env node
// Runs the Playwright end-to-end tests against a Vite dev server that this
// process owns and always closes, so a finished run never leaves a dev server
// behind. If a dev server is already listening on the port (another run in
// progress), it is reused and Playwright is started directly.
//
// Usage:
//   node scripts/run-e2e.mjs                       # whole suite
//   node scripts/run-e2e.mjs tests/e2e/main.spec.ts
//   pnpm test:e2e tests/e2e/main.spec.ts --grep "home"
import { spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import net from 'node:net';

const projectRoot = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const require = createRequire(join(projectRoot, 'package.json'));

const host = process.env.VD_E2E_HOST ?? '127.0.0.1';
const port = Number(process.env.VD_E2E_PORT ?? 1420);
const waitMs = 60_000;

function isListening() {
  return new Promise((resolveListening) => {
    const socket = net.connect({ host, port });
    socket.setTimeout(500);
    const done = (ok) => {
      socket.destroy();
      resolveListening(ok);
    };
    socket.once('connect', () => done(true));
    socket.once('timeout', () => done(false));
    socket.once('error', () => done(false));
  });
}

async function waitUntilListening() {
  const deadline = Date.now() + waitMs;
  while (Date.now() < deadline) {
    if (await isListening()) return true;
    await new Promise((wait) => setTimeout(wait, 300));
  }
  return false;
}

async function startServer() {
  const { createServer } = require('vite');
  const server = await createServer({
    root: projectRoot,
    server: { host, port, strictPort: true },
  });
  await server.listen();
  return server;
}

function runPlaywright(args) {
  const packageEntry = require.resolve('@playwright/test');
  const cli = join(dirname(packageEntry), 'cli.js');
  return new Promise((resolveExit) => {
    const child = spawn(process.execPath, [cli, 'test', ...args], {
      cwd: projectRoot,
      stdio: 'inherit',
      env: process.env,
    });
    const forward = () => child.kill('SIGINT');
    process.once('SIGINT', forward);
    process.once('SIGTERM', forward);
    child.on('exit', (code, signal) => {
      process.removeListener('SIGINT', forward);
      process.removeListener('SIGTERM', forward);
      if (code === null && signal) {
        console.error(`Playwright was terminated by signal ${signal}`);
        resolveExit(1);
        return;
      }
      resolveExit(code ?? 1);
    });
    child.on('error', (error) => {
      console.error(`Failed to start Playwright: ${error.message}`);
      resolveExit(1);
    });
  });
}

// Keeps one dev server up for several parallel test runs. Stops cleanly when
// the file named by VD_E2E_STOP_FILE appears or when the process receives
// SIGINT / SIGTERM; no process has to be terminated by force.
async function holdServer() {
  const stopFile = process.env.VD_E2E_STOP_FILE;
  if (!stopFile) {
    console.error('[run-e2e] --hold needs VD_E2E_STOP_FILE to know when to stop');
    process.exit(1);
  }
  if (await isListening()) {
    console.log(`[run-e2e] dev server already listening at http://${host}:${port}; nothing to hold`);
    return;
  }
  const server = await startServer();
  console.log(`[run-e2e] holding dev server at http://${host}:${port}; create ${stopFile} to stop`);
  let stopped = false;
  const stop = () => {
    stopped = true;
  };
  process.once('SIGINT', stop);
  process.once('SIGTERM', stop);
  while (!stopped && !existsSync(stopFile)) {
    await new Promise((wait) => setTimeout(wait, 2000));
  }
  await server.close();
  console.log('[run-e2e] dev server closed');
}

async function main() {
  const args = process.argv.slice(2);
  if (args.length === 1 && args[0] === '--hold') {
    await holdServer();
    return;
  }
  let server = null;

  if (await isListening()) {
    console.log(`[run-e2e] reusing dev server at http://${host}:${port}`);
  } else {
    try {
      server = await startServer();
      console.log(`[run-e2e] dev server started at http://${host}:${port}`);
    } catch (error) {
      // Another run may have won the race for the port; reuse its server.
      if (await waitUntilListening()) {
        console.log(`[run-e2e] reusing dev server started by another run at http://${host}:${port}`);
      } else {
        console.error(`[run-e2e] could not start the dev server: ${error.message}`);
        process.exit(1);
      }
    }
  }

  try {
    const exitCode = await runPlaywright(args);
    if (server) await server.close();
    process.exit(exitCode);
  } catch (error) {
    if (server) await server.close();
    throw error;
  }
}

main().catch((error) => {
  console.error(`[run-e2e] ${error.message}`);
  process.exit(1);
});

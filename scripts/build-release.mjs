// Builds the Windows installer that is published in a GitHub release.
//
// 1. rustc writes the path of every source file into the executable so that panic messages can
//    name it. Those paths start with the user directory of the machine that ran the build, so
//    this script tells rustc to replace that prefix before anything is compiled. The setting is
//    passed as an environment variable because putting it in a configuration file would mean
//    writing one particular machine's user directory into this repository.
// 2. Runs `tauri build`.
// 3. Reads the built files and fails when a string that belongs to the build machine or to the
//    reference material is still present. An installer is a compressed archive, so it is unpacked
//    with 7-Zip first and the files inside are read too. The unpacked copy is left in
//    `src-tauri/target/release/bundle/nsis-unpacked/`; `cargo clean` removes it.
//
// Usage: node scripts/build-release.mjs [any extra argument for `tauri build`]
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { createRequire } from 'node:module';
import { createHash } from 'node:crypto';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const bundleDir = path.join(root, 'src-tauri', 'target', 'release', 'bundle');
const installerDir = path.join(bundleDir, 'nsis');
const unpackedDir = path.join(bundleDir, 'nsis-unpacked');
const mainExe = path.join(root, 'src-tauri', 'target', 'release', 'voice-dictation.exe');
const frontendDir = path.join(root, 'dist');
const sevenZipCandidates = ['7z', 'C:\\Program Files\\7-Zip\\7z.exe'];

function remapFlags() {
  const home = os.homedir();
  const mappings = [[home, '/home']];
  for (const [name, target] of [
    ['CARGO_HOME', '/cargo-home'],
    ['RUSTUP_HOME', '/rustup-home'],
  ]) {
    const value = process.env[name];
    if (value && !value.toLowerCase().startsWith(home.toLowerCase())) {
      mappings.push([value, target]);
    }
  }
  return mappings.flatMap(([from, to]) => ['--remap-path-prefix', `${from}=${to}`]);
}

function encodedRustFlags() {
  const flags = [];
  if (process.env.CARGO_ENCODED_RUSTFLAGS) {
    flags.push(...process.env.CARGO_ENCODED_RUSTFLAGS.split('\x1f').filter(Boolean));
  } else if (process.env.RUSTFLAGS) {
    flags.push(...process.env.RUSTFLAGS.split(/\s+/).filter(Boolean));
  }
  flags.push(...remapFlags());
  return flags.join('\x1f');
}

function filesUnder(dir) {
  if (!existsSync(dir)) {
    return [];
  }
  return readdirSync(dir).flatMap((name) => {
    const full = path.join(dir, name);
    return statSync(full).isDirectory() ? filesUnder(full) : [full];
  });
}

function needles() {
  const home = os.homedir();
  const username = os.userInfo().username;
  const fixed = [
    'AppData',
    'livekit-demo',
    'dotcasr',
    'asrgguf',
    'TYPLESS',
    'youdao',
    'bageshuo',
    '网易叭哥说',
    '有道',
  ];
  const personal = [home, home.replaceAll('\\', '/'), home.replaceAll('\\', '\\\\')];
  if (username.length >= 3) {
    personal.push(username);
  }
  return [...new Set([...personal, ...fixed])];
}

function unpack(installer) {
  const sevenZip = sevenZipCandidates.find((candidate) => spawnSync(candidate, ['-h']).status === 0);
  if (!sevenZip) {
    console.warn('7-Zip was not found: the installer was read as one file, its contents were not unpacked.');
    return [];
  }
  const digest = createHash('sha256').update(readFileSync(installer)).digest('hex').slice(0, 12);
  const outDir = path.join(unpackedDir, `${path.basename(installer, '.exe')}-${digest}`);
  const result = spawnSync(sevenZip, ['x', '-y', `-o${outDir}`, installer], { stdio: 'ignore' });
  if (result.status !== 0) {
    console.warn(`could not unpack ${path.basename(installer)}`);
    return [];
  }
  return filesUnder(outDir);
}

function scan() {
  const installers = filesUnder(installerDir).filter((name) => name.endsWith('.exe'));
  const files = [
    ...filesUnder(installerDir),
    ...filesUnder(frontendDir),
    mainExe,
    ...installers.flatMap((installer) => unpack(installer)),
  ].filter((file) => existsSync(file) && !file.endsWith('.pdb') && !file.endsWith('.map'));
  const wanted = needles();
  const found = [];
  for (const file of files) {
    const data = readFileSync(file);
    for (const needle of wanted) {
      const count =
        countOccurrences(data, Buffer.from(needle, 'utf8')) +
        countOccurrences(data, Buffer.from(needle, 'utf16le'));
      if (count > 0) {
        found.push(`${path.relative(root, file)}: "${needle}" x${count}`);
      }
    }
  }
  return { files: files.length, found };
}

function countOccurrences(data, needle) {
  if (needle.length === 0) {
    return 0;
  }
  let count = 0;
  let start = 0;
  for (;;) {
    const index = data.indexOf(needle, start);
    if (index < 0) {
      return count;
    }
    count += 1;
    start = index + 1;
  }
}

function main() {
  const env = { ...process.env, CARGO_ENCODED_RUSTFLAGS: encodedRustFlags() };
  const require = createRequire(import.meta.url);
  const cli = path.join(path.dirname(require.resolve('@tauri-apps/cli/package.json')), 'tauri.js');
  if (!existsSync(cli)) {
    console.error('The Tauri command line tool is not installed. Run `pnpm install` first.');
    process.exit(2);
  }
  console.log(`rustflags: ${env.CARGO_ENCODED_RUSTFLAGS.replaceAll('\x1f', ' ')}`);
  const built = spawnSync(process.execPath, [cli, 'build', ...process.argv.slice(2)], {
    cwd: root,
    stdio: 'inherit',
    env,
  });
  if (built.status !== 0) {
    process.exit(built.status ?? 1);
  }
  const { files, found } = scan();
  console.log(`checked ${files} built file(s) for strings that must stay on the build machine`);
  if (found.length > 0) {
    console.error('The build finished, but it must not be published. Found:');
    for (const line of found) {
      console.error(`  ${line}`);
    }
    process.exit(3);
  }
  for (const file of filesUnder(installerDir).filter((name) => name.endsWith('.exe'))) {
    const digest = createHash('sha256').update(readFileSync(file)).digest('hex');
    console.log(`${path.basename(file)}  ${statSync(file).size} bytes`);
    console.log(`sha256 ${digest}`);
  }
}

main();

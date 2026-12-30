#!/usr/bin/env node
// Starts the program for this machine. The package has it for every system, packed; the first start unpacks one.
'use strict';
const { spawn } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const zlib = require('zlib');

const { version } = require('../package.json');
const windows = process.platform === 'win32';
const name = windows ? 'ffmpeg-skill.exe' : 'ffmpeg-skill';
// Windows on ARM runs the x64 program
const kind = `${process.platform}-${process.arch}`.replace('win32-arm64', 'win32-x64');

function fail(what, hint) {
  console.error(`error: ${what}\nhint: ${hint}`);
  process.exit(1);
}

/** The unpacked program: beside this package, or in the user's cache where that cannot be written to. */
function program() {
  const cache = process.env.XDG_CACHE_HOME || (windows ? process.env.LOCALAPPDATA : '') || path.join(os.homedir(), '.cache');
  const places = [path.join(__dirname, '..', 'programs', version), path.join(cache, 'ffmpeg-skill', 'npm', version)].map((d) => path.join(d, kind, name));
  const there = () => places.find((p) => fs.existsSync(p));
  if (there()) return there();
  const packed = path.join(__dirname, '..', 'programs', `${kind}.br`);
  if (!fs.existsSync(packed)) fail(`there is no ffmpeg-skill for ${kind}`, 'it can be built from source: https://github.com/kajisho5/ffmpeg-skill');
  const bytes = zlib.brotliDecompressSync(fs.readFileSync(packed));
  let why;
  for (const to of places) {
    const own = `${to}.${process.pid}`;
    try {
      fs.mkdirSync(path.dirname(to), { recursive: true });
      fs.writeFileSync(own, bytes, { mode: 0o755 });
      fs.renameSync(own, to); // whole or not at all, also when two start at once
      return to;
    } catch (e) {
      why = e;
      try { fs.unlinkSync(own); } catch { /* it was never written */ }
      if (fs.existsSync(to)) return to; // the other one was first
    }
  }
  return fail(`the program could not be unpacked: ${why.message}`, 'XDG_CACHE_HOME names a folder that can be written to');
}

let args = process.argv.slice(2);
// `npx ffmpeg-skill` alone set the skill up in 4.x, and its installer had options without a command
const INSTALLER = ['--claude', '--cursor', '--codex', '--gemini', '--copilot', '--opencode', '--muse', '--all', '--dir', '--project', '--uninstall'];
if (args.length ? INSTALLER.includes(args[0]) : process.env.npm_command === 'exec') args = ['setup', ...args];

const child = spawn(program(), args, { stdio: 'inherit' });
child.on('error', (e) => fail(`the program did not start: ${e.message}`, 'ffmpeg-skill doctor, or https://github.com/kajisho5/ffmpeg-skill/issues'));
// a terminal's Ctrl+C reaches both; what is sent to this process alone is passed on
const passed = ['SIGTERM', 'SIGHUP', 'SIGINT'];
for (const s of passed) process.on(s, () => child.kill(s));
child.on('exit', (code, signal) => {
  if (!signal) process.exit(code);
  for (const s of passed) process.removeAllListeners(s);
  process.kill(process.pid, signal);
});

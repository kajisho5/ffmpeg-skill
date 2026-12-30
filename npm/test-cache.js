// Launch the actual wrapper twice against shared directories. The packed files
// contain names only. Inspect what would run without executing a foreign binary.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const os = require('node:os');
const zlib = require('node:zlib');
const launcher = fs.readFileSync(path.join(__dirname, 'ffmpeg-skill.js'), 'utf8');
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'launcher-'));
const version = '1.2.3';
function check(order, fallback) {
  const home = fs.mkdtempSync(path.join(root, 'shared-'));
  const programs = path.join(home, 'programs');
  const cache = path.join(home, 'cache');
  fs.mkdirSync(programs);
  for (const kind of ['linux-x64', 'linux-arm64', 'darwin-arm64', 'win32-x64']) {
    fs.writeFileSync(path.join(programs, kind + '.br'), zlib.brotliCompressSync(Buffer.from(kind)));
  }
  const base = fallback ? path.join(cache, 'ffmpeg-skill', 'npm') : programs;
  fs.mkdirSync(path.join(base, version), {recursive: true});
  for (const name of ['ffmpeg-skill', 'ffmpeg-skill.exe']) {
    fs.writeFileSync(path.join(base, version, name), 'legacy');
  }
  const mocked = Object.create(fs);
  mocked.mkdirSync = (dir, opts) => {
    if (fallback && dir.startsWith(programs + path.sep)) throw Error('read-only package');
    return fs.mkdirSync(dir, opts);
  };
  for (const kind of order) {
    const [platform, arch] = kind.split('-');
    let selected;
    const spawn = (file) => { selected = file; return {on() {}}; };
    vm.runInNewContext(launcher, {
      __dirname: path.join(home, 'bin'), console,
      process: { platform, arch, env: { XDG_CACHE_HOME: cache }, argv: [], pid: process.pid, on() {} },
      require: (key) => {
        if (key === '../package.json') return {version};
        if (key === 'child_process') return {spawn};
        if (key === 'fs') return mocked;
        return require(key);
      },
    });
    const expected = kind === 'win32-arm64' ? 'win32-x64' : kind;
    assert.equal(fs.readFileSync(selected, 'utf8'), expected);
    assert.equal(path.dirname(selected), path.join(base, version, expected));
  }
}
try {
  for (const fallback of [false, true]) {
    check(['linux-arm64', 'linux-x64', 'linux-arm64', 'darwin-arm64'], fallback);
    check(['linux-x64', 'linux-arm64', 'linux-x64', 'win32-arm64', 'win32-x64'], fallback);
  }
  console.log('ok    npm caches separate platforms and architectures');
} finally {
  fs.rmSync(root, {recursive: true, force: true});
}

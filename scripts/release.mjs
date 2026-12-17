// Usage: npm run release 0.2.0
// Bumps the version everywhere, commits, and tags. Then push to publish:
//   git push && git push origin v0.2.0
import { readFileSync, writeFileSync } from 'node:fs';
import { execSync } from 'node:child_process';

const version = process.argv[2]?.replace(/^v/, '');
if (!/^\d+\.\d+\.\d+$/.test(version || '')) {
  console.error('Usage: npm run release <version>   e.g. npm run release 0.2.0');
  process.exit(1);
}
const sh = (cmd) => execSync(cmd, { encoding: 'utf8' }).trim();
if (sh('git status --porcelain')) {
  console.error('Commit or stash your changes first: the release commit should contain only the version bump.');
  process.exit(1);
}
if (sh('git tag --list').split('\n').includes(`v${version}`)) {
  console.error(`Tag v${version} already exists.`);
  process.exit(1);
}

const edit = (file, fn) => writeFileSync(file, fn(readFileSync(file, 'utf8')));
edit('package.json', (s) => s.replace(/"version": "[^"]+"/, `"version": "${version}"`));
edit('src-tauri/tauri.conf.json', (s) => s.replace(/"version": "[^"]+"/, `"version": "${version}"`));
edit('src-tauri/Cargo.toml', (s) => s.replace(/(\[package\][^[]*?\nversion = )"[^"]+"/, `$1"${version}"`));
edit('src-tauri/Cargo.lock', (s) => s.replace(/(name = "resto-launcher"\nversion = )"[^"]+"/, `$1"${version}"`));
edit('package-lock.json', (s) => s.replace(/("name": "resto-launcher",\s*"version": )"[^"]+"/g, `$1"${version}"`));

sh('git add package.json package-lock.json src-tauri/tauri.conf.json src-tauri/Cargo.toml src-tauri/Cargo.lock');
sh(`git commit -m "Release v${version}"`);
sh(`git tag v${version}`);
console.log(`Tagged v${version}. To publish it to everyone:\n\n  git push && git push origin v${version}\n`);

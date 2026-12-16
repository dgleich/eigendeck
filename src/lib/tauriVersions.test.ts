// The Tauri CLI refuses to build when an npm package and its Rust crate are on
// different major.minor releases (#235). npm and cargo lock files move separately,
// so check the pairs here, where a mismatch fails the tests instead of the release.
import { describe, it, expect } from 'vitest';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const root = resolve(__dirname, '../..');
const npmLock = JSON.parse(readFileSync(resolve(root, 'package-lock.json'), 'utf8')) as {
  packages: Record<string, { version?: string }>;
};
const cargoLock = readFileSync(resolve(root, 'src-tauri/Cargo.lock'), 'utf8');

const npmVersion = (name: string) => npmLock.packages[`node_modules/${name}`]?.version;
const crateVersion = (name: string) =>
  new RegExp(`\\[\\[package\\]\\]\\nname = "${name}"\\nversion = "([^"]+)"`).exec(cargoLock)?.[1];
const minor = (v: string | undefined) => v?.split('.').slice(0, 2).join('.');

const PAIRS: [npm: string, crate: string][] = [
  ['@tauri-apps/api', 'tauri'],
  ['@tauri-apps/plugin-dialog', 'tauri-plugin-dialog'],
  ['@tauri-apps/plugin-fs', 'tauri-plugin-fs'],
  ['@tauri-apps/plugin-opener', 'tauri-plugin-opener'],
];

describe('Tauri npm packages and Rust crates', () => {
  it.each(PAIRS)('%s and the %s crate are on the same major.minor release', (npm, crate) => {
    const js = npmVersion(npm), rs = crateVersion(crate);
    expect(js, `${npm} in package-lock.json`).toBeTruthy();
    expect(rs, `${crate} in Cargo.lock`).toBeTruthy();
    expect(minor(rs)).toBe(minor(js));
  });
});

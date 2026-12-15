// A window's startup runs once (#232). React StrictMode runs effects twice in
// development, and the boot effect takes one-shot state from Rust (the launch
// file), so a second run must not start over: it waits for the first run instead.

let boot: Promise<void> | null = null;

export function bootWindowOnce(start: () => Promise<void>): Promise<void> {
  if (!boot) boot = start();
  return boot;
}

export function resetWindowBootForTests(): void {
  boot = null;
}

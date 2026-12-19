// A held Enter must never count as a second confirmation.
export async function runConfirmedAction(
  key: string,
  armed: string | null,
  repeat: boolean,
  setArmed: (key: string | null) => void,
  run: () => Promise<void>,
) {
  if (repeat) return;
  if (armed !== key) {
    setArmed(key);
    return;
  }
  setArmed(null);
  await run();
}

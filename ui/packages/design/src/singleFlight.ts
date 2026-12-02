/**
 * @file Lets an action that takes a while be asked for again only once it is over, as a button
 * that starts the engine again is clicked twice.
 */

/**
 * Returns `run` as an action that does nothing while an earlier call of it is still running. The
 * promise it gives is settled when the call is over; a call that did nothing settles at once. A
 * run that rejects is told to `failed`, and the next call after it runs again.
 */
export function singleFlight(
  run: () => Promise<void>,
  failed: (error: unknown) => void,
): () => Promise<void> {
  let running = false;
  return async () => {
    if (running) return;
    running = true;
    try {
      await run();
    } catch (error) {
      failed(error);
    } finally {
      running = false;
    }
  };
}

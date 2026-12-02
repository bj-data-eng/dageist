/**
 * @file Lets an action that takes a while be asked for again only once it is over, as a button
 * that starts the engine again is clicked twice.
 */

/**
 * Returns `run` as an action that does nothing while an earlier call of it is still running.
 * The next call after it settles, whether it resolved or rejected, runs again.
 */
export function singleFlight(run: () => Promise<void>): () => void {
  let running = false;
  return () => {
    if (running) return;
    running = true;
    void (async () => {
      try {
        await run();
      } finally {
        running = false;
      }
    })();
  };
}

/**
 * @file A failure of the host, as a line of a window: what happened, the host's words for it, and a
 * Retry where the engine can be started again. What it says and whether it offers a retry were
 * decided by the failure's `kind`, in `failureOf`.
 */

import type { FailureView } from './model/failure';

/** What the line needs. */
export interface FailureNoticeProps {
  readonly failure: FailureView;
  /** Starts the engine again; asked for only where the failure offers it. */
  readonly onRetry: () => void;
  readonly className: string;
}

/** Draws `failure` as a line of the window. */
export function FailureNotice({
  failure,
  onRetry,
  className,
}: FailureNoticeProps): React.JSX.Element {
  return (
    <p className={className}>
      {failure.summary}
      {failure.detail !== null && <span className="text-muted"> {failure.detail}</span>}
      {failure.retry && (
        <>
          {' '}
          <button type="button" className="cursor-pointer underline" onClick={onRetry}>
            Retry
          </button>
        </>
      )}
    </p>
  );
}

import { useEffect, useState } from 'react';

const RETRY_MS = 2000;

export interface ImageFailure {
  src: string;
  count: number;
  /** Whether the placeholder shows: while waiting to retry, and for good after the second failure. */
  isHidden: boolean;
}

/** Records a load error for `src`, starting a retry wait on the first failure. */
export function afterImageError(current: ImageFailure | undefined, src: string): ImageFailure {
  const count = current?.src === src ? current.count : 0;
  return { src, count: count + 1, isHidden: true };
}

/** Ends the first retry wait for `src` so the image mounts once more; ignores stale timers. */
export function afterRetryDelay(
  current: ImageFailure | undefined,
  src: string,
): ImageFailure | undefined {
  return current?.src === src && current.count === 1
    ? { src, count: 1, isHidden: false }
    : current;
}

/** Whether `src` should schedule its single automatic retry timer. */
export function shouldRetryImage(failure: ImageFailure | undefined, src: string): boolean {
  return src !== '' && failure?.src === src && failure.count === 1 && failure.isHidden;
}

/** Whether `src` should render an `<img>` instead of the placeholder frame. */
export function shouldShowImage(failure: ImageFailure | undefined, src: string): boolean {
  return src !== '' && !(failure?.src === src && failure.isHidden);
}

/**
 * Tracks a failed image URL so thumbnail and hero frames swap cleanly to a placeholder.
 * Retries once after a brief delay so a transient `503 busy` during first-time thumbnail
 * generation recovers automatically without looping on permanently missing files.
 */
export function useImageFallback(src: string) {
  const [failure, setFailure] = useState<ImageFailure>();
  const shouldRetry = shouldRetryImage(failure, src);

  useEffect(() => {
    if (!shouldRetry) {
      return;
    }
    const timer = setTimeout(() => setFailure((prev) => afterRetryDelay(prev, src)), RETRY_MS);
    return () => clearTimeout(timer);
  }, [shouldRetry, src]);

  return {
    showImage: shouldShowImage(failure, src),
    onError: () => setFailure((prev) => afterImageError(prev, src)),
  };
}

import { describe, expect, test } from 'vitest';
import {
  afterImageError,
  afterRetryDelay,
  shouldRetryImage,
  shouldShowImage,
} from './use-image-fallback';

describe('use-image-fallback transitions', () => {
  const firstSrc = '/api/v1/attachments/1/thumbnail?size=sm';
  const secondSrc = '/api/v1/attachments/2/thumbnail?size=sm';

  test('empty src never shows an image or schedules a retry', () => {
    expect(shouldShowImage(undefined, '')).toBe(false);
    expect(shouldRetryImage(undefined, '')).toBe(false);
    const failed = afterImageError(undefined, '');
    expect(shouldShowImage(failed, '')).toBe(false);
    expect(shouldRetryImage(failed, '')).toBe(false);
  });

  test('retries once after the first failure and stops after the second failure', () => {
    expect(shouldShowImage(undefined, firstSrc)).toBe(true);
    expect(shouldRetryImage(undefined, firstSrc)).toBe(false);

    // First error: hide image and schedule a single retry.
    const firstFailure = afterImageError(undefined, firstSrc);
    expect(firstFailure).toEqual({ src: firstSrc, count: 1, isHidden: true });
    expect(shouldShowImage(firstFailure, firstSrc)).toBe(false);
    expect(shouldRetryImage(firstFailure, firstSrc)).toBe(true);

    // Retry timer fires: show image again without scheduling another timer.
    const retrying = afterRetryDelay(firstFailure, firstSrc);
    expect(retrying).toEqual({ src: firstSrc, count: 1, isHidden: false });
    expect(shouldShowImage(retrying, firstSrc)).toBe(true);
    expect(shouldRetryImage(retrying, firstSrc)).toBe(false);

    // Second error: keep placeholder permanently and do not retry again.
    const secondFailure = afterImageError(retrying, firstSrc);
    expect(secondFailure).toEqual({ src: firstSrc, count: 2, isHidden: true });
    expect(shouldShowImage(secondFailure, firstSrc)).toBe(false);
    expect(shouldRetryImage(secondFailure, firstSrc)).toBe(false);
    expect(afterRetryDelay(secondFailure, firstSrc)).toEqual(secondFailure);
  });

  test('switching to a new src resets failure state and ignores stale retry timers', () => {
    const failedFirst = afterImageError(afterImageError(undefined, firstSrc), firstSrc);
    expect(shouldShowImage(failedFirst, firstSrc)).toBe(false);

    // New src renders immediately even when previous src exhausted its retry.
    expect(shouldShowImage(failedFirst, secondSrc)).toBe(true);
    expect(shouldRetryImage(failedFirst, secondSrc)).toBe(false);

    // First failure on the new src starts fresh at count 1 and schedules a retry.
    const failedSecond = afterImageError(failedFirst, secondSrc);
    expect(failedSecond).toEqual({ src: secondSrc, count: 1, isHidden: true });
    expect(shouldRetryImage(failedSecond, secondSrc)).toBe(true);

    // A stale timer callback for the old src does not alter the new src state.
    expect(afterRetryDelay(failedSecond, firstSrc)).toEqual(failedSecond);
  });
});

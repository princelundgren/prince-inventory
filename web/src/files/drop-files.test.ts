import { describe, expect, test } from 'vitest';
import {
  carriesFiles,
  dragVerdict,
  hasLeftWindow,
  isSameBox,
  visibleBox,
  type DragState,
} from './drop-files';

const filesOverArea: DragState = {
  hasFiles: true,
  isFromPage: false,
  isInArea: true,
  isDialogOpen: false,
  isUploading: false,
};

describe('carriesFiles', () => {
  test('tells files from dragged text and links', () => {
    expect(carriesFiles({ types: ['Files'] })).toBe(true);
    expect(carriesFiles({ types: ['text/plain', 'text/uri-list'] })).toBe(false);
    expect(carriesFiles(null)).toBe(false);
  });
});

describe('dragVerdict', () => {
  test('takes files from outside over the area', () => {
    expect(dragVerdict(filesOverArea)).toBe('take');
  });

  test.each([
    ['without files', { hasFiles: false }],
    ['of an image of the page', { isFromPage: true }],
    ['outside the area', { isInArea: false }],
    ['while a dialog is open', { isDialogOpen: true }],
  ])('leaves a drag %s to the browser', (_, change) => {
    expect(dragVerdict({ ...filesOverArea, ...change })).toBe('ignore');
  });

  test('refuses files while an upload runs', () => {
    expect(dragVerdict({ ...filesOverArea, isUploading: true })).toBe('refuse');
  });
});

describe('hasLeftWindow', () => {
  test('is false for a move to another element of the page', () => {
    expect(hasLeftWindow(new EventTarget())).toBe(false);
    expect(hasLeftWindow(null)).toBe(true);
  });
});

describe('visibleBox', () => {
  test('clips a scrolled area to the screen below the top bar', () => {
    const area = { top: -200, left: 260, width: 900, height: 2000 };

    expect(visibleBox(area, 800, 48)).toEqual({ top: 48, left: 260, width: 900, height: 752 });
  });

  test('keeps the start of an area that begins below the top bar', () => {
    const area = { top: 88, left: 0, width: 400, height: 500 };

    expect(visibleBox(area, 800, 48)).toEqual(area);
  });

  test('has no height for an area scrolled off the screen', () => {
    const area = { top: -900, left: 0, width: 400, height: 500 };

    expect(visibleBox(area, 800, 48).height).toBe(0);
  });

  test('never starts above the screen, even below a top bar scrolled off it', () => {
    const area = { top: -200, left: 0, width: 400, height: 500 };

    expect(visibleBox(area, 800, -112)).toEqual({ top: 0, left: 0, width: 400, height: 300 });
  });
});

describe('isSameBox', () => {
  const box = { top: 1, left: 2, width: 3, height: 4 };

  test('holds for equal boxes', () => {
    expect(isSameBox({ ...box }, box)).toBe(true);
  });

  test.each(['top', 'left', 'width', 'height'] as const)('tells a box with another %s', (side) => {
    expect(isSameBox({ ...box, [side]: 9 }, box)).toBe(false);
  });

  test('is false while none is shown', () => {
    expect(isSameBox(null, box)).toBe(false);
  });
});

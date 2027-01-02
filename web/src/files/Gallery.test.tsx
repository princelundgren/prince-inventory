import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vitest';
import type { Attachment } from '../api/generated/model';
import { Gallery } from './Gallery';

function file(id: number, filename: string, mime_type: string): Attachment {
  return {
    id,
    filename,
    mime_type,
    entity_type: 'item',
    entity_id: 1,
    sha256: '0'.repeat(64),
    size_bytes: 1200,
    created_at: '2026-01-01T00:00:00Z',
  };
}

function render(files: Attachment[], imageIds?: number[], drawingUrl?: string): string {
  return renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <Gallery
        entityType="item"
        id={1}
        name="Drill"
        files={files}
        imageIds={imageIds}
        drawing={drawingUrl === undefined ? undefined : { url: drawingUrl, isPending: false }}
      />
    </QueryClientProvider>,
  );
}

const manual = file(1, 'manual.pdf', 'application/pdf');
const front = file(2, 'front.png', 'image/png');
const notes = file(3, 'notes.txt', 'text/plain');

const choices = (html: string) =>
  [...html.matchAll(/aria-label="([^"]+, \d+ of \d+)"/g)].map((match) => match[1]);

test('offers every file, the pictures first, and previews the first picture', () => {
  const html = render([manual, notes, front], [2]);

  expect(choices(html)).toEqual(['front.png, 1 of 3', 'manual.pdf, 2 of 3', 'notes.txt, 3 of 3']);
  expect(html).toContain('/attachments/2/thumbnail?size=lg');
  expect(html).toContain('All files (3)');
  expect(html).toContain('aria-label="Add files"');
});

const link = (html: string, label: string) =>
  html.match(/<a [^>]*>/g)?.find((tag) => tag.includes(`aria-label="${label}"`)) ?? '';

test('opens an image or a PDF in a new tab and downloads it', () => {
  const html = render([manual]);

  expect(link(html, 'Open manual.pdf')).toContain('target="_blank"');
  expect(link(html, 'Open manual.pdf')).toContain('href="/api/v1/attachments/1/content"');
  expect(link(html, 'Download manual.pdf')).toContain('download="manual.pdf"');
  expect(link(render([front]), 'Open front.png')).toContain('target="_blank"');
});

/** The opening tag of the button with this name, which is its `aria-label`, or else its text. */
const button = (html: string, label: string) =>
  [...html.matchAll(/(<button [^>]*>)(.*?)<\/button>/g)].find(
    ([, tag = '', content = '']) =>
      tag.includes(`aria-label="${label}"`) ||
      (!tag.includes('aria-label=') && content.replace(/<[^>]*>/g, '') === label),
  )?.[1] ?? '';

test('opens a text file in a new tab', () => {
  expect(link(render([notes]), 'Open notes.txt')).toContain('target="_blank"');
});

test('only downloads a file of another type, and shows its name and kind', () => {
  const html = render([file(4, 'notes.zip', 'application/zip')]);

  expect(link(html, 'Open notes.zip')).toBe('');
  expect(button(html, 'Open notes.zip')).toContain('aria-disabled="true"');
  expect(html).toMatch(/<a[^>]*download="notes.zip"/);
  expect(html).toContain('ZIP · 1.2 kB');
});

test('keeps the same frame without files, with the drawing and a hint', () => {
  const empty = render([], [], '/hammer.svg');

  expect(empty).toContain('src="/hammer.svg"');
  expect(empty).toContain('Drag files here or paste them.');
  expect(empty).not.toContain('>Built-in picture');
  expect(empty).toContain('aria-label="Add files"');
  expect(choices(empty)).toEqual(['Built-in picture, 1 of 1']);
  const bare = render([]);
  expect(bare).toContain('No files yet');
  expect(bare).toContain('Drag files here or paste them.');
  expect(bare).not.toContain('Built-in picture');
  expect(bare).toContain('aria-label="Add files"');
  expect(choices(bare)).toEqual([]);
  for (const label of ['Previous file', 'Next file', 'All files (0)', 'Open', 'Download', 'More']) {
    expect(button(empty, label)).toContain('aria-disabled="true"');
    expect(button(bare, label)).toContain('aria-disabled="true"');
  }

  expect(choices(render([manual], [], '/hammer.svg'))).toEqual([
    'Built-in picture, 1 of 2',
    'manual.pdf, 2 of 2',
  ]);
  expect(render([front], [2], '/hammer.svg')).not.toContain('/hammer.svg');
});

test('has arrows on the preview that work when there is another file to step to', () => {
  const next = button(render([front, manual], [2]), 'Next file');
  expect(next).toMatch(/^<button /);
  expect(next).not.toContain('aria-disabled');
  expect(button(render([front], [2]), 'Next file')).toContain('aria-disabled="true"');
});

test('opens the built-in drawing like a picture', () => {
  expect(render([], [], '/hammer.svg')).toContain('aria-label="View picture of Drill"');
});

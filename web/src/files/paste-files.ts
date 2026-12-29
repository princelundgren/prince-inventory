const GENERIC_CLIPBOARD_NAME = /^(?:image(?:\.[a-z0-9]+)?|blob)$/i;

const MIME_EXTENSIONS: Record<string, string> = {
  'image/png': 'png',
  'image/jpeg': 'jpg',
  'image/gif': 'gif',
  'image/webp': 'webp',
  'image/avif': 'avif',
  'image/svg+xml': 'svg',
  'image/bmp': 'bmp',
  'image/tiff': 'tiff',
  'image/heic': 'heic',
  'image/heif': 'heif',
  'application/pdf': 'pdf',
  'text/plain': 'txt',
  'text/csv': 'csv',
  'application/json': 'json',
};

interface MaybeEditableTarget {
  tagName?: string;
  type?: string;
  isContentEditable?: boolean;
  parentElement?: { isContentEditable?: boolean } | null;
}

/** Whether a paste event targets an editable control whose own paste behavior must stay intact. */
export function isEditableTarget(target: EventTarget | null): boolean {
  if (target === null || typeof target !== 'object') {
    return false;
  }
  const node = target as MaybeEditableTarget;
  const tag = node.tagName?.toUpperCase();
  if (tag === 'INPUT') {
    return node.type?.toLowerCase() !== 'file';
  }
  if (tag === 'TEXTAREA' || tag === 'SELECT') {
    return true;
  }
  return node.isContentEditable === true || node.parentElement?.isContentEditable === true;
}

export interface ClipboardItemLike {
  readonly kind: string;
  getAsFile(): File | null;
}

export interface ClipboardDataLike {
  readonly items?: ArrayLike<ClipboardItemLike>;
  readonly files?: ArrayLike<File>;
}

/**
 * Extracts files from clipboard data and replaces empty or generic clipboard names (such as
 * `image.png` or `blob`) with timestamped names so repeated pastes stay valid and distinct.
 */
export function pastedFiles(
  clipboardData: ClipboardDataLike | null | undefined,
  now: Date = new Date(),
): File[] {
  if (clipboardData == null) {
    return [];
  }
  const raw = extractRawFiles(clipboardData);
  if (raw.length === 0) {
    return [];
  }

  const used = new Set(
    raw
      .map((file) => file.name.trim())
      .filter((name) => !needsGeneratedName(name)),
  );
  const stamp = formatTimestamp(now);

  return raw.map((file) => normalizePastedFile(file, stamp, used));
}

export interface PasteEventLike {
  readonly target: EventTarget | null;
  readonly clipboardData: ClipboardDataLike | null;
  readonly defaultPrevented?: boolean;
  preventDefault(): void;
}

/**
 * Uploads pasted files unless the event was already handled, focus is in an editable control, the
 * clipboard holds no files, or an upload is already running. Calls `preventDefault()` only when
 * files are present.
 */
export function handleFilePaste(
  event: PasteEventLike,
  isPending: boolean,
  onFiles: (files: File[]) => void,
  now?: Date,
): void {
  if (event.defaultPrevented || isEditableTarget(event.target)) {
    return;
  }
  const files = pastedFiles(event.clipboardData, now);
  if (files.length === 0) {
    return;
  }
  event.preventDefault();
  if (!isPending) {
    onFiles(files);
  }
}

function extractRawFiles(clipboardData: ClipboardDataLike): File[] {
  const fromItems: File[] = [];
  if (clipboardData.items !== undefined) {
    for (let index = 0; index < clipboardData.items.length; index += 1) {
      const item = clipboardData.items[index];
      if (item.kind === 'file') {
        const file = item.getAsFile();
        if (file !== null) {
          fromItems.push(file);
        }
      }
    }
  }
  if (fromItems.length > 0) {
    return fromItems;
  }
  return clipboardData.files === undefined ? [] : Array.from(clipboardData.files);
}

function needsGeneratedName(trimmedName: string): boolean {
  return (
    trimmedName === '' ||
    trimmedName === '.' ||
    trimmedName === '..' ||
    GENERIC_CLIPBOARD_NAME.test(trimmedName)
  );
}

function normalizePastedFile(file: File, stamp: string, used: Set<string>): File {
  const trimmed = file.name.trim();
  if (!needsGeneratedName(trimmed)) {
    return file;
  }

  const essence = file.type.replace(/;.*/s, '').trim().toLowerCase();
  const isImage = essence.startsWith('image/') || /^image(?:\.|$)/i.test(trimmed);
  const stem = `${isImage ? 'pasted-image' : 'pasted-file'}-${stamp}`;
  const extension = extensionFor(essence, trimmed);
  const name = uniqueName(stem, extension, used);
  return new File([file], name, { type: file.type, lastModified: file.lastModified });
}

function extensionFor(essence: string, trimmedName: string): string {
  const known = MIME_EXTENSIONS[essence];
  if (known !== undefined) {
    return known;
  }
  const imageSubtype = /^image\/([a-z0-9]+)$/.exec(essence);
  if (imageSubtype !== null) {
    return imageSubtype[1];
  }
  const nameExtension = /^image\.([a-z0-9]+)$/i.exec(trimmedName);
  return nameExtension === null ? '' : nameExtension[1].toLowerCase();
}

function uniqueName(stem: string, extension: string, used: Set<string>): string {
  const suffix = extension === '' ? '' : `.${extension}`;
  let candidate = `${stem}${suffix}`;
  let counter = 2;
  while (used.has(candidate)) {
    candidate = `${stem}-${counter}${suffix}`;
    counter += 1;
  }
  used.add(candidate);
  return candidate;
}

function formatTimestamp(now: Date): string {
  const iso = now.toISOString();
  return `${iso.slice(0, 10)}-${iso.slice(11, 19).replaceAll(':', '')}`;
}

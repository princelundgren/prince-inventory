import { useEffect, useState, type RefObject } from 'react';
import {
  carriesFiles,
  dragVerdict,
  hasLeftWindow,
  isSameBox,
  visibleBox,
  type Box,
} from './drop-files';

/**
 * Takes files dropped anywhere in the main content that holds `anchor`, unless a dialog is open.
 * A drop that a control inside has handled never gets here, and a drag of something in the page
 * never reaches that control. Returns where to show that a drop is possible.
 */
export function usePageDrop(
  anchor: RefObject<HTMLElement | null>,
  isUploading: RefObject<boolean>,
  onFiles: (files: File[]) => void,
): Box | null {
  const [box, setBox] = useState<Box | null>(null);

  useEffect(() => {
    const area = anchor.current?.closest('[role="main"]');
    if (!area) {
      return;
    }
    let isFromPage = false;
    const listening = new AbortController();
    const capture = { capture: true, signal: listening.signal };

    const verdictOn = (event: DragEvent) =>
      dragVerdict({
        hasFiles: carriesFiles(event.dataTransfer),
        isFromPage,
        isInArea: area.contains(event.target as Node),
        isDialogOpen: document.querySelector('dialog[open]') !== null,
        isUploading: isUploading.current,
      });

    const onDragOver = (event: DragEvent) => {
      if (isFromPage && carriesFiles(event.dataTransfer)) {
        // Keeps a dropzone inside from taking an attachment's own image as a new file.
        event.stopPropagation();
        return;
      }
      const verdict = verdictOn(event);
      if (verdict === 'ignore') {
        setBox(null);
        return;
      }
      // Both `dragenter` and `dragover` must be cancelled for a drop to be allowed.
      event.preventDefault();
      if (event.dataTransfer) {
        event.dataTransfer.dropEffect = verdict === 'take' ? 'copy' : 'none';
      }
      if (verdict === 'refuse') {
        setBox(null);
        return;
      }
      // The top bar sticks over the content once the page is scrolled.
      const topBarBottom = document.querySelector('[role="banner"]')?.getBoundingClientRect().bottom ?? 0;
      const next = visibleBox(area.getBoundingClientRect(), window.innerHeight, topBarBottom);
      setBox((shown) => (isSameBox(shown, next) ? shown : next));
    };

    window.addEventListener('dragenter', onDragOver, capture);
    window.addEventListener('dragover', onDragOver, capture);
    // Not captured, so that a drag which a control inside has cancelled is known: it gets no
    // `dragend`.
    window.addEventListener(
      'dragstart',
      (event) => {
        if (event.defaultPrevented) {
          return;
        }
        isFromPage = true;
        // On the source itself, which gets it even after it has left the document.
        event.target?.addEventListener('dragend', () => (isFromPage = false), {
          once: true,
          signal: listening.signal,
        });
      },
      { signal: listening.signal },
    );
    window.addEventListener(
      'dragleave',
      (event) => {
        if (hasLeftWindow(event.relatedTarget)) {
          setBox(null);
        }
      },
      capture,
    );
    window.addEventListener('drop', () => setBox(null), capture);
    // Not captured, so that a dropzone inside takes its own drop first.
    window.addEventListener(
      'drop',
      (event) => {
        const verdict = verdictOn(event);
        if (event.defaultPrevented || verdict === 'ignore') {
          return;
        }
        // Also when refused, or the browser opens the file.
        event.preventDefault();
        if (verdict === 'take') {
          onFiles(Array.from(event.dataTransfer?.files ?? []));
        }
      },
      { signal: listening.signal },
    );

    return () => listening.abort();
  }, [anchor, isUploading, onFiles]);

  return box;
}

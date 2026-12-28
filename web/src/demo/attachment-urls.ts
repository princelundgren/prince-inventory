const urls = new Map<number, string>();

/** Registers the display/download URL for a demo attachment. */
export function setDemoAttachmentUrl(id: number, url: string): void {
  urls.set(id, url);
}

/** Removes a demo attachment URL, revoking it if it is an object URL. */
export function deleteDemoAttachmentUrl(id: number): void {
  const url = urls.get(id);
  if (url?.startsWith('blob:') && typeof URL.revokeObjectURL === 'function') {
    URL.revokeObjectURL(url);
  }
  urls.delete(id);
}

/** Clears all registered demo attachment URLs, revoking any object URLs. */
export function clearDemoAttachmentUrls(): void {
  for (const url of urls.values()) {
    if (url.startsWith('blob:') && typeof URL.revokeObjectURL === 'function') {
      URL.revokeObjectURL(url);
    }
  }
  urls.clear();
}

/** Returns the registered URL for a demo attachment. */
export function demoAttachmentUrl(id: number): string {
  return urls.get(id) ?? '';
}

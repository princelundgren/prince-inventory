// Separate files, never `data:` URLs: the server's Content-Security-Policy refuses those.
const files = import.meta.glob<string>('../../../pictures/drawings/*.svg', {
  eager: true,
  query: '?url&no-inline',
  import: 'default',
});

/** The address of each drawing the app was built with, by drawing id. */
export const DRAWING_URLS: ReadonlyMap<string, string> = new Map(
  Object.entries(files).map(([path, url]) => [path.slice(path.lastIndexOf('/') + 1, -4), url]),
);

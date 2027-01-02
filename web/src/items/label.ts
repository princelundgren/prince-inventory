import { encode } from 'uqr';
import { listAddress, type ItemFilter } from './item-filter';

/** The address of the labels for every item of the list, whichever page of it is shown. */
export function labelsAddress(filter: ItemFilter): string {
  return `/labels${listAddress({ ...filter, offset: undefined }).slice(1)}`;
}

/** The base address of the app shown on the labels page. */
export function labelOrigin(origin: string, baseUrl = import.meta.env.BASE_URL): string {
  if (baseUrl === '/' || baseUrl === '') {
    return origin;
  }
  const normalized = baseUrl.startsWith('/') ? baseUrl : `/${baseUrl}`;
  return `${origin}${normalized.endsWith('/') ? normalized : `${normalized}/`}`;
}

/** The address a label holds, which opens the item with that code. */
export function labelUrl(
  base: string,
  code: string,
  hashRouting = import.meta.env.VITE_DEMO === '1',
): string {
  const root = base.replace(/\/+$/, '');
  // A demo's address is a fragment of its page, whose path keeps its slash.
  return hashRouting ? `${root}/#/l/${code}` : `${root}/l/${code}`;
}

/** Whether only this computer can open the host, as `location.hostname` gives it. */
export function isThisComputerOnly(hostname: string): boolean {
  return /^((.*\.)?localhost|127(\.\d+){3}|0\.0\.0\.0|\[::1?\])$/.test(hostname);
}

/** An SVG path of the dark modules of a QR code, in a square of `size` with its quiet zone. */
export function qrPath(text: string): { size: number; path: string } {
  const { size, data } = encode(text, { ecc: 'M', border: 4 });
  const path = data.flatMap((row, y) =>
    row.map((isDark, x) => (isDark ? `M${x} ${y}h1v1h-1z` : '')),
  );
  return { size, path: path.join('') };
}

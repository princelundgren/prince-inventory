import { encode } from 'uqr';

/** The address a label holds, which opens the item. */
export function labelUrl(origin: string, id: number): string {
  return `${origin}/items/${id}`;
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

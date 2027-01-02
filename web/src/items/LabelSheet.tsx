import { memo } from 'react';
import type { Item } from '../api/generated/model';
import { labelUrl, qrPath } from './label';

// Labels have physical sizes and print rules, for which Astryx has no tokens. The element is not
// hoisted, so the `@page` rule is gone again when the labels are left.
const STYLES = `
@page { size: A4; margin: 10mm; }
.labels {
  /* Six labels of 30mm to a row. Firefox rounds lengths, so they need a little more than 180mm. */
  width: 181mm;
  max-width: calc(100% - 2 * var(--spacing-6));
  margin: 0 var(--spacing-6) var(--spacing-6);
  padding: 0;
  list-style: none;
  line-height: 0;
  /* Each row is a line of text, of which a page would otherwise not take the next to last. */
  orphans: 1;
  widows: 1;
}
.label {
  display: inline-block;
  box-sizing: border-box;
  width: 30mm;
  height: 30mm;
  vertical-align: top;
  break-inside: avoid;
  border: 0.2mm dashed #000;
  background: #fff;
}
.label svg { display: block; width: 24mm; height: 24mm; margin: 2.8mm; }
@media print {
  .labels-screen { display: none !important; }
  .labels { max-width: none; margin: 0; }
}
`;

/**
 * The labels of the items, to print and cut out, each holding its address under `base`. Also sets
 * how the page they are on prints.
 */
export function LabelSheet({ items, base }: { items: Item[]; base: string }) {
  return (
    <>
      <style>{STYLES}</style>
      <ul className="labels" aria-label="Labels">
        {items.map((item) => (
          <Label key={item.id} item={item} base={base} />
        ))}
      </ul>
    </>
  );
}

const Label = memo(function Label({ item, base }: { item: Item; base: string }) {
  const { size, path } = qrPath(labelUrl(base, item.code));
  return (
    // Only the code prints, so the item it belongs to is said on hover and to screen readers.
    <li className="label" title={`${item.name} #${item.id}`}>
      <svg
        viewBox={`0 0 ${size} ${size}`}
        role="img"
        aria-label={`QR code for ${item.name} #${item.id}`}
      >
        <path d={path} fill="#000" />
      </svg>
    </li>
  );
});

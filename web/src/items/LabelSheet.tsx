import { memo } from 'react';
import type { Item } from '../api/generated/model';
import { labelUrl, qrPath } from './label';

// Labels have physical sizes and print rules, for which Astryx has no tokens. The element is not
// hoisted, so the `@page` rule is gone again when the labels are left.
const STYLES = `
@page { size: A4; margin: 10mm; }
.labels {
  /* Firefox rounds lengths, so three labels of 63mm need a little more than 189mm. */
  width: 190mm;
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
  width: 63mm;
  height: 30mm;
  vertical-align: top;
  break-inside: avoid;
  border: 0.2mm dashed #000;
  background: #fff;
  color: #000;
  line-height: 1.25;
}
.label-content { display: flex; align-items: center; gap: 1mm; height: 100%; padding: 0 2mm; }
.label-content svg { flex: none; width: 24mm; height: 24mm; }
.label-text { min-width: 0; font-size: 10pt; overflow-wrap: anywhere; }
.label-name {
  display: -webkit-box;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
  overflow: hidden;
}
@media print {
  .labels-screen { display: none !important; }
  .labels { max-width: none; margin: 0; }
}
`;

/** The labels of the items, to print and cut out. Also sets how the page they are on prints. */
export function LabelSheet({ items }: { items: Item[] }) {
  return (
    <>
      <style>{STYLES}</style>
      <ul className="labels" aria-label="Labels">
        {items.map((item) => (
          <Label key={item.id} item={item} />
        ))}
      </ul>
    </>
  );
}

const Label = memo(function Label({ item }: { item: Item }) {
  const { size, path } = qrPath(labelUrl(window.location.origin, item.id));
  return (
    <li className="label">
      <div className="label-content">
        <svg viewBox={`0 0 ${size} ${size}`} aria-hidden="true">
          <path d={path} fill="#000" />
        </svg>
        <div className="label-text">
          <div className="label-name" dir="auto">
            {item.name}
          </div>
          <div>#{item.id}</div>
        </div>
      </div>
    </li>
  );
});

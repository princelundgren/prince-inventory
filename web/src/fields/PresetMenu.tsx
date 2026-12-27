import { DropdownMenu } from '@astryxdesign/core/DropdownMenu';
import { useToast } from '@astryxdesign/core/Toast';
import { applyFieldPreset } from '../api/generated/client';
import type { FieldPreset } from '../api/generated/model';
import { useWrite } from '../api/use-write';

const PRESETS: { preset: FieldPreset; label: string; description: string }[] = [
  { preset: 'purchases', label: 'Purchases', description: 'Date, price, vendor, order, warranty' },
  { preset: 'product', label: 'Product', description: 'Maker, model, serial number, manual' },
  { preset: 'hardware', label: 'Hardware', description: 'Architecture, memory, connectivity' },
  { preset: 'consumables', label: 'Consumables', description: 'Expiry date, pack size, minimum' },
];

/** Adds a ready-made set of item fields. */
export function PresetMenu() {
  const showToast = useToast();
  const apply = useWrite(
    (preset: FieldPreset) => applyFieldPreset({ preset }),
    (added) => {
      showToast({ body: `Added ${added.map(({ name }) => name).join(', ')}` });
    },
  );
  return (
    <DropdownMenu
      button={{ label: 'Add starter fields', isLoading: apply.isPending }}
      items={PRESETS.map(({ preset, label, description }) => ({
        label,
        description,
        onClick: () => apply.mutate(preset),
      }))}
    />
  );
}

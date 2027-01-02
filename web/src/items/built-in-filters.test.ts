import { describe, expect, test } from 'vitest';
import { builtInSummary } from './built-in-filters';

const locations = [
  { id: 1, name: 'Garage', containers: '', path: 'Garage' },
  { id: 2, name: 'Shelf', containers: 'Garage', path: 'Garage / Shelf' },
];

describe('builtInSummary', () => {
  test.each([
    ['name', {}, 'Name'],
    ['name', { name: 'drill' }, 'Name: drill'],
    ['location', { location: 2 }, 'Location: Shelf'],
    ['location', { location: 9 }, 'Location'],
    ['quantity', { quantity_max: 0 }, 'Quantity: ≤ 0'],
    ['quantity', { quantity_min: 2 }, 'Quantity: ≥ 2'],
    ['quantity', { quantity_min: 2, quantity_max: 5 }, 'Quantity: 2–5'],
    ['quantity', { quantity_min: 2, quantity_max: 2 }, 'Quantity: 2'],
    ['created', { created_from: '2027-01-01' }, 'Added: from 2027-01-01'],
    ['created', { created_from: '2027-01-01', created_to: '2027-01-01' }, 'Added: 2027-01-01'],
    ['created', { created_to: '2027-01-01' }, 'Added: up to 2027-01-01'],
    ['updated', { updated_from: '2027-01-01', updated_to: '2027-01-02' }, 'Updated: 2027-01-01 – 2027-01-02'],
    ['updated', { created_from: '2027-01-01' }, 'Updated'],
  ] as const)('%s with %o reads %s', (id, filter, label) => {
    const summary = builtInSummary(id, filter, locations);
    expect(summary.label).toBe(label);
    expect(summary.isActive).toBe(label.includes(':'));
  });
});

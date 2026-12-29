import { pixel, proportional } from '@astryxdesign/core/Table';

/** The columns of the item table, shared by the table and its skeleton. */
export const ITEM_COLUMNS = {
  name: { key: 'name', header: 'Name', width: proportional(1.7) },
  location: { key: 'location_id', header: 'Location' },
  quantity: { key: 'quantity', header: 'Quantity', align: 'end', width: pixel(124) },
} as const;

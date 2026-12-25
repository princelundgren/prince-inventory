import type { Scope } from '../api/generated/model';

export const SCOPES: Record<Scope, { label: string; description: string }> = {
  read: { label: 'Read', description: 'See everything, but change nothing.' },
  write: { label: 'Write', description: 'Also change items, locations, tags and files.' },
  manage: { label: 'Manage', description: 'Also change the custom fields, restore a backup and import from Homebox.' },
};

import { describe, expect, it } from 'vitest';
import { DELETED_NAVIGATION_STATE, isDeletedNavigation } from './use-leave-deleted';

describe('isDeletedNavigation', () => {
  it('allows only REPLACE navigations carrying the deleted-record marker', () => {
    expect(isDeletedNavigation('REPLACE', DELETED_NAVIGATION_STATE)).toBe(true);
    expect(isDeletedNavigation('POP', DELETED_NAVIGATION_STATE)).toBe(false);
    expect(isDeletedNavigation('PUSH', DELETED_NAVIGATION_STATE)).toBe(false);
    expect(isDeletedNavigation('REPLACE', null)).toBe(false);
    expect(isDeletedNavigation('REPLACE', undefined)).toBe(false);
    expect(isDeletedNavigation('REPLACE', { leaveDeleted: false })).toBe(false);
  });
});

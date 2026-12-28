import { addItemTag, createTag, removeItemTag } from '../api/generated/client';
import type { Tag } from '../api/generated/model';
import { ApiError, hasCode } from '../api/request';
import { tagChanges, type TagOption } from './tag-options';

/** Creates tags first, so that a name the server refuses leaves the item as it was. */
export async function saveTags(
  itemId: number,
  stored: Tag[],
  chosen: TagOption[],
): Promise<void> {
  const { created, added, removed } = tagChanges(stored, chosen);
  for (const name of created) {
    added.push((await createTag({ name })).id);
  }
  for (const id of added) {
    await addItemTag(itemId, id);
  }
  for (const id of removed) {
    await removeItemTag(itemId, id);
  }
}

/**
 * Creates any newly typed tags first, then returns the deduplicated `Tag` list sorted by name.
 * Calls `onCreated` as each new tag succeeds so callers can record its ID before saving the item.
 */
export async function resolveTags(
  chosen: TagOption[],
  onCreated?: (option: TagOption, tag: Tag) => void,
): Promise<Tag[]> {
  const byId = new Map<number, Tag>();
  const createdByKey = new Map<string, Tag>();
  for (const option of chosen) {
    const existingId = option.auxiliaryData?.tagId;
    if (existingId !== undefined) {
      byId.set(existingId, { id: existingId, name: option.label });
      continue;
    }
    const key = option.label.trim().toLowerCase();
    let tag = createdByKey.get(key);
    if (tag === undefined) {
      try {
        tag = await createTag({ name: option.label });
      } catch (error) {
        if (error instanceof ApiError && hasCode(error, 'validation') && /^name /.test(error.message)) {
          throw new ApiError(error.status, error.code, error.message.replace(/^name /, 'tag name '));
        }
        throw error;
      }
      createdByKey.set(key, tag);
    }
    onCreated?.(option, tag);
    byId.set(tag.id, tag);
  }
  return [...byId.values()].sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
}

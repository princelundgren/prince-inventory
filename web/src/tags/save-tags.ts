import { addItemTag, createTag, removeItemTag } from '../api/generated/client';
import type { Tag } from '../api/generated/model';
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

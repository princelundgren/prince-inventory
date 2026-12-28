import type { SearchableItem, SearchSource } from '@astryxdesign/core/Typeahead';
import type { Tag } from '../api/generated/model';

/** A tag as `Tokenizer` takes it. One without a `tagId` was typed and does not exist yet. */
export type TagOption = SearchableItem<{ tagId?: number }>;

/** The prefix keeps the ID of one tag apart from another tag's name that is a number. */
export function tagOption({ id, name }: Tag): TagOption {
  return { id: `tag:${id}`, label: name, auxiliaryData: { tagId: id } };
}

/**
 * Finds tags by a part of their name. An exact match comes first: `Tokenizer` cuts off a long
 * list before it checks whether the typed name exists, and would offer to create it again.
 */
export function tagSource(tags: Tag[]): SearchSource<TagOption> {
  const options = tags.map(tagOption);
  return {
    bootstrap: () => options,
    search: (query) => {
      const typed = query.trim().toLowerCase();
      const isExact = ({ label }: TagOption) => label.toLowerCase() === typed;
      return options
        .filter(({ label }) => label.toLowerCase().includes(typed))
        .sort((a, b) => Number(isExact(b)) - Number(isExact(a)));
    },
  };
}

/** Deduplicated IDs of the chosen tags that already exist on the server. */
export function uniqueTagIds(chosen: TagOption[]): number[] {
  return [...new Set(chosen.flatMap(({ auxiliaryData }) => auxiliaryData?.tagId ?? []))];
}

/** Whether two tag selections differ, ignoring the order of existing tags. */
export function tagsChanged(before: TagOption[], after: TagOption[]): boolean {
  if (after.some(({ auxiliaryData }) => auxiliaryData?.tagId === undefined)) {
    return true;
  }
  const beforeIds = new Set(uniqueTagIds(before));
  const afterIds = new Set(uniqueTagIds(after));
  if (beforeIds.size !== afterIds.size) {
    return true;
  }
  for (const id of beforeIds) {
    if (!afterIds.has(id)) {
      return true;
    }
  }
  return false;
}

/** What makes the tags of an item the chosen ones: names to create, and IDs to add and remove. */
export function tagChanges(stored: Tag[], chosen: TagOption[]) {
  const storedIds = new Set(stored.map(({ id }) => id));
  const chosenIds = new Set(uniqueTagIds(chosen));
  return {
    created: chosen
      .filter(({ auxiliaryData }) => auxiliaryData?.tagId === undefined)
      .map(({ label }) => label),
    added: [...chosenIds].filter((id) => !storedIds.has(id)),
    removed: [...storedIds].filter((id) => !chosenIds.has(id)),
  };
}

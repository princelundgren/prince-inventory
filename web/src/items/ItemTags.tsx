import { Tokenizer } from '@astryxdesign/core/Tokenizer';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery } from '@tanstack/react-query';
import { useMemo, type KeyboardEvent } from 'react';
import type { Tag } from '../api/generated/model';
import { useWrite } from '../api/use-write';
import { saveTags } from '../tags/save-tags';
import { tagOption, tagSource, type TagOption } from '../tags/tag-options';
import { tagsQuery } from '../tags/tags-query';

interface ItemTagsProps {
  itemId: number;
  tags: Tag[];
}

/** The tags of an item, each change saved at once. A name that is no tag yet can be created. */
export function ItemTags({ itemId, tags }: ItemTagsProps) {
  const all = useQuery(tagsQuery);
  const source = useMemo(() => tagSource(all.data ?? []), [all.data]);
  const save = useWrite((chosen: TagOption[]) => saveTags(itemId, tags, chosen));

  return (
    <VStack onKeyDownCapture={keepTagsWhileErasing}>
      <Tokenizer
        label="Tags"
        isLabelHidden
        placeholder="Add a tag"
        searchSource={source}
        value={save.isPending ? save.variables : tags.map(tagOption)}
        onChange={(chosen) => save.mutate(chosen)}
        isDisabled={save.isPending}
        hasEntriesOnFocus
        hasCreate={all.data !== undefined}
        status={
          all.isLoadingError
            ? { type: 'error', message: `Could not get the tags: ${all.error.message}` }
            : undefined
        }
      />
    </VStack>
  );
}

/** `Tokenizer` removes a tag on Backspace, also when the key is held to erase what was typed. */
export function keepTagsWhileErasing(event: KeyboardEvent) {
  const { key, repeat, target } = event;
  if (key === 'Backspace' && repeat && target instanceof HTMLInputElement && target.value === '') {
    event.stopPropagation();
  }
}

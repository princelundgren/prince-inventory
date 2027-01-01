import { Button } from '@astryxdesign/core/Button';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { Token } from '@astryxdesign/core/Token';
import { Tokenizer } from '@astryxdesign/core/Tokenizer';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery } from '@tanstack/react-query';
import { useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { flushSync } from 'react-dom';
import type { Tag } from '../api/generated/model';
import { useWrite } from '../api/use-write';
import { PlusIcon } from '../icons';
import { saveTags } from '../tags/save-tags';
import { tagOption, tagSource, type TagOption } from '../tags/tag-options';
import { tagsQuery } from '../tags/tags-query';

interface ItemTagsProps {
  itemId: number;
  tags: Tag[];
}

/**
 * The tags of an item as chips, and on request the field that adds and removes them, each change
 * saved at once. A name that is no tag yet can be created.
 */
export function ItemTags({ itemId, tags }: ItemTagsProps) {
  const [isEditing, setIsEditing] = useState(false);
  const addButton = useRef<HTMLButtonElement>(null);
  const all = useQuery(tagsQuery);
  const source = useMemo(() => tagSource(all.data ?? []), [all.data]);
  const save = useWrite((chosen: TagOption[]) => saveTags(itemId, tags, chosen));

  if (!isEditing) {
    return (
      <HStack gap={2} vAlign="center" wrap="wrap" role="group" aria-label="Tags">
        {tags.map(({ id, name }) => (
          <Token key={id} label={name} />
        ))}
        <Button
          ref={addButton}
          label="Add or remove tags"
          icon={<Icon icon={PlusIcon} />}
          size="sm"
          variant="ghost"
          onClick={() => setIsEditing(true)}
        >
          Tag
        </Button>
      </HStack>
    );
  }
  const close = () => {
    flushSync(() => setIsEditing(false));
    addButton.current?.focus();
  };
  return (
    <VStack gap={2} hAlign="start" onKeyDownCapture={keepTagsWhileErasing}>
      <VStack width="100%">
        <Tokenizer
          label="Tags"
          isLabelHidden
          placeholder="Add a tag"
          searchSource={source}
          value={save.isPending ? save.variables : tags.map(tagOption)}
          onChange={(chosen) => save.mutate(chosen)}
          isDisabled={save.isPending}
          // A sheet would not take the focus, which the button that showed this field loses.
          presentation="popover"
          hasAutoFocus
          hasEntriesOnFocus
          hasCreate={all.data !== undefined}
          status={
            all.isLoadingError
              ? { type: 'error', message: `Could not get the tags: ${all.error.message}` }
              : undefined
          }
        />
      </VStack>
      <Button label="Done" size="sm" isLoading={save.isPending} onClick={close} />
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

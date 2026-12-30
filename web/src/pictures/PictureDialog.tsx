import { AspectRatio } from '@astryxdesign/core/AspectRatio';
import { Button } from '@astryxdesign/core/Button';
import { ClickableCard } from '@astryxdesign/core/ClickableCard';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { EmptyState } from '@astryxdesign/core/EmptyState';
import { Grid } from '@astryxdesign/core/Grid';
import { useMediaQuery } from '@astryxdesign/core/hooks';
import { Layout, LayoutContent, LayoutHeader } from '@astryxdesign/core/Layout';
import { Selector } from '@astryxdesign/core/Selector';
import { Spinner } from '@astryxdesign/core/Spinner';
import { Heading, Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { VStack } from '@astryxdesign/core/VStack';
import { useQuery } from '@tanstack/react-query';
import { useEffect, useRef, useState } from 'react';
import type { Picture } from '../api/generated/model';
import { DRAWING_TILE } from './drawing-tile';
import { drawingUrl, findPictures, pictureCategories, picturesQuery } from './pictures';

/** How many names are added to the page at a time, so that not all are rendered at once. */
const PAGE = 60;

const ALL = '';

interface PictureDialogProps {
  isOpen: boolean;
  onClose: () => void;
  /** The name of the item, which the names offered first match. */
  itemName: string;
  /** The id of the chosen name, or empty. */
  chosen: string;
  onChoose: (id: string) => void;
}

/**
 * The library, with a search and categories. It can stand inside a form: Enter in the search box
 * does not send it. What was searched for is forgotten when it closes.
 */
export function PictureDialog({ isOpen, onClose, ...props }: PictureDialogProps) {
  const isNarrow = useMediaQuery('(max-width: 640px)');
  return (
    <Dialog
      isOpen={isOpen}
      onOpenChange={(open) => {
        if (!open) {
          onClose();
        }
      }}
      variant={isNarrow ? 'fullscreen' : 'standard'}
      width={720}
      maxHeight="85dvh"
    >
      {isOpen && <Library onClose={onClose} {...props} />}
    </Dialog>
  );
}

function Library({
  onClose,
  itemName,
  chosen,
  onChoose,
}: Omit<PictureDialogProps, 'isOpen'>) {
  const library = useQuery(picturesQuery);
  const [query, setQuery] = useState('');
  const [category, setCategory] = useState(ALL);
  const [limit, setLimit] = useState(PAGE);
  const firstAdded = useRef<HTMLDivElement>(null);
  const addedAt = useRef<number>(undefined);

  // The button that added them stays below them, or goes away.
  useEffect(() => {
    if (addedAt.current !== undefined) {
      addedAt.current = undefined;
      firstAdded.current?.querySelector('button')?.focus();
    }
  }, [limit]);

  const pictures = library.data ?? [];
  const { suggested, rest } = findPictures(pictures, {
    query,
    category: category === ALL ? undefined : category,
    itemName,
  });
  const total = suggested.length + rest.length;
  const choose = (id: string) => {
    onChoose(id);
    onClose();
  };
  const choices = (names: Picture[], label: string, newAt?: number) => (
    <Grid columns={{ minWidth: 104 }} gap={2} role="list" aria-label={label}>
      {names.map((picture, index) => (
        <VStack key={picture.id} role="listitem" ref={index === newAt ? firstAdded : undefined}>
          <Choice
            picture={picture}
            isChosen={picture.id === chosen}
            onChoose={() => choose(picture.id)}
          />
        </VStack>
      ))}
    </Grid>
  );

  return (
    <Layout
      header={
        <LayoutHeader>
          <VStack gap={3}>
            <DialogHeader
              title="Choose a built-in picture"
              onOpenChange={(open) => {
                if (!open) {
                  onClose();
                }
              }}
            />
            <TextInput
              label="Search pictures"
              isLabelHidden
              placeholder="Search pictures"
              type="search"
              startIcon="search"
              width="100%"
              value={query}
              onChange={(query) => {
                setQuery(query);
                setLimit(PAGE);
              }}
              onKeyDown={(event) => {
                // Or the form around the dialog is sent.
                if (event.key === 'Enter') {
                  event.preventDefault();
                }
              }}
            />
            <Selector
              label="Category"
              isLabelHidden
              width="100%"
              presentation="adaptive"
              options={[
                { value: ALL, label: 'All categories' },
                ...pictureCategories(pictures).map((name) => ({ value: name, label: name })),
              ]}
              value={category}
              onChange={(category) => {
                setCategory(category ?? ALL);
                setLimit(PAGE);
              }}
            />
          </VStack>
        </LayoutHeader>
      }
      content={
        <LayoutContent>
          {library.data === undefined ? (
            library.isError ? (
              <EmptyState
                title="Could not get the pictures"
                description={library.error.message}
                actions={<Button label="Try again" onClick={() => void library.refetch()} />}
              />
            ) : (
              <Spinner label="Getting the pictures" />
            )
          ) : (
            <VStack gap={3}>
              <VStack role="status">
                <Text type="supporting" color="secondary">
                  {total === 1 ? '1 choice' : `${total} choices`}
                </Text>
              </VStack>
              {total === 0 && (
                <EmptyState
                  title="No picture matches"
                  description="Try another word or category, or upload your own instead."
                />
              )}
              {suggested.length > 0 && (
                <VStack gap={2}>
                  <Heading level={3}>Matching the item’s name</Heading>
                  {choices(suggested, "Matching the item’s name")}
                </VStack>
              )}
              {rest.length > 0 && (
                <VStack gap={2}>
                  {suggested.length > 0 && <Heading level={3}>Others</Heading>}
                  {choices(rest.slice(0, limit), 'Pictures', addedAt.current)}
                </VStack>
              )}
              {rest.length > limit && (
                <Button
                  label="Show more"
                  onClick={() => {
                    addedAt.current = limit;
                    setLimit(limit + PAGE);
                  }}
                />
              )}
            </VStack>
          )}
        </LayoutContent>
      }
    />
  );
}

interface ChoiceProps {
  picture: Picture;
  isChosen: boolean;
  onChoose: () => void;
}

function Choice({ picture, isChosen, onChoose }: ChoiceProps) {
  const url = drawingUrl(picture);
  return (
    <ClickableCard
      label={isChosen ? `${picture.name}, chosen` : picture.name}
      variant={isChosen ? 'blue' : 'default'}
      padding={2}
      height="100%"
      onClick={onChoose}
    >
      <VStack gap={1} hAlign="center">
        <VStack width="100%" maxWidth={96}>
          <AspectRatio ratio={1}>
            {url !== undefined && (
              <img
                src={url}
                alt=""
                loading="lazy"
                decoding="async"
                style={DRAWING_TILE}
              />
            )}
          </AspectRatio>
        </VStack>
        <Text type="supporting" justify="center" style={{ overflowWrap: 'anywhere' }}>
          {picture.name}
        </Text>
      </VStack>
    </ClickableCard>
  );
}

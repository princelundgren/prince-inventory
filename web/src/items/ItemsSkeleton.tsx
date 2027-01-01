import { AspectRatio } from '@astryxdesign/core/AspectRatio';
import { Card } from '@astryxdesign/core/Card';
import { Grid } from '@astryxdesign/core/Grid';
import { HStack } from '@astryxdesign/core/HStack';
import { List, ListItem } from '@astryxdesign/core/List';
import { Skeleton } from '@astryxdesign/core/Skeleton';
import { Table, type TableColumn } from '@astryxdesign/core/Table';
import { VStack } from '@astryxdesign/core/VStack';
import { ITEM_COLUMNS } from './item-columns';
import type { ItemsView } from './items-view';

/** About a windowful. */
const PLACEHOLDERS = Array.from({ length: 8 }, (_, id) => ({ id }));

type Placeholder = (typeof PLACEHOLDERS)[number];

interface LineProps {
  width: string;
  index: number;
  height?: string;
}

function Line({ width, index, height = 'var(--spacing-4)' }: LineProps) {
  return <Skeleton width={width} height={height} index={index} />;
}

function Thumbnail({ index }: { index: number }) {
  return (
    <Skeleton
      width="var(--size-element-lg)"
      height="var(--size-element-lg)"
      index={index}
      style={{ flexShrink: 0 }}
    />
  );
}

function NameLines({ index }: { index: number }) {
  return (
    <VStack gap={1} width="100%">
      <Line width="60%" height="var(--spacing-5)" index={index} />
      <Line width="80%" index={index} />
    </VStack>
  );
}

function Quantity({ index }: { index: number }) {
  return <Skeleton width="var(--spacing-12)" height="var(--size-element-sm)" index={index} />;
}

const columns: TableColumn<Placeholder>[] = [
  {
    ...ITEM_COLUMNS.name,
    renderCell: ({ id }) => (
      <HStack gap={3} vAlign="center">
        <Thumbnail index={id} />
        <NameLines index={id} />
      </HStack>
    ),
  },
  { ...ITEM_COLUMNS.location, renderCell: ({ id }) => <Line width="50%" index={id} /> },
  {
    ...ITEM_COLUMNS.quantity,
    renderCell: ({ id }) => (
      <HStack hAlign="end">
        <Quantity index={id} />
      </HStack>
    ),
  },
];

interface ItemsSkeletonProps {
  view: ItemsView;
  /** Whether the window shows the list as rows instead of a table. */
  isNarrow: boolean;
}

/** The outline of the item list or gallery while its page loads. */
export function ItemsSkeleton({ view, isNarrow }: ItemsSkeletonProps) {
  if (view === 'gallery') {
    return (
      <Grid columns={{ minWidth: 220, max: 3 }} gap={4}>
        {PLACEHOLDERS.map(({ id }) => (
          <Card key={id} padding={0}>
            <AspectRatio ratio={4 / 3}>
              <Skeleton radius="none" index={id} />
            </AspectRatio>
            <VStack padding={3} gap={2}>
              <Line width="70%" index={id} />
              <Line width="40%" index={id} />
              <HStack hAlign="end">
                <Quantity index={id} />
              </HStack>
            </VStack>
          </Card>
        ))}
      </Grid>
    );
  }
  if (isNarrow) {
    return (
      <List hasDividers edge="outset">
        {PLACEHOLDERS.map(({ id }) => (
          <ListItem
            key={id}
            startContent={<Thumbnail index={id} />}
            label={<NameLines index={id} />}
            endContent={<Quantity index={id} />}
          />
        ))}
      </List>
    );
  }
  return <Table data={PLACEHOLDERS} columns={columns} idKey="id" />;
}

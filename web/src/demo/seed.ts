import type {
  ApiKey,
  Attachment,
  Comment,
  CommentAuthor,
  FieldDefinition,
  Item,
  Location,
  Tag,
} from '../api/generated/model';
import audioGearUrl from './assets/audio-gear.png?no-inline';
import campingTentUrl from './assets/camping-tent.png?no-inline';
import drillDimensionsUrl from './assets/drill-dimensions.png?no-inline';
import drillManualUrl from './assets/drill-manual.pdf?no-inline';
import drillOnWorkbenchUrl from './assets/drill-on-workbench.png?no-inline';
import drillProductUrl from './assets/drill-product.png?no-inline';
import drillReceiptUrl from './assets/drill-receipt.png?no-inline';
import drillSetContentsUrl from './assets/drill-set-contents.png?no-inline';
import electronicsSbcUrl from './assets/electronics-sbc.png?no-inline';
import gardenBikeUrl from './assets/garden-bike.png?no-inline';
import handToolsUrl from './assets/hand-tools.png?no-inline';
import kitchenCoffeeUrl from './assets/kitchen-coffee.png?no-inline';
import kitchenCookwareUrl from './assets/kitchen-cookware.png?no-inline';
import storageTotesUrl from './assets/storage-totes.png?no-inline';
import workbenchPhotoUrl from './assets/workbench-shelf.png?no-inline';
import rawSeed from './seed-data.json';

export interface DemoSeed {
  locations: Location[];
  tags: Tag[];
  fields: FieldDefinition[];
  items: Item[];
  itemTags: Record<number, number[]>;
  attachments: Attachment[];
  attachmentUrls: Record<number, string>;
  comments: Comment[];
  apiKeys: ApiKey[];
}

interface RawAssetMeta {
  mime_type: string;
  sha256: string;
  size_bytes: number;
}

interface RawLocation {
  id: number;
  name: string;
  parent_id: number | null;
  description: string;
  extra: Record<string, unknown>;
  created_at: string;
}

interface RawBaseItem {
  id: number;
  name: string;
  description: string;
  quantity: number;
  location_id: number | null;
  extra: Record<string, unknown>;
  archived?: boolean;
  picture?: string;
  created_at: string;
  updated_at?: string;
  tag_ids: number[];
}

interface RawCatalogItem {
  name: string;
  desc: string;
  at: string;
  upd?: string;
  loc?: number;
  qty?: number;
  brand?: string;
  cond?: string;
  pwr?: string[];
  bought?: string;
  warr?: number;
  model?: string;
  price?: number;
  ins?: boolean;
  url?: string;
  tags: number[];
  arch?: boolean;
  picture?: string;
}

interface RawItemAttachment {
  item: number;
  asset: string;
  at: string;
}

interface RawLocationAttachment {
  loc: number;
  asset: string;
  at: string;
}

/** The one person of the demo, who wrote all its comments. */
export const demoAuthor: CommentAuthor = { id: 1, name: 'admin', removed: false };

interface RawComment {
  type: 'item' | 'location';
  id: number;
  body: string;
  at: string;
  upd?: string;
}

interface RawSeedData {
  fields: FieldDefinition[];
  locations: RawLocation[];
  tags: string[];
  assets: Record<string, RawAssetMeta>;
  base_items: RawBaseItem[];
  catalog: RawCatalogItem[];
  item_attachments: RawItemAttachment[];
  location_attachments: RawLocationAttachment[];
  comments: RawComment[];
  api_keys: ApiKey[];
}

const ASSET_URLS: Record<string, string> = {
  'audio-gear.png': audioGearUrl,
  'camping-tent.png': campingTentUrl,
  'drill-dimensions.png': drillDimensionsUrl,
  'drill-manual.pdf': drillManualUrl,
  'drill-on-workbench.png': drillOnWorkbenchUrl,
  'drill-product.png': drillProductUrl,
  'drill-receipt.png': drillReceiptUrl,
  'drill-set-contents.png': drillSetContentsUrl,
  'electronics-sbc.png': electronicsSbcUrl,
  'garden-bike.png': gardenBikeUrl,
  'hand-tools.png': handToolsUrl,
  'kitchen-coffee.png': kitchenCoffeeUrl,
  'kitchen-cookware.png': kitchenCookwareUrl,
  'storage-totes.png': storageTotesUrl,
  'workbench-shelf.png': workbenchPhotoUrl,
};

export function createDemoSeed(): DemoSeed {
  // TypeScript skips structural checks across this cast; crates/server/tests/sample_archive.rs
  // deserializes seed-data.json strictly (all fields except api_keys) and runs ArchiveChecker.
  const data = rawSeed as unknown as RawSeedData;

  const fields: FieldDefinition[] = data.fields.map((field) => ({
    ...field,
    choices: [...field.choices],
  }));

  const locations: Location[] = data.locations.map((loc) => ({
    id: loc.id,
    name: loc.name,
    parent_id: loc.parent_id,
    description: loc.description,
    extra: { ...loc.extra },
    primary_image_id: null,
    created_at: loc.created_at,
    updated_at: loc.created_at,
  }));

  const tags: Tag[] = data.tags.map((name, index) => ({
    id: index + 1,
    name,
  }));

  const items: Item[] = [];
  const itemTags: Record<number, number[]> = {};
  const attachments: Attachment[] = [];
  const attachmentUrls: Record<number, string> = {};
  let nextAttachmentId = 1;

  const pushAttachment = (
    entity_type: 'item' | 'location',
    entity_id: number,
    asset: string,
    created_at: string,
  ): void => {
    const meta = data.assets[asset];
    const url = ASSET_URLS[asset];
    if (!meta || !url) {
      throw new Error(`Unknown demo asset '${asset}'`);
    }
    const id = nextAttachmentId++;
    attachments.push({
      id,
      entity_type,
      entity_id,
      filename: asset,
      mime_type: meta.mime_type,
      sha256: meta.sha256,
      size_bytes: meta.size_bytes,
      created_at,
    });
    attachmentUrls[id] = url;
  };

  // Items' files come first, so that attachment 1 is item 20's manual.
  for (const itemAtt of data.item_attachments) {
    pushAttachment('item', itemAtt.item, itemAtt.asset, itemAtt.at);
  }
  for (const locAtt of data.location_attachments) {
    pushAttachment('location', locAtt.loc, locAtt.asset, locAtt.at);
  }

  for (const base of data.base_items) {
    items.push({
      id: base.id,
      name: base.name,
      description: base.description,
      quantity: base.quantity,
      location_id: base.location_id,
      extra: structuredClone(base.extra),
      archived: base.archived ?? false,
      image_ids: [],
      primary_image_id: null,
      picture: base.picture ?? null,
      created_at: base.created_at,
      updated_at: base.updated_at ?? base.created_at,
    });
    itemTags[base.id] = [...base.tag_ids];
  }

  data.catalog.forEach((entry, index) => {
    const id = data.base_items.length + index + 1;
    const extra: Record<string, unknown> = {
      condition: entry.cond ?? 'Good',
    };
    if (entry.brand !== undefined) {
      extra.brand = entry.brand;
    }
    if (entry.pwr !== undefined && entry.pwr.length > 0) {
      extra.power_source = [...entry.pwr];
    }
    if (entry.bought !== undefined) {
      extra.purchased_on = entry.bought;
    }
    if (entry.warr !== undefined) {
      extra.warranty_months = entry.warr;
    }
    if (entry.model !== undefined) {
      extra.model_number = entry.model;
    }
    if (entry.price !== undefined) {
      extra.price = entry.price;
    }
    if (entry.ins !== undefined) {
      extra.insured = entry.ins;
    }
    if (entry.url !== undefined) {
      extra.reference_url = entry.url;
    }

    items.push({
      id,
      name: entry.name,
      description: entry.desc,
      quantity: entry.qty ?? 1,
      location_id: entry.loc ?? null,
      extra,
      archived: entry.arch ?? false,
      image_ids: [],
      primary_image_id: null,
      picture: entry.picture ?? null,
      created_at: entry.at,
      updated_at: entry.upd ?? entry.at,
    });
    itemTags[id] = [...entry.tags];
  });

  const comments: Comment[] = data.comments.map((comment, index) => ({
    id: index + 1,
    entity_type: comment.type,
    entity_id: comment.id,
    body: comment.body,
    created_at: comment.at,
    updated_at: comment.upd ?? comment.at,
    author: { ...demoAuthor },
  }));

  const apiKeys: ApiKey[] = data.api_keys.map((key) => ({ ...key }));

  return {
    locations,
    tags,
    fields,
    items,
    itemTags,
    attachments,
    attachmentUrls,
    comments,
    apiKeys,
  };
}

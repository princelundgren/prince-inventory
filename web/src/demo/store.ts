import type {
  ApiKey,
  ApiKeyRequest,
  Attachment,
  Comment,
  CommentDraft,
  DeleteFieldMode,
  DeleteLocationMode,
  EntityType,
  FieldDefinition,
  FieldDeletion,
  FieldDraft,
  FieldOrder,
  FieldPreset,
  FilterButtons,
  FieldType,
  FieldValueCount,
  Item,
  ItemDraft,
  ItemPatch,
  ItemRanges,
  ListItemsArchived,
  ListItemsTagMode,
  Location,
  LocationDraft,
  LocationNode,
  LocationPatch,
  NewApiKey,
  PageAttachment,
  PageComment,
  PageItem,
  PageLocation,
  PageTag,
  QuantityAdjustment,
  Scope,
  Tag,
  TagCount,
  TagDraft,
} from '../api/generated/model';
import { ApiError } from '../api/request';
import { localToday, TODAY } from '../fields/field-form';
import { registerAttachmentUrlResolver } from '../files/files-query';
import {
  clearDemoAttachmentUrls,
  deleteDemoAttachmentUrl,
  demoAttachmentUrl,
  setDemoAttachmentUrl,
} from './attachment-urls';
import { createDemoSeed, demoAuthor, demoCode } from './seed';
import { dayNumber, isRangeField, parseNumber } from '../items/number-range';

const MAX_NAME_LEN = 255;
const MAX_DESCRIPTION_LEN = 16384;
const MAX_FIELD_VALUE_LEN = 4096;
const MAX_FIELDS_PER_ENTITY = 100;
const MAX_CHOICES = 100;
const MAX_LOCATION_DEPTH = 32;
const MAX_LIMIT = 200;
const MAX_ORDERED_PICTURES = 1000;
const DEFAULT_LIMIT = 50;
const PICTURE_ID_PATTERN = /^[a-z0-9-]{1,64}$/;
const FIELD_KEY_PATTERN = /^[a-z][a-z0-9_]{0,63}$/;
const BIDI_CONTROL_PATTERN = /[\u202A-\u202E\u2066-\u2069]/;
const DATE_PATTERN = /^(\d{4})-(\d{2})-(\d{2})$/;

const VALID_SCOPES: readonly Scope[] = ['read', 'write', 'manage'];
const INLINE_IMAGE_TYPES = new Set([
  'image/png',
  'image/jpeg',
  'image/gif',
  'image/webp',
  'image/avif',
]);
const INLINE_BLOB_TYPES = new Set([...INLINE_IMAGE_TYPES, 'application/pdf']);
const VALID_THUMBNAIL_SIZES = new Set(['sm', 'md', 'lg']);

function isInlineImageMime(raw: string): boolean {
  const essence = raw.replace(/;.*/s, '').trim().toLowerCase();
  return INLINE_IMAGE_TYPES.has(essence);
}

const PRESET_DEFINITIONS: Record<FieldPreset, Omit<FieldDefinition, 'sort_order'>[]> = {
  purchases: [
    presetField('purchase_date', 'Purchase date', 'date'),
    presetField('purchase_price', 'Purchase price', 'float'),
    presetField('vendor', 'Vendor', 'text'),
    presetField('order_number', 'Order number', 'text'),
    presetField('purchase_url', 'Purchase URL', 'url'),
    presetField('warranty_until', 'Warranty until', 'date'),
  ],
  product: [
    presetField('manufacturer', 'Manufacturer', 'text'),
    presetField('model', 'Model', 'text'),
    presetField('serial_number', 'Serial number', 'text'),
    presetField('product_url', 'Product page', 'url'),
    presetField('manual_url', 'Manual', 'url'),
  ],
  hardware: [
    presetChoice('architecture', 'Architecture', [
      'arm64',
      'armv7',
      'armv6',
      'x86_64',
      'riscv64',
      'xtensa',
    ]),
    presetField('memory', 'Memory', 'float', 'GB'),
    presetChoice(
      'connectivity',
      'Connectivity',
      ['Ethernet', 'Wi-Fi', 'Bluetooth', 'Zigbee', 'Thread', 'LoRa'],
      true,
    ),
  ],
  consumables: [
    presetField('expiry_date', 'Expiry date', 'date'),
    presetField('opened', 'Opened', 'boolean'),
    presetField('pack_size', 'Pack size', 'integer'),
    presetField('minimum_quantity', 'Minimum quantity', 'integer'),
  ],
};

function presetField(
  key: string,
  name: string,
  field_type: FieldType,
  unit: string | null = null,
): Omit<FieldDefinition, 'sort_order'> {
  return {
    entity_type: 'item',
    key,
    name,
    field_type,
    unit,
    default_value: null,
    choices: [],
    multi_choice: false,
  };
}

function presetChoice(
  key: string,
  name: string,
  choices: string[],
  multi_choice = false,
): Omit<FieldDefinition, 'sort_order'> {
  return {
    entity_type: 'item',
    key,
    name,
    field_type: 'choice',
    unit: null,
    default_value: null,
    choices,
    multi_choice,
  };
}

/** Whether an item's name, quantity and dates are what the options ask for. */
function propertyFilter(options: PropertyOptions): (item: Item) => boolean {
  const { quantityMin = 0, quantityMax = Infinity } = options;
  if (quantityMin < 0 || quantityMax < 0) {
    throw new ApiError(422, 'validation', 'quantity cannot be negative');
  }
  const name = options.name?.trim().toLowerCase() ?? '';
  if ([...name].length > 100) {
    throw new ApiError(422, 'validation', 'name filter is too long');
  }
  const createdFrom = readInstant(options.createdFrom) ?? -Infinity;
  const createdBefore = readInstant(options.createdBefore) ?? Infinity;
  const updatedFrom = readInstant(options.updatedFrom) ?? -Infinity;
  const updatedBefore = readInstant(options.updatedBefore) ?? Infinity;
  return (item) => {
    const created = Date.parse(item.created_at);
    const updated = Date.parse(item.updated_at);
    return (
      item.name.toLowerCase().includes(name) &&
      item.quantity >= quantityMin &&
      item.quantity <= quantityMax &&
      created >= createdFrom &&
      created < createdBefore &&
      updated >= updatedFrom &&
      updated < updatedBefore
    );
  };
}

function readInstant(given: string | undefined): number | undefined {
  if (given === undefined) {
    return undefined;
  }
  const instant = /^\d{4}-\d{2}-\d{2}T/.test(given) ? Date.parse(given) : Number.NaN;
  if (Number.isNaN(instant)) {
    throw new ApiError(422, 'validation', `'${given}' is not a timestamp`);
  }
  return instant;
}

function searchTokens(q: string): string[] {
  return q
    .toLowerCase()
    .split(/[^\p{L}\p{N}]+/u)
    .filter((word) => word !== '');
}

function startsAWord(text: string, token: string): boolean {
  return searchTokens(text).some((word) => word.startsWith(token));
}

export interface PropertyOptions {
  name?: string;
  quantityMin?: number;
  quantityMax?: number;
  createdFrom?: string;
  createdBefore?: string;
  updatedFrom?: string;
  updatedBefore?: string;
}

export interface ItemQueryOptions extends PropertyOptions {
  q?: string;
  location?: number;
  nested?: boolean;
  tags: number[];
  tagMode?: ListItemsTagMode;
  fields: string[];
  fieldMin?: string[];
  fieldMax?: string[];
  archived: ListItemsArchived;
  limit: number;
  offset: number;
}

export type FieldValueQueryOptions = Omit<ItemQueryOptions, 'limit' | 'offset'>;

export class DemoStore {
  private locations = new Map<number, Location>();
  private tags = new Map<number, Tag>();
  private fields: FieldDefinition[] = [];
  private items = new Map<number, Item>();
  private itemTags = new Map<number, Set<number>>();
  private attachments = new Map<number, Attachment>();
  private attachmentBlobs = new Map<number, Blob>();
  /** The place of each image that was put in order, by attachment id. */
  private picturePositions = new Map<number, number>();
  private comments = new Map<number, Comment>();
  private apiKeys = new Map<number, ApiKey>();
  private filterButtons: FilterButtons = { filters: null };

  private nextItemId = 1;
  private nextLocationId = 1;
  private nextTagId = 1;
  private nextAttachmentId = 1;
  private nextCommentId = 1;
  private nextApiKeyId = 1;
  private generation = 0;

  constructor() {
    registerAttachmentUrlResolver(demoAttachmentUrl);
    this.reset();
  }

  /** Restores clean seed data and revokes any uploaded object URLs. */
  reset(): void {
    this.generation += 1;
    clearDemoAttachmentUrls();
    const seed = createDemoSeed();

    this.locations = new Map(seed.locations.map((loc) => [loc.id, clone(loc)]));
    this.tags = new Map(seed.tags.map((tag) => [tag.id, clone(tag)]));
    this.fields = clone(seed.fields);
    this.items = new Map(seed.items.map((item) => [item.id, clone(item)]));
    this.itemTags = new Map(
      Object.entries(seed.itemTags).map(([itemId, tagIds]) => [Number(itemId), new Set(tagIds)]),
    );
    this.attachments = new Map(seed.attachments.map((att) => [att.id, clone(att)]));
    this.attachmentBlobs = new Map();
    this.picturePositions = new Map();
    this.filterButtons = { filters: null };
    this.comments = new Map(seed.comments.map((comment) => [comment.id, clone(comment)]));
    this.apiKeys = new Map(seed.apiKeys.map((key) => [key.id, clone(key)]));

    for (const [id, url] of Object.entries(seed.attachmentUrls)) {
      setDemoAttachmentUrl(Number(id), url);
    }

    this.nextItemId = maxId(this.items.keys()) + 1;
    this.nextLocationId = maxId(this.locations.keys()) + 1;
    this.nextTagId = maxId(this.tags.keys()) + 1;
    this.nextAttachmentId = maxId(this.attachments.keys()) + 1;
    this.nextCommentId = maxId(this.comments.keys()) + 1;
    this.nextApiKeyId = maxId(this.apiKeys.keys()) + 1;
  }

  getFilterButtons(): FilterButtons {
    return clone(this.filterButtons);
  }

  setFilterButtons(buttons: FilterButtons): FilterButtons {
    this.filterButtons = clone(buttons);
    return this.getFilterButtons();
  }

  listItems(options: ItemQueryOptions): PageItem {
    validatePaging(options.limit, options.offset);
    const filtered = this.filterItems(options);
    filtered.sort((a, b) => b.id - a.id);
    const page = paginate(filtered, options.limit, options.offset);
    return { ...page, items: page.items.map((item) => this.materializeItem(item)) };
  }

  searchItems(options: ItemQueryOptions): PageItem {
    validatePaging(options.limit, options.offset);
    const rawQuery = options.q?.trim() ?? '';
    if (rawQuery === '') {
      throw new ApiError(422, 'validation', 'query cannot be blank');
    }
    if (rawQuery.length > 100) {
      throw new ApiError(422, 'validation', 'query is too long');
    }
    const filtered = this.filterItems(options);
    const tokens = searchTokens(rawQuery);
    if (tokens.length === 0) {
      return paginate([], options.limit, options.offset);
    }

    const scored: { item: Item; score: number }[] = [];
    for (const item of filtered) {
      const score = this.scoreItem(item, tokens);
      if (score > 0) {
        scored.push({ item, score });
      }
    }
    scored.sort((a, b) => b.score - a.score || b.item.id - a.item.id);
    const page = paginate(
      scored.map(({ item }) => item),
      options.limit,
      options.offset,
    );
    return { ...page, items: page.items.map((item) => this.materializeItem(item)) };
  }

  getItem(id: number): Item {
    const item = this.items.get(id);
    if (!item) {
      throw new ApiError(404, 'not_found', `item ${id} does not exist`);
    }
    return this.materializeItem(item);
  }

  getItemByCode(code: string): Item {
    const item = [...this.items.values()].find((candidate) => candidate.code === code);
    if (!item) {
      throw new ApiError(404, 'not_found', 'no item has this code');
    }
    return this.materializeItem(item);
  }

  createItem(draft: ItemDraft): Item {
    const name = validateName(draft.name, 'name');
    const description = validateDescription(draft.description ?? '');
    const quantity = validateQuantity(draft.quantity ?? 1);
    const locationId = draft.location_id ?? null;
    if (locationId !== null && !this.locations.has(locationId)) {
      throw new ApiError(404, 'not_found', `location ${locationId} does not exist`);
    }
    const definitions = this.entityFields('item');
    const extra: Record<string, unknown> = {};
    if (draft.extra !== undefined) {
      for (const [key, value] of Object.entries(draft.extra)) {
        const def = requireDefinedField(definitions, key);
        validateFieldValue(def, value);
        extra[key] = clone(value);
      }
    }
    for (const def of definitions) {
      if (!(def.key in extra) && def.default_value !== null && def.default_value !== undefined) {
        extra[def.key] = defaultOf(def);
      }
    }
    const tagIds =
      draft.tag_ids === undefined ? new Set<number>() : this.resolveTagIds(draft.tag_ids);

    const now = new Date().toISOString();
    const id = this.nextItemId++;
    const item: Item = {
      id,
      code: demoCode(id),
      name,
      description,
      quantity,
      location_id: locationId,
      extra,
      archived: draft.archived ?? false,
      image_ids: [],
      primary_image_id: null,
      picture: validatePicture(draft.picture ?? null),
      created_at: now,
      updated_at: now,
    };
    this.items.set(item.id, item);
    if (tagIds.size > 0) {
      this.itemTags.set(item.id, tagIds);
    }
    return this.materializeItem(item);
  }

  patchItem(id: number, patch: ItemPatch): Item {
    const existing = this.items.get(id);
    if (!existing) {
      throw new ApiError(404, 'not_found', `item ${id} does not exist`);
    }
    const hasExtra = patch.extra !== undefined && Object.keys(patch.extra).length > 0;
    const hasLocation = 'location_id' in patch && patch.location_id !== undefined;
    const hasTags = 'tag_ids' in patch && patch.tag_ids !== undefined;
    const order = patch.picture_attachment_ids;
    const hasPicture = patch.picture !== undefined || order !== undefined;
    const isEmpty =
      patch.name === undefined &&
      patch.description === undefined &&
      patch.quantity === undefined &&
      patch.archived === undefined &&
      !hasLocation &&
      !hasExtra &&
      !hasTags &&
      !hasPicture;
    if (isEmpty) {
      return this.materializeItem(existing);
    }
    if (order !== undefined) {
      this.validatePictureOrder(id, order);
    }
    const next: Item = clone(existing);
    if (patch.name !== undefined) {
      next.name = validateName(patch.name, 'name');
    }
    if (patch.picture !== undefined) {
      next.picture = validatePicture(patch.picture);
    }
    if (patch.description !== undefined) {
      next.description = validateDescription(patch.description);
    }
    if (patch.quantity !== undefined) {
      next.quantity = validateQuantity(patch.quantity);
    }
    if (patch.archived !== undefined) {
      next.archived = Boolean(patch.archived);
    }
    if (hasLocation) {
      if (patch.location_id !== null && !this.locations.has(patch.location_id!)) {
        throw new ApiError(404, 'not_found', `location ${patch.location_id} does not exist`);
      }
      next.location_id = patch.location_id ?? null;
    }
    if (hasExtra && patch.extra !== undefined) {
      const definitions = this.entityFields('item');
      for (const [key, value] of Object.entries(patch.extra)) {
        const def = requireDefinedField(definitions, key);
        if (value === null) {
          delete next.extra[key];
        } else {
          validateFieldValue(def, value);
          next.extra[key] = clone(value);
        }
      }
    }
    const nextTagIds = hasTags ? this.resolveTagIds(patch.tag_ids) : undefined;
    next.updated_at = new Date().toISOString();
    if (order !== undefined) {
      this.orderPictures(id, order);
    }
    this.items.set(id, next);
    if (nextTagIds !== undefined) {
      if (nextTagIds.size === 0) {
        this.itemTags.delete(id);
      } else {
        this.itemTags.set(id, nextTagIds);
      }
    }
    return this.materializeItem(next);
  }

  private resolveTagIds(raw: unknown): Set<number> {
    if (!Array.isArray(raw)) {
      throw new ApiError(422, 'validation', 'tag_ids must be an array of tag ids');
    }
    const resolved = new Set<number>();
    for (const tagId of raw) {
      if (typeof tagId !== 'number' || !Number.isSafeInteger(tagId)) {
        throw new ApiError(422, 'validation', 'tag_ids must contain whole numbers');
      }
      if (!this.tags.has(tagId)) {
        throw new ApiError(404, 'not_found', `tag ${tagId} does not exist`);
      }
      resolved.add(tagId);
    }
    return resolved;
  }

  deleteItem(id: number): void {
    if (!this.items.has(id)) {
      throw new ApiError(404, 'not_found', `item ${id} does not exist`);
    }
    this.items.delete(id);
    this.itemTags.delete(id);
    this.deleteEntityAttachments('item', id);
    this.deleteEntityComments('item', id);
  }

  adjustQuantity(id: number, adjustment: QuantityAdjustment): Item {
    const existing = this.items.get(id);
    if (!existing) {
      throw new ApiError(404, 'not_found', `item ${id} does not exist`);
    }
    if (!Number.isInteger(adjustment.delta)) {
      throw new ApiError(422, 'validation', 'delta must be a whole number');
    }
    const nextQuantity = existing.quantity + adjustment.delta;
    if (nextQuantity < 0) {
      throw new ApiError(422, 'validation', `quantity cannot be negative (got ${nextQuantity})`);
    }
    const next: Item = {
      ...clone(existing),
      quantity: nextQuantity,
      updated_at: new Date().toISOString(),
    };
    this.items.set(id, next);
    return this.materializeItem(next);
  }

  listItemTags(id: number): Tag[] {
    if (!this.items.has(id)) {
      throw new ApiError(404, 'not_found', `item ${id} does not exist`);
    }
    const tagIds = this.itemTags.get(id) ?? new Set<number>();
    return [...tagIds]
      .map((tagId) => this.tags.get(tagId))
      .filter((tag): tag is Tag => tag !== undefined)
      .map(clone)
      .sort(byName);
  }

  addItemTag(id: number, tagId: number): void {
    if (!this.items.has(id)) {
      throw new ApiError(404, 'not_found', `item ${id} does not exist`);
    }
    if (!this.tags.has(tagId)) {
      throw new ApiError(404, 'not_found', `tag ${tagId} does not exist`);
    }
    const set = this.itemTags.get(id) ?? new Set<number>();
    set.add(tagId);
    this.itemTags.set(id, set);
  }

  removeItemTag(id: number, tagId: number): void {
    if (!this.items.has(id)) {
      throw new ApiError(404, 'not_found', `item ${id} does not exist`);
    }
    if (!this.tags.has(tagId)) {
      throw new ApiError(404, 'not_found', `tag ${tagId} does not exist`);
    }
    this.itemTags.get(id)?.delete(tagId);
  }

  listLocations(limit: number, offset: number): PageLocation {
    validatePaging(limit, offset);
    const list = [...this.locations.values()].sort((a, b) => a.id - b.id);
    const page = paginate(list, limit, offset);
    return { ...page, items: page.items.map((loc) => this.materializeLocation(loc)) };
  }

  locationTree(): LocationNode[] {
    const byParent = new Map<number | null, Location[]>();
    for (const loc of this.locations.values()) {
      const bucket = byParent.get(loc.parent_id) ?? [];
      bucket.push(loc);
      byParent.set(loc.parent_id, bucket);
    }
    const build = (parentId: number | null): LocationNode[] =>
      (byParent.get(parentId) ?? [])
        .slice()
        .sort(byName)
        .map((loc) => ({
          id: loc.id,
          name: loc.name,
          children: build(loc.id),
        }));
    return build(null);
  }

  getLocation(id: number): Location {
    const loc = this.locations.get(id);
    if (!loc) {
      throw new ApiError(404, 'not_found', `location ${id} does not exist`);
    }
    return this.materializeLocation(loc);
  }

  createLocation(draft: LocationDraft): Location {
    const name = validateName(draft.name, 'name');
    const description = validateDescription(draft.description ?? '');
    const parentId = draft.parent_id ?? null;
    if (parentId !== null) {
      if (!this.locations.has(parentId)) {
        throw new ApiError(404, 'not_found', `location ${parentId} does not exist`);
      }
      if (this.locationDepth(parentId) + 1 > MAX_LOCATION_DEPTH) {
        throw new ApiError(
          422,
          'validation',
          `locations can be nested at most ${MAX_LOCATION_DEPTH} levels deep`,
        );
      }
    }
    const definitions = this.entityFields('location');
    const extra: Record<string, unknown> = {};
    if (draft.extra !== undefined) {
      for (const [key, value] of Object.entries(draft.extra)) {
        const def = requireDefinedField(definitions, key);
        validateFieldValue(def, value);
        extra[key] = clone(value);
      }
    }
    for (const def of definitions) {
      if (!(def.key in extra) && def.default_value !== null && def.default_value !== undefined) {
        extra[def.key] = defaultOf(def);
      }
    }
    const now = new Date().toISOString();
    const loc: Location = {
      id: this.nextLocationId++,
      name,
      parent_id: parentId,
      description,
      extra,
      primary_image_id: null,
      created_at: now,
      updated_at: now,
    };
    this.locations.set(loc.id, loc);
    return this.materializeLocation(loc);
  }

  patchLocation(id: number, patch: LocationPatch): Location {
    const existing = this.locations.get(id);
    if (!existing) {
      throw new ApiError(404, 'not_found', `location ${id} does not exist`);
    }
    const next: Location = clone(existing);
    if (patch.name !== undefined) {
      next.name = validateName(patch.name, 'name');
    }
    if (patch.description !== undefined) {
      next.description = validateDescription(patch.description);
    }
    if ('parent_id' in patch && patch.parent_id !== undefined) {
      const parentId = patch.parent_id;
      if (parentId !== null) {
        if (!this.locations.has(parentId)) {
          throw new ApiError(404, 'not_found', `location ${parentId} does not exist`);
        }
        if (parentId === id || this.descendantIds(id).has(parentId)) {
          throw new ApiError(422, 'validation', 'a location cannot be placed inside itself');
        }
        const subtreeHeight = this.subtreeHeight(id);
        if (this.locationDepth(parentId) + subtreeHeight > MAX_LOCATION_DEPTH) {
          throw new ApiError(
            422,
            'validation',
            `locations can be nested at most ${MAX_LOCATION_DEPTH} levels deep`,
          );
        }
      }
      next.parent_id = parentId;
    }
    if (patch.extra !== undefined) {
      const definitions = this.entityFields('location');
      for (const [key, value] of Object.entries(patch.extra)) {
        const def = requireDefinedField(definitions, key);
        if (value === null) {
          delete next.extra[key];
        } else {
          validateFieldValue(def, value);
          next.extra[key] = clone(value);
        }
      }
    }
    next.updated_at = new Date().toISOString();
    this.locations.set(id, next);
    return this.materializeLocation(next);
  }

  deleteLocation(id: number, mode: DeleteLocationMode, target?: number): void {
    const existing = this.locations.get(id);
    if (!existing) {
      throw new ApiError(404, 'not_found', `location ${id} does not exist`);
    }
    const directItems = [...this.items.values()].filter((item) => item.location_id === id);
    const directChildren = [...this.locations.values()].filter((loc) => loc.parent_id === id);

    if (mode === 'refuse_if_not_empty') {
      if (directItems.length > 0 || directChildren.length > 0) {
        const parts: string[] = [];
        if (directItems.length > 0) {
          parts.push(`${directItems.length} ${directItems.length === 1 ? 'item' : 'items'}`);
        }
        if (directChildren.length > 0) {
          parts.push(
            `${directChildren.length} ${directChildren.length === 1 ? 'location' : 'locations'}`,
          );
        }
        throw new ApiError(409, 'not_empty', `location contains ${parts.join(' and ')}`);
      }
    } else if (mode === 'unlink') {
      const now = new Date().toISOString();
      for (const item of directItems) {
        item.location_id = null;
        item.updated_at = now;
      }
      for (const child of directChildren) {
        child.parent_id = existing.parent_id;
        child.updated_at = now;
      }
    } else if (mode === 'reassign_to') {
      if (target === undefined) {
        throw new ApiError(422, 'validation', 'target location is required for reassign_to');
      }
      if (!this.locations.has(target)) {
        throw new ApiError(404, 'not_found', `target location ${target} does not exist`);
      }
      if (target === id || this.descendantIds(id).has(target)) {
        throw new ApiError(
          422,
          'validation',
          'cannot move contents into the deleted location or one inside it',
        );
      }
      const targetDepth = this.locationDepth(target);
      for (const child of directChildren) {
        if (targetDepth + this.subtreeHeight(child.id) > MAX_LOCATION_DEPTH) {
          throw new ApiError(
            422,
            'validation',
            `locations can be nested at most ${MAX_LOCATION_DEPTH} levels deep`,
          );
        }
      }
      const now = new Date().toISOString();
      for (const item of directItems) {
        item.location_id = target;
        item.updated_at = now;
      }
      for (const child of directChildren) {
        child.parent_id = target;
        child.updated_at = now;
      }
    } else {
      throw new ApiError(422, 'validation', `invalid delete mode '${String(mode)}'`);
    }

    this.locations.delete(id);
    this.deleteEntityAttachments('location', id);
    this.deleteEntityComments('location', id);
  }

  listTags(limit: number, offset: number): PageTag {
    validatePaging(limit, offset);
    const list = [...this.tags.values()].sort(byName);
    return paginate(list, limit, offset);
  }

  itemRanges(options?: FieldValueQueryOptions): ItemRanges {
    const matching = this.matchingItems(options);
    const span = <T extends number | string>(values: T[]): { low: T; high: T } | null => {
      const [first, ...rest] = values;
      if (first === undefined) {
        return null;
      }
      return {
        low: rest.reduce((low, value) => (value < low ? value : low), first),
        high: rest.reduce((high, value) => (value > high ? value : high), first),
      };
    };
    return {
      quantity: span(matching.map((item) => item.quantity)),
      created_at: span(matching.map((item) => item.created_at)),
      updated_at: span(matching.map((item) => item.updated_at)),
    };
  }

  listTagCounts(options?: FieldValueQueryOptions): TagCount[] {
    const matching = this.matchingItems(options);

    const counts = new Map<number, number>();
    for (const item of matching) {
      const tagIds = this.itemTags.get(item.id);
      if (!tagIds) {
        continue;
      }
      for (const tagId of tagIds) {
        if (this.tags.has(tagId)) {
          counts.set(tagId, (counts.get(tagId) ?? 0) + 1);
        }
      }
    }

    return [...counts.entries()]
      .map(([id, count]) => {
        const tag = this.tags.get(id)!;
        return { id: tag.id, name: tag.name, count };
      })
      .sort((a, b) => b.count - a.count || compareValueOrder(a.name, b.name));
  }

  getTag(id: number): Tag {
    const tag = this.tags.get(id);
    if (!tag) {
      throw new ApiError(404, 'not_found', `tag ${id} does not exist`);
    }
    return clone(tag);
  }

  createTag(draft: TagDraft): Tag {
    const name = validateName(draft.name, 'name');
    this.assertUniqueTagName(name);
    const tag: Tag = { id: this.nextTagId++, name };
    this.tags.set(tag.id, tag);
    return clone(tag);
  }

  renameTag(id: number, draft: TagDraft): Tag {
    const existing = this.tags.get(id);
    if (!existing) {
      throw new ApiError(404, 'not_found', `tag ${id} does not exist`);
    }
    const name = validateName(draft.name, 'name');
    this.assertUniqueTagName(name, id);
    const next: Tag = { id, name };
    this.tags.set(id, next);
    return clone(next);
  }

  deleteTag(id: number): void {
    if (!this.tags.has(id)) {
      throw new ApiError(404, 'not_found', `tag ${id} does not exist`);
    }
    this.tags.delete(id);
    for (const set of this.itemTags.values()) {
      set.delete(id);
    }
  }

  listFields(entityType: EntityType): FieldDefinition[] {
    return this.entityFields(entityType).map(clone);
  }

  getField(entityType: EntityType, key: string): FieldDefinition {
    validateFieldKey(key);
    const found = this.fields.find((f) => f.entity_type === entityType && f.key === key);
    if (!found) {
      throw new ApiError(404, 'not_found', `field '${key}' does not exist`);
    }
    return clone(found);
  }

  listFieldValues(
    entityType: EntityType,
    key: string,
    options?: FieldValueQueryOptions,
  ): FieldValueCount[] {
    validateFieldKey(key);
    if (entityType === 'location' && options !== undefined) {
      throw new ApiError(422, 'validation', 'filters apply only to item fields');
    }
    if (options?.q !== undefined && [...options.q].length > 100) {
      throw new ApiError(422, 'validation', 'query is too long');
    }
    const found = this.fields.find((f) => f.entity_type === entityType && f.key === key);
    if (!found) {
      throw new ApiError(404, 'not_found', `field '${key}' does not exist`);
    }

    let extras: Record<string, unknown>[];
    if (entityType === 'location') {
      extras = [...this.locations.values()].map((loc) => loc.extra);
    } else {
      extras = this.matchingItems(options).map((item) => item.extra);
    }

    const counts = new Map<string, number>();
    for (const extra of extras) {
      if (!Object.hasOwn(extra, key)) {
        continue;
      }
      const raw = extra[key];
      if (raw === undefined || raw === null) {
        continue;
      }
      const seen = new Set<string>();
      const entries = Array.isArray(raw) ? raw : [raw];
      for (const entry of entries) {
        if (entry === undefined || entry === null) {
          continue;
        }
        const text = String(entry);
        if (text.trim() === '' || seen.has(text)) {
          continue;
        }
        seen.add(text);
        counts.set(text, (counts.get(text) ?? 0) + 1);
      }
    }

    return [...counts.entries()]
      .map(([value, count]) => ({ value, count }))
      .sort((a, b) => b.count - a.count || compareValueOrder(a.value, b.value));
  }

  private matchingItems(options?: FieldValueQueryOptions): Item[] {
    if (options?.q !== undefined && [...options.q].length > 100) {
      throw new ApiError(422, 'validation', 'query is too long');
    }
    const filtered = this.filterItems({
      ...options,
      location: options?.location,
      nested: options?.nested,
      tags: options?.tags ?? [],
      tagMode: options?.tagMode,
      fields: options?.fields ?? [],
      fieldMin: options?.fieldMin,
      fieldMax: options?.fieldMax,
      archived: options?.archived ?? 'exclude',
    });
    if (options?.q === undefined) {
      return filtered;
    }
    const tokens = searchTokens(options.q);
    if (tokens.length === 0) {
      return [];
    }
    return filtered.filter((item) => this.scoreItem(item, tokens) > 0);
  }

  createField(entityType: EntityType, key: string, draft: FieldDraft): FieldDefinition {
    validateFieldKey(key);
    const existing = this.entityFields(entityType);
    if (existing.length >= MAX_FIELDS_PER_ENTITY) {
      throw new ApiError(
        422,
        'validation',
        `at most ${MAX_FIELDS_PER_ENTITY} fields are allowed per entity type`,
      );
    }
    if (existing.some((f) => f.key === key)) {
      throw new ApiError(409, 'conflict', `field '${key}' already exists`);
    }
    const normalized = validateFieldDraft(draft);
    const definition: FieldDefinition = {
      entity_type: entityType,
      key,
      ...normalized,
    };
    this.fields.push(definition);
    return clone(definition);
  }

  updateField(entityType: EntityType, key: string, draft: FieldDraft): FieldDefinition {
    validateFieldKey(key);
    const index = this.fields.findIndex((f) => f.entity_type === entityType && f.key === key);
    if (index === -1) {
      throw new ApiError(404, 'not_found', `field '${key}' does not exist`);
    }
    const normalized = validateFieldDraft(draft);
    const candidate: FieldDefinition = {
      entity_type: entityType,
      key,
      ...normalized,
    };
    const records =
      entityType === 'item' ? [...this.items.values()] : [...this.locations.values()];
    for (const record of records) {
      if (key in record.extra) {
        try {
          validateFieldValue(candidate, record.extra[key]);
        } catch {
          throw new ApiError(
            409,
            'conflict',
            `existing values on ${entityType}s do not fit the updated field '${key}'`,
          );
        }
      }
    }
    this.fields[index] = candidate;
    return clone(candidate);
  }

  deleteField(entityType: EntityType, key: string, mode: DeleteFieldMode): FieldDeletion {
    validateFieldKey(key);
    if (mode !== 'refuse_if_used' && mode !== 'discard_values') {
      throw new ApiError(422, 'validation', `invalid delete mode '${String(mode)}'`);
    }
    const index = this.fields.findIndex((f) => f.entity_type === entityType && f.key === key);
    if (index === -1) {
      throw new ApiError(404, 'not_found', `field '${key}' does not exist`);
    }
    const records =
      entityType === 'item' ? [...this.items.values()] : [...this.locations.values()];
    const withValue = records.filter((record) => key in record.extra);
    if (withValue.length > 0 && mode !== 'discard_values') {
      const noun = withValue.length === 1 ? entityType : `${entityType}s`;
      throw new ApiError(
        409,
        'field_has_values',
        `field '${key}' is set on ${withValue.length} ${noun}`,
      );
    }
    for (const record of withValue) {
      delete record.extra[key];
    }
    this.fields.splice(index, 1);
    return { discarded: withValue.length };
  }

  reorderFields(entityType: EntityType, order: FieldOrder): FieldDefinition[] {
    const current = this.entityFields(entityType);
    const seen = new Set<string>();
    for (const key of order.keys) {
      if (seen.has(key)) {
        throw new ApiError(409, 'conflict', `field '${key}' is listed more than once`);
      }
      seen.add(key);
    }
    if (seen.size !== current.length || current.some((f) => !seen.has(f.key))) {
      throw new ApiError(409, 'conflict', 'order must list every field of this entity type once');
    }
    const rank = new Map(order.keys.map((key, index) => [key, index]));
    for (const field of this.fields) {
      if (field.entity_type === entityType) {
        field.sort_order = rank.get(field.key) ?? 0;
      }
    }
    return this.listFields(entityType);
  }

  applyFieldPreset(preset: FieldPreset): FieldDefinition[] {
    const definitions = PRESET_DEFINITIONS[preset];
    if (!definitions) {
      throw new ApiError(422, 'validation', `unknown field preset '${String(preset)}'`);
    }
    const existing = this.entityFields('item');
    if (existing.length + definitions.length > MAX_FIELDS_PER_ENTITY) {
      throw new ApiError(
        422,
        'validation',
        `at most ${MAX_FIELDS_PER_ENTITY} fields are allowed per entity type`,
      );
    }
    const existingKeys = new Set(existing.map((f) => f.key));
    const conflict = definitions.find((f) => existingKeys.has(f.key));
    if (conflict) {
      throw new ApiError(409, 'conflict', `field '${conflict.key}' already exists`);
    }
    const nextOrder =
      existing.length === 0 ? 0 : Math.max(...existing.map((f) => f.sort_order)) + 1;
    const added: FieldDefinition[] = definitions.map((def, offset) => ({
      ...clone(def),
      sort_order: nextOrder + offset,
    }));
    this.fields.push(...added);
    return added.map(clone);
  }

  listAttachments(
    entityType: EntityType,
    entityId: number,
    limit: number,
    offset: number,
  ): PageAttachment {
    validatePaging(limit, offset);
    this.assertEntityExists(entityType, entityId);
    const list = [...this.attachments.values()]
      .filter((att) => att.entity_type === entityType && att.entity_id === entityId)
      .sort((a, b) => a.id - b.id);
    return paginate(list, limit, offset);
  }

  getAttachment(id: number): Attachment {
    const att = this.attachments.get(id);
    if (!att) {
      throw new ApiError(404, 'not_found', `attachment ${id} does not exist`);
    }
    return clone(att);
  }

  async uploadAttachment(
    entityType: EntityType,
    entityId: number,
    filename: string,
    mimeType: string,
    body: Blob,
  ): Promise<Attachment> {
    const startGen = this.generation;
    this.assertEntityExists(entityType, entityId);
    const cleanName = validateFilename(filename);
    const cleanMime = mimeType.trim() === '' || mimeType === '*/*' ? 'application/octet-stream' : mimeType.trim();
    const essence = cleanMime.replace(/;.*/s, '').trim().toLowerCase();
    const safeBlobType = INLINE_BLOB_TYPES.has(essence) ? essence : 'application/octet-stream';
    const safeBlob = body.slice(0, body.size, safeBlobType);
    const sha256 = await sha256Hex(body);

    if (this.generation !== startGen) {
      throw new ApiError(409, 'conflict', 'demo store was reset during upload');
    }
    this.assertEntityExists(entityType, entityId);

    const id = this.nextAttachmentId++;
    const url =
      typeof URL.createObjectURL === 'function' ? URL.createObjectURL(safeBlob) : `demo-blob:${id}`;
    setDemoAttachmentUrl(id, url);
    this.attachmentBlobs.set(id, safeBlob);

    const attachment: Attachment = {
      id,
      entity_type: entityType,
      entity_id: entityId,
      filename: cleanName,
      mime_type: cleanMime,
      sha256,
      size_bytes: body.size,
      created_at: new Date().toISOString(),
    };
    this.attachments.set(id, attachment);
    return clone(attachment);
  }

  /** Validates inputs as the server does, returning the original image at every size (no encoder in demo). */
  async getThumbnail(id: number, size?: string): Promise<Blob> {
    if (size !== undefined && !VALID_THUMBNAIL_SIZES.has(size)) {
      throw new ApiError(400, 'invalid_request', `invalid thumbnail size '${size}'`);
    }
    const att = this.attachments.get(id);
    if (!att) {
      throw new ApiError(404, 'not_found', `attachment ${id} does not exist`);
    }
    if (!isInlineImageMime(att.mime_type)) {
      throw new ApiError(422, 'not_an_image', 'attachment is not a supported image');
    }
    const uploaded = this.attachmentBlobs.get(id);
    if (uploaded) {
      return uploaded;
    }
    const response = await fetch(demoAttachmentUrl(id));
    if (!response.ok) {
      throw new ApiError(500, 'demo_asset_unavailable', 'could not load demo attachment');
    }
    return response.blob();
  }

  deleteAttachment(id: number): void {
    if (!this.attachments.has(id)) {
      throw new ApiError(404, 'not_found', `attachment ${id} does not exist`);
    }
    this.attachments.delete(id);
    this.attachmentBlobs.delete(id);
    this.picturePositions.delete(id);
    deleteDemoAttachmentUrl(id);
  }

  listComments(
    entityType: EntityType,
    entityId: number,
    limit: number,
    offset: number,
  ): PageComment {
    validatePaging(limit, offset);
    this.assertEntityExists(entityType, entityId);
    const list = [...this.comments.values()]
      .filter((comment) => comment.entity_type === entityType && comment.entity_id === entityId)
      .sort((a, b) => a.id - b.id);
    return paginate(list, limit, offset);
  }

  getComment(id: number): Comment {
    const comment = this.comments.get(id);
    if (!comment) {
      throw new ApiError(404, 'not_found', `comment ${id} does not exist`);
    }
    return clone(comment);
  }

  createComment(entityType: EntityType, entityId: number, draft: CommentDraft): Comment {
    this.assertEntityExists(entityType, entityId);
    const body = validateCommentBody(draft.body);
    const now = new Date().toISOString();
    const comment: Comment = {
      id: this.nextCommentId++,
      entity_type: entityType,
      entity_id: entityId,
      body,
      created_at: now,
      updated_at: now,
      author: { ...demoAuthor },
    };
    this.comments.set(comment.id, comment);
    return clone(comment);
  }

  editComment(id: number, draft: CommentDraft): Comment {
    const existing = this.comments.get(id);
    if (!existing) {
      throw new ApiError(404, 'not_found', `comment ${id} does not exist`);
    }
    const body = validateCommentBody(draft.body);
    if (body === existing.body) {
      return clone(existing);
    }
    const next: Comment = {
      ...clone(existing),
      body,
      updated_at: new Date().toISOString(),
    };
    this.comments.set(id, next);
    return clone(next);
  }

  deleteComment(id: number): void {
    if (!this.comments.has(id)) {
      throw new ApiError(404, 'not_found', `comment ${id} does not exist`);
    }
    this.comments.delete(id);
  }

  listApiKeys(): ApiKey[] {
    return [...this.apiKeys.values()].map(clone).sort(byName);
  }

  createApiKey(request: ApiKeyRequest): NewApiKey {
    const name = validateName(request.name, 'name');
    if (!VALID_SCOPES.includes(request.scope)) {
      throw new ApiError(422, 'validation', `unknown scope '${String(request.scope)}'`);
    }
    if (typeof request.password !== 'string' || request.password === '') {
      throw new ApiError(401, 'wrong_password', 'Enter any password to create a demo API key.');
    }
    const lower = name.toLowerCase();
    for (const existing of this.apiKeys.values()) {
      if (existing.name.toLowerCase() === lower) {
        throw new ApiError(409, 'conflict', `an API key named '${name}' already exists`);
      }
    }
    const key: ApiKey = {
      id: this.nextApiKeyId++,
      name,
      scope: request.scope,
      created_at: new Date().toISOString(),
    };
    this.apiKeys.set(key.id, key);
    return {
      key: clone(key),
      token: `pinv_${randomHex(32)}`,
    };
  }

  revokeApiKey(id: number): void {
    if (!this.apiKeys.has(id)) {
      throw new ApiError(404, 'not_found', `API key ${id} does not exist`);
    }
    this.apiKeys.delete(id);
  }

  private filterItems(options: FieldValueQueryOptions): Item[] {
    if (options.nested !== undefined && options.location === undefined) {
      throw new ApiError(422, 'validation', 'nested requires location');
    }
    if (options.tags.length > 20 || options.fields.length > 20) {
      throw new ApiError(422, 'validation', 'at most 20 tags and 20 fields can be filtered');
    }

    let allowedLocations: Set<number> | null = null;
    if (options.location !== undefined) {
      if (!this.locations.has(options.location)) {
        throw new ApiError(404, 'not_found', `location ${options.location} does not exist`);
      }
      allowedLocations = options.nested
        ? new Set([options.location, ...this.descendantIds(options.location)])
        : new Set([options.location]);
    }

    for (const tagId of options.tags) {
      if (!this.tags.has(tagId)) {
        throw new ApiError(404, 'not_found', `tag ${tagId} does not exist`);
      }
    }

    const definitions = this.entityFields('item');
    const fieldGroups = new Map<string, { def: FieldDefinition; expected: unknown[] }>();
    for (const raw of options.fields) {
      const separator = raw.indexOf('=');
      if (separator <= 0) {
        throw new ApiError(422, 'validation', `field filter '${raw}' must be key=value`);
      }
      const key = raw.slice(0, separator);
      const rawValue = raw.slice(separator + 1);
      const def = requireDefinedField(definitions, key);
      const parsed = parseFilterValue(def, rawValue);
      validateSingleFilterValue(def, parsed);
      const group = fieldGroups.get(def.key);
      if (group) {
        group.expected.push(parsed);
      } else {
        fieldGroups.set(def.key, { def, expected: [parsed] });
      }
    }

    const readBounds = (raws: string[] = []) => {
      if (raws.length > 20) {
        throw new ApiError(422, 'validation', 'at most 20 bounds can be filtered');
      }
      return raws.map((raw) => parseFieldBound(definitions, raw));
    };
    const minimums = readBounds(options.fieldMin);
    const maximums = readBounds(options.fieldMax);

    const meetsProperties = propertyFilter(options);

    const matches: Item[] = [];
    for (const item of this.items.values()) {
      if (!meetsProperties(item)) {
        continue;
      }
      if (options.archived === 'exclude' && item.archived) {
        continue;
      }
      if (options.archived === 'only' && !item.archived) {
        continue;
      }
      if (allowedLocations !== null) {
        if (item.location_id === null || !allowedLocations.has(item.location_id)) {
          continue;
        }
      }
      if (options.tags.length > 0) {
        const tagSet = this.itemTags.get(item.id);
        const matchedTags =
          tagSet !== undefined &&
          (options.tagMode === 'any'
            ? options.tags.some((tagId) => tagSet.has(tagId))
            : options.tags.every((tagId) => tagSet.has(tagId)));
        if (!matchedTags) {
          continue;
        }
      }
      let fieldsMatch = true;
      for (const { def, expected } of fieldGroups.values()) {
        if (!expected.some((value) => matchesFieldFilter(def, item.extra[def.key], value))) {
          fieldsMatch = false;
          break;
        }
      }
      if (!fieldsMatch) {
        continue;
      }
      const meets = (bound: FieldBound, holds: (value: number, bound: number) => boolean) => {
        const value = item.extra[bound.key];
        // A date field holds days, which compare as their numbers.
        const held = typeof value === 'string' ? dayNumber(value) : value;
        return typeof held === 'number' && holds(held, bound.number);
      };
      if (
        !minimums.every((minimum) => meets(minimum, (value, bound) => value >= bound)) ||
        !maximums.every((maximum) => meets(maximum, (value, bound) => value <= bound))
      ) {
        continue;
      }
      matches.push(item);
    }
    return matches;
  }

  private scoreItem(item: Item, tokens: string[]): number {
    const name = item.name.toLowerCase();
    const description = item.description.toLowerCase();
    const tagNames = [...(this.itemTags.get(item.id) ?? [])]
      .map((tagId) => this.tags.get(tagId)?.name.toLowerCase() ?? '')
      .join(' ');
    const extraText = Object.values(item.extra)
      .flatMap((value) => (Array.isArray(value) ? value : [value]))
      .map((value) => String(value).toLowerCase())
      .join(' ');
    const commentText = [...this.comments.values()]
      .filter((comment) => comment.entity_type === 'item' && comment.entity_id === item.id)
      .map((comment) => comment.body.toLowerCase())
      .join(' ');

    let totalScore = 0;
    for (const token of tokens) {
      let tokenScore = 0;
      if (startsAWord(name, token)) {
        tokenScore += 4;
      }
      if (startsAWord(tagNames, token)) {
        tokenScore += 3;
      }
      if (startsAWord(extraText, token)) {
        tokenScore += 2;
      }
      if (startsAWord(description, token) || startsAWord(commentText, token)) {
        tokenScore += 1;
      }
      if (tokenScore === 0) {
        return 0;
      }
      totalScore += tokenScore;
    }
    return totalScore;
  }

  private entityFields(entityType: EntityType): FieldDefinition[] {
    return this.fields
      .filter((f) => f.entity_type === entityType)
      .sort((a, b) => a.sort_order - b.sort_order || a.key.localeCompare(b.key));
  }

  private assertEntityExists(entityType: EntityType, id: number): void {
    const exists = entityType === 'item' ? this.items.has(id) : this.locations.has(id);
    if (!exists) {
      throw new ApiError(404, 'not_found', `${entityType} ${id} does not exist`);
    }
  }

  private assertUniqueTagName(name: string, ignoreId?: number): void {
    const lower = name.toLowerCase();
    for (const tag of this.tags.values()) {
      if (tag.id !== ignoreId && tag.name.toLowerCase() === lower) {
        throw new ApiError(409, 'conflict', `tag '${name}' already exists`);
      }
    }
  }

  private deleteEntityAttachments(entityType: EntityType, entityId: number): void {
    for (const [id, att] of [...this.attachments.entries()]) {
      if (att.entity_type === entityType && att.entity_id === entityId) {
        this.attachments.delete(id);
        this.attachmentBlobs.delete(id);
        deleteDemoAttachmentUrl(id);
      }
    }
  }

  private primaryImageIdFor(entityType: EntityType, entityId: number): number | null {
    let firstId: number | null = null;
    for (const att of this.attachments.values()) {
      if (
        att.entity_type === entityType &&
        att.entity_id === entityId &&
        isInlineImageMime(att.mime_type)
      ) {
        if (firstId === null || att.id < firstId) {
          firstId = att.id;
        }
      }
    }
    return firstId;
  }

  private validatePictureOrder(itemId: number, order: number[]): void {
    if (order.length > MAX_ORDERED_PICTURES) {
      throw new ApiError(422, 'validation', `at most ${MAX_ORDERED_PICTURES} pictures can be put in order`);
    }
    if (new Set(order).size !== order.length) {
      throw new ApiError(422, 'validation', 'an attachment is in the picture order twice');
    }
    for (const attachmentId of order) {
      const att = this.attachments.get(attachmentId);
      if (att?.entity_type !== 'item' || att.entity_id !== itemId || !isInlineImageMime(att.mime_type)) {
        throw notAnItemImage(attachmentId);
      }
    }
  }

  private orderPictures(itemId: number, order: number[]): void {
    for (const att of this.attachments.values()) {
      if (att.entity_type === 'item' && att.entity_id === itemId) {
        this.picturePositions.delete(att.id);
      }
    }
    order.forEach((attachmentId, position) => this.picturePositions.set(attachmentId, position));
  }

  private imageIdsFor(itemId: number): number[] {
    const position = (id: number) => this.picturePositions.get(id) ?? Number.MAX_SAFE_INTEGER;
    return [...this.attachments.values()]
      .filter(
        (att) =>
          att.entity_type === 'item' && att.entity_id === itemId && isInlineImageMime(att.mime_type),
      )
      .map((att) => att.id)
      .sort((a, b) => position(a) - position(b) || a - b)
      .slice(0, MAX_ORDERED_PICTURES);
  }

  private materializeItem(item: Item): Item {
    const copy = clone(item);
    copy.image_ids = this.imageIdsFor(item.id);
    copy.primary_image_id = copy.image_ids[0] ?? null;
    return copy;
  }

  private materializeLocation(location: Location): Location {
    const copy = clone(location);
    copy.primary_image_id = this.primaryImageIdFor('location', location.id);
    return copy;
  }

  private deleteEntityComments(entityType: EntityType, entityId: number): void {
    for (const [id, comment] of [...this.comments.entries()]) {
      if (comment.entity_type === entityType && comment.entity_id === entityId) {
        this.comments.delete(id);
      }
    }
  }

  private descendantIds(rootId: number): Set<number> {
    const descendants = new Set<number>();
    const queue = [rootId];
    while (queue.length > 0) {
      const current = queue.shift()!;
      for (const loc of this.locations.values()) {
        if (loc.parent_id === current && !descendants.has(loc.id)) {
          descendants.add(loc.id);
          queue.push(loc.id);
        }
      }
    }
    return descendants;
  }

  private locationDepth(id: number): number {
    let depth = 0;
    let current: number | null = id;
    while (current !== null && depth <= MAX_LOCATION_DEPTH) {
      depth += 1;
      current = this.locations.get(current)?.parent_id ?? null;
    }
    return depth;
  }

  private subtreeHeight(id: number): number {
    let maxChild = 0;
    for (const loc of this.locations.values()) {
      if (loc.parent_id === id) {
        maxChild = Math.max(maxChild, this.subtreeHeight(loc.id));
      }
    }
    return 1 + maxChild;
  }
}

function paginate<T>(
  all: T[],
  limit: number,
  offset: number,
): { items: T[]; total: number; limit: number; offset: number } {
  return {
    items: all.slice(offset, offset + limit).map(clone),
    total: all.length,
    limit,
    offset,
  };
}

function validatePaging(limit: number, offset: number): void {
  if (!Number.isInteger(limit) || limit < 1 || limit > MAX_LIMIT) {
    throw new ApiError(422, 'validation', `limit must be between 1 and ${MAX_LIMIT}`);
  }
  if (!Number.isInteger(offset) || offset < 0) {
    throw new ApiError(422, 'validation', 'offset cannot be negative');
  }
}

function validateName(raw: string, label: string): string {
  if (typeof raw !== 'string') {
    throw new ApiError(422, 'validation', `${label} cannot be blank`);
  }
  const trimmed = raw.trim();
  if (trimmed === '') {
    throw new ApiError(422, 'validation', `${label} cannot be blank`);
  }
  if (trimmed.length > MAX_NAME_LEN) {
    throw new ApiError(422, 'validation', `${label} is at most ${MAX_NAME_LEN} characters`);
  }
  if (/[\r\n]/.test(trimmed)) {
    throw new ApiError(422, 'validation', `${label} must be a single line`);
  }
  return trimmed;
}

function validateDescription(raw: string): string {
  if (typeof raw !== 'string') {
    throw new ApiError(422, 'validation', 'description must be text');
  }
  if (raw.length > MAX_DESCRIPTION_LEN) {
    throw new ApiError(
      422,
      'validation',
      `description is at most ${MAX_DESCRIPTION_LEN} characters`,
    );
  }
  return raw;
}

function validateCommentBody(raw: string): string {
  if (typeof raw !== 'string') {
    throw new ApiError(422, 'validation', 'comment body cannot be empty');
  }
  const trimmed = raw.trim();
  if (trimmed === '') {
    throw new ApiError(422, 'validation', 'comment body cannot be empty');
  }
  if ([...trimmed].length > MAX_DESCRIPTION_LEN) {
    throw new ApiError(
      422,
      'validation',
      `comment exceeds maximum length of ${MAX_DESCRIPTION_LEN} characters`,
    );
  }
  return trimmed;
}

function notAnItemImage(attachmentId: number): ApiError {
  return new ApiError(422, 'validation', `attachment ${attachmentId} is not an image attached to this item`);
}

function validatePicture(id: string | null): string | null {
  if (id !== null && (typeof id !== 'string' || !PICTURE_ID_PATTERN.test(id))) {
    throw new ApiError(422, 'validation', `'${id}' is not a picture id`);
  }
  return id;
}

function validateQuantity(value: number): number {
  if (typeof value !== 'number' || !Number.isInteger(value)) {
    throw new ApiError(422, 'validation', 'quantity must be a whole number');
  }
  if (value < 0) {
    throw new ApiError(422, 'validation', `quantity cannot be negative (got ${value})`);
  }
  return value;
}

function validateFilename(raw: string): string {
  const trimmed = raw.trim();
  if (trimmed === '' || trimmed.length > MAX_NAME_LEN || /[/\\\r\n\0]/.test(trimmed)) {
    throw new ApiError(422, 'validation', 'filename is not valid');
  }
  if (BIDI_CONTROL_PATTERN.test(trimmed)) {
    throw new ApiError(422, 'validation', 'filename cannot hold text-reordering characters');
  }
  return trimmed;
}

function validateFieldKey(key: string): void {
  if (!FIELD_KEY_PATTERN.test(key)) {
    throw new ApiError(
      400,
      'invalid_request',
      'Invalid URL: field key must start with a lowercase letter and use only lowercase letters, digits and underscores',
    );
  }
}

function validateFieldDraft(draft: FieldDraft): Omit<FieldDefinition, 'entity_type' | 'key'> {
  const name = validateName(draft.name, 'name');
  const fieldType = draft.field_type;
  const rawUnit = draft.unit ?? null;
  let unit: string | null = null;
  if (rawUnit !== null) {
    if (fieldType !== 'integer' && fieldType !== 'float') {
      throw new ApiError(422, 'validation', 'unit is only allowed on number fields');
    }
    unit = validateName(rawUnit, 'unit');
  }

  const rawChoices = draft.choices ?? [];
  const multiChoice = draft.multi_choice ?? false;
  let choices: string[] = [];
  if (fieldType !== 'choice') {
    if (rawChoices.length > 0 || multiChoice) {
      throw new ApiError(422, 'validation', 'choices are only allowed on choice fields');
    }
  } else {
    if (rawChoices.length < 1 || rawChoices.length > MAX_CHOICES) {
      throw new ApiError(
        422,
        'validation',
        `choices must have between 1 and ${MAX_CHOICES} entries`,
      );
    }
    const seen = new Set<string>();
    choices = rawChoices.map((raw) => {
      const choice = validateName(raw, 'a choice');
      if (seen.has(choice)) {
        throw new ApiError(422, 'validation', 'a choice cannot appear more than once');
      }
      seen.add(choice);
      return choice;
    });
  }

  const defaultValue = draft.default_value === undefined ? null : draft.default_value;
  const candidate: FieldDefinition = {
    entity_type: 'item',
    key: 'default',
    name,
    field_type: fieldType,
    unit,
    default_value: defaultValue,
    choices,
    multi_choice: multiChoice,
    sort_order: draft.sort_order ?? 0,
  };
  const isToday = fieldType === 'date' && defaultValue === TODAY;
  if (defaultValue !== null && !isToday) {
    try {
      validateFieldValue(candidate, defaultValue);
    } catch {
      const orToday = fieldType === 'date' ? `, or ${TODAY}` : '';
      throw new ApiError(
        422,
        'validation',
        `default value must be ${expectedValue(candidate)}${orToday}`,
      );
    }
  }
  return {
    name,
    field_type: fieldType,
    unit,
    default_value: clone(defaultValue),
    choices,
    multi_choice: multiChoice,
    sort_order: draft.sort_order ?? 0,
  };
}

/** What a new record gets; the demo has no server, so today is the browser's. */
function defaultOf({ field_type, default_value }: FieldDefinition): unknown {
  return field_type === 'date' && default_value === TODAY ? localToday() : clone(default_value);
}

function requireDefinedField(definitions: FieldDefinition[], key: string): FieldDefinition {
  const def = definitions.find((f) => f.key === key);
  if (!def) {
    throw new ApiError(422, 'validation', `unknown field '${key}'`);
  }
  return def;
}

function validateFieldValue(def: FieldDefinition, value: unknown): void {
  if (!acceptsValue(def, value)) {
    throw new ApiError(422, 'validation', `field '${def.key}' must be ${expectedValue(def)}`);
  }
}

function validateSingleFilterValue(def: FieldDefinition, value: unknown): void {
  if (def.field_type === 'choice' && def.multi_choice) {
    if (typeof value === 'string' && def.choices.includes(value)) {
      return;
    }
    throw new ApiError(422, 'validation', `field '${def.key}' must be one of the field's choices`);
  }
  validateFieldValue(def, value);
}

function acceptsValue(def: FieldDefinition, value: unknown): boolean {
  switch (def.field_type) {
    case 'text':
      return typeof value === 'string' && value.trim() !== '' && value.length <= MAX_FIELD_VALUE_LEN;
    case 'integer':
      return typeof value === 'number' && Number.isInteger(value);
    case 'float':
      return typeof value === 'number' && Number.isFinite(value);
    case 'boolean':
      return typeof value === 'boolean';
    case 'date':
      return typeof value === 'string' && isValidDate(value);
    case 'url':
      return typeof value === 'string' && isValidWebUrl(value);
    case 'choice':
      if (def.multi_choice) {
        if (!Array.isArray(value) || value.length === 0) {
          return false;
        }
        const seen = new Set<string>();
        return value.every(
          (item) =>
            typeof item === 'string' &&
            def.choices.includes(item) &&
            !seen.has(item) &&
            (seen.add(item), true),
        );
      }
      return typeof value === 'string' && def.choices.includes(value);
  }
}

function expectedValue(def: FieldDefinition): string {
  switch (def.field_type) {
    case 'text':
      return `text that is not blank, of at most ${MAX_FIELD_VALUE_LEN} characters`;
    case 'integer':
      return 'a whole number that fits in 64 signed bits';
    case 'float':
      return 'a number';
    case 'boolean':
      return 'true or false';
    case 'date':
      return 'a calendar date as YYYY-MM-DD';
    case 'url':
      return `an absolute http or https URL of at most ${MAX_FIELD_VALUE_LEN} characters`;
    case 'choice':
      return def.multi_choice
        ? 'a non-empty list of distinct choices of the field'
        : "one of the field's choices";
  }
}

function isValidDate(raw: string): boolean {
  const match = DATE_PATTERN.exec(raw);
  if (!match) {
    return false;
  }
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  const date = new Date(Date.UTC(year, month - 1, day));
  return (
    date.getUTCFullYear() === year &&
    date.getUTCMonth() === month - 1 &&
    date.getUTCDate() === day
  );
}

function isValidWebUrl(raw: string): boolean {
  if (raw.length > MAX_FIELD_VALUE_LEN || /[\s\0-\x1f]/.test(raw)) {
    return false;
  }
  const match = /^(https?):\/\/([^/\\].*)$/i.exec(raw);
  if (!match) {
    return false;
  }
  try {
    new URL(raw);
    return true;
  } catch {
    return false;
  }
}

function parseFilterValue(def: FieldDefinition, raw: string): unknown {
  switch (def.field_type) {
    case 'integer':
      return /^-?\d+$/.test(raw) ? Number(raw) : raw;
    case 'float': {
      if (raw.trim() === '') {
        return raw;
      }
      const parsed = Number(raw);
      return Number.isFinite(parsed) ? parsed : raw;
    }
    case 'boolean':
      return raw === 'true' ? true : raw === 'false' ? false : raw;
    case 'text':
    case 'date':
    case 'url':
    case 'choice':
      return raw;
  }
}

function matchesFieldFilter(def: FieldDefinition, stored: unknown, expected: unknown): boolean {
  if (stored === undefined) {
    return false;
  }
  if (def.field_type === 'choice' && def.multi_choice) {
    return Array.isArray(stored) && stored.includes(expected);
  }
  return stored === expected;
}

interface FieldBound {
  key: string;
  number: number;
}

function parseFieldBound(definitions: FieldDefinition[], raw: string): FieldBound {
  const separator = raw.indexOf('=');
  if (separator <= 0) {
    throw new ApiError(422, 'validation', `field bound '${raw}' must be key=value`);
  }
  const def = requireDefinedField(definitions, raw.slice(0, separator));
  if (!isRangeField(def)) {
    throw new ApiError(422, 'validation', `field '${def.key}' holds no numbers or dates`);
  }
  const read = def.field_type === 'date' ? dayNumber : parseNumber;
  const number = read(raw.slice(separator + 1));
  if (number === undefined) {
    const expected = def.field_type === 'date' ? 'a date' : 'a number';
    throw new ApiError(422, 'validation', `field '${def.key}' must be ${expected}`);
  }
  return { key: def.key, number };
}

function byName(a: { name: string }, b: { name: string }): number {
  return a.name.localeCompare(b.name, undefined, { sensitivity: 'base' });
}

function compareValueOrder(a: string, b: string): number {
  const lowerA = a.toLowerCase();
  const lowerB = b.toLowerCase();
  if (lowerA !== lowerB) {
    return lowerA < lowerB ? -1 : 1;
  }
  return a === b ? 0 : a < b ? -1 : 1;
}

function maxId(ids: Iterable<number>): number {
  let max = 0;
  for (const id of ids) {
    if (id > max) {
      max = id;
    }
  }
  return max;
}

function clone<T>(value: T): T {
  return structuredClone(value);
}

function randomHex(bytes: number): string {
  const buf = new Uint8Array(bytes);
  crypto.getRandomValues(buf);
  return [...buf].map((b) => b.toString(16).padStart(2, '0')).join('');
}

async function sha256Hex(blob: Blob): Promise<string> {
  if (typeof crypto !== 'undefined' && crypto.subtle !== undefined) {
    const buffer = await blob.arrayBuffer();
    const digest = await crypto.subtle.digest('SHA-256', buffer);
    return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, '0')).join('');
  }
  return randomHex(32);
}

export const DEFAULT_PAGE_LIMIT = DEFAULT_LIMIT;

let singletonStore: DemoStore | null = null;

/** Returns the tab's active in-memory demo store, creating it on first use. */
export function getDemoStore(): DemoStore {
  if (singletonStore === null) {
    singletonStore = new DemoStore();
  }
  return singletonStore;
}

/** Resets the tab's in-memory demo store back to initial seed data and revokes object URLs. */
export function resetDemoStore(): void {
  getDemoStore().reset();
}

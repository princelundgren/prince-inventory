import type {
  ApiKeyRequest,
  CodesState,
  CommentDraft,
  DeleteFieldMode,
  DeleteLocationMode,
  EntityType,
  FieldDraft,
  FieldOrder,
  FilterButtons,
  HealthStatus,
  ItemDraft,
  ItemPatch,
  ListItemsArchived,
  ListItemsTagMode,
  LocationDraft,
  LocationPatch,
  Passkey,
  PersonSummary,
  PresetRequest,
  QuantityAdjustment,
  SessionState,
  TagDraft,
} from '../api/generated/model';
import { SignInState } from '../api/generated/model';
import { demoAuthor } from './seed';
import { ApiError } from '../api/request';
import pictures from '../../../pictures/index.json';
import {
  DEFAULT_PAGE_LIMIT,
  type DemoStore,
  type FieldValueQueryOptions,
  type PropertyOptions,
  getDemoStore,
} from './store';

const DEMO_DISABLED_MESSAGE =
  'This action requires a running PrinceInventory server and is disabled in demo mode.';

/** Dispatches a generated client request against the in-memory demo store. */
export async function handleDemoRequest<T>(
  url: string,
  init: RequestInit,
  store: DemoStore = getDemoStore(),
): Promise<T> {
  const method = (init.method ?? 'GET').toUpperCase();
  const parsed = new URL(url, 'http://demo.local');
  const path = parsed.pathname;
  const params = parsed.searchParams;

  // Health
  if (path === '/api/v1/health' && method === 'GET') {
    const status: HealthStatus = { status: 'ok', version: '0.4.0-demo' };
    return status as T;
  }

  if (path === '/api/v1/pictures' && method === 'GET') {
    return structuredClone(pictures) as T;
  }

  // Auth & Sign-in
  if (path === '/api/v1/auth/session' && method === 'GET') {
    const state: SessionState = {
      state: SignInState.signed_in,
      passkeys: false,
      name_needed: false,
      person: { id: demoAuthor.id, name: demoAuthor.name },
    };
    return state as T;
  }
  if (path === '/api/v1/auth/codes' && method === 'GET') {
    const codes: CodesState = { on: false, recovery_codes_left: 0 };
    return codes as T;
  }
  if (path === '/api/v1/auth/passkeys' && method === 'GET') {
    const passkeys: Passkey[] = [];
    return passkeys as T;
  }
  if (path === '/api/v1/people' && method === 'GET') {
    const people: PersonSummary[] = [{ id: demoAuthor.id, name: demoAuthor.name, joined: true }];
    return people as T;
  }
  if (path === '/api/v1/auth/me/filter-buttons') {
    if (method === 'GET') {
      return store.getFilterButtons() as T;
    }
    if (method === 'PUT') {
      return store.setFilterButtons(readJson<FilterButtons>(init)) as T;
    }
  }
  if (
    path.startsWith('/api/v1/auth/') ||
    path.startsWith('/api/v1/people') ||
    path === '/api/v1/export' ||
    path.startsWith('/api/v1/import/')
  ) {
    throw new ApiError(403, 'demo_disabled', DEMO_DISABLED_MESSAGE);
  }

  // API keys
  if (path === '/api/v1/api-keys') {
    if (method === 'GET') {
      return store.listApiKeys() as T;
    }
    if (method === 'POST') {
      return store.createApiKey(readJson<ApiKeyRequest>(init)) as T;
    }
  }
  const apiKeyMatch = /^\/api\/v1\/api-keys\/([^/]+)$/.exec(path);
  if (apiKeyMatch && method === 'DELETE') {
    store.revokeApiKey(readId(apiKeyMatch[1]!));
    return undefined as T;
  }

  // Search
  if (path === '/api/v1/search' && method === 'GET') {
    return store.searchItems(readItemQuery(params, true)) as T;
  }

  // Items
  if (path === '/api/v1/items') {
    if (method === 'GET') {
      return store.listItems(readItemQuery(params, false)) as T;
    }
    if (method === 'POST') {
      return store.createItem(readJson<ItemDraft>(init)) as T;
    }
  }
  if (path === '/api/v1/items/ranges' && method === 'GET') {
    return store.itemRanges(readFieldValuesQuery(params)) as T;
  }
  const itemCodeMatch = /^\/api\/v1\/items\/by-code\/([^/]+)$/.exec(path);
  if (itemCodeMatch && method === 'GET') {
    return store.getItemByCode(decodeSegment(itemCodeMatch[1]!)) as T;
  }
  const itemMatch = /^\/api\/v1\/items\/([^/]+)$/.exec(path);
  if (itemMatch) {
    const id = readId(itemMatch[1]!);
    if (method === 'GET') {
      return store.getItem(id) as T;
    }
    if (method === 'PATCH') {
      return store.patchItem(id, readJson<ItemPatch>(init)) as T;
    }
    if (method === 'DELETE') {
      store.deleteItem(id);
      return undefined as T;
    }
  }
  const itemAdjustMatch = /^\/api\/v1\/items\/([^/]+)\/adjust$/.exec(path);
  if (itemAdjustMatch && method === 'POST') {
    const id = readId(itemAdjustMatch[1]!);
    return store.adjustQuantity(id, readJson<QuantityAdjustment>(init)) as T;
  }
  const itemTagsMatch = /^\/api\/v1\/items\/([^/]+)\/tags$/.exec(path);
  if (itemTagsMatch && method === 'GET') {
    return store.listItemTags(readId(itemTagsMatch[1]!)) as T;
  }
  const itemTagMatch = /^\/api\/v1\/items\/([^/]+)\/tags\/([^/]+)$/.exec(path);
  if (itemTagMatch) {
    const id = readId(itemTagMatch[1]!);
    const tagId = readId(itemTagMatch[2]!);
    if (method === 'PUT') {
      store.addItemTag(id, tagId);
      return undefined as T;
    }
    if (method === 'DELETE') {
      store.removeItemTag(id, tagId);
      return undefined as T;
    }
  }
  const itemAttachmentsMatch = /^\/api\/v1\/items\/([^/]+)\/attachments$/.exec(path);
  if (itemAttachmentsMatch) {
    const id = readId(itemAttachmentsMatch[1]!);
    if (method === 'GET') {
      const { limit, offset } = readPaging(params);
      return store.listAttachments('item', id, limit, offset) as T;
    }
    if (method === 'POST') {
      return (await uploadFromInit(store, 'item', id, params, init)) as T;
    }
  }
  const itemCommentsMatch = /^\/api\/v1\/items\/([^/]+)\/comments$/.exec(path);
  if (itemCommentsMatch) {
    const id = readId(itemCommentsMatch[1]!);
    if (method === 'GET') {
      const { limit, offset } = readPaging(params);
      return store.listComments('item', id, limit, offset) as T;
    }
    if (method === 'POST') {
      return store.createComment('item', id, readJson<CommentDraft>(init)) as T;
    }
  }

  // Locations
  if (path === '/api/v1/locations') {
    if (method === 'GET') {
      const { limit, offset } = readPaging(params);
      return store.listLocations(limit, offset) as T;
    }
    if (method === 'POST') {
      return store.createLocation(readJson<LocationDraft>(init)) as T;
    }
  }
  if (path === '/api/v1/locations/tree' && method === 'GET') {
    return store.locationTree() as T;
  }
  const locationMatch = /^\/api\/v1\/locations\/([^/]+)$/.exec(path);
  if (locationMatch) {
    const id = readId(locationMatch[1]!);
    if (method === 'GET') {
      return store.getLocation(id) as T;
    }
    if (method === 'PATCH') {
      return store.patchLocation(id, readJson<LocationPatch>(init)) as T;
    }
    if (method === 'DELETE') {
      const mode = (params.get('mode') ?? 'refuse_if_not_empty') as DeleteLocationMode;
      const targetRaw = params.get('target');
      const target = targetRaw === null ? undefined : readId(targetRaw);
      store.deleteLocation(id, mode, target);
      return undefined as T;
    }
  }
  const locationAttachmentsMatch = /^\/api\/v1\/locations\/([^/]+)\/attachments$/.exec(path);
  if (locationAttachmentsMatch) {
    const id = readId(locationAttachmentsMatch[1]!);
    if (method === 'GET') {
      const { limit, offset } = readPaging(params);
      return store.listAttachments('location', id, limit, offset) as T;
    }
    if (method === 'POST') {
      return (await uploadFromInit(store, 'location', id, params, init)) as T;
    }
  }
  const locationCommentsMatch = /^\/api\/v1\/locations\/([^/]+)\/comments$/.exec(path);
  if (locationCommentsMatch) {
    const id = readId(locationCommentsMatch[1]!);
    if (method === 'GET') {
      const { limit, offset } = readPaging(params);
      return store.listComments('location', id, limit, offset) as T;
    }
    if (method === 'POST') {
      return store.createComment('location', id, readJson<CommentDraft>(init)) as T;
    }
  }

  // Attachments
  const attachmentThumbnailMatch = /^\/api\/v1\/attachments\/([^/]+)\/thumbnail$/.exec(path);
  if (attachmentThumbnailMatch && method === 'GET') {
    const id = readId(attachmentThumbnailMatch[1]!);
    for (const key of params.keys()) {
      if (key !== 'size') {
        throw new ApiError(400, 'invalid_request', `unknown query parameter '${key}'`);
      }
    }
    const size = params.get('size') ?? undefined;
    return (await store.getThumbnail(id, size)) as T;
  }
  const attachmentMatch = /^\/api\/v1\/attachments\/([^/]+)$/.exec(path);
  if (attachmentMatch) {
    const id = readId(attachmentMatch[1]!);
    if (method === 'GET') {
      return store.getAttachment(id) as T;
    }
    if (method === 'DELETE') {
      store.deleteAttachment(id);
      return undefined as T;
    }
  }

  // Comments
  const commentMatch = /^\/api\/v1\/comments\/([^/]+)$/.exec(path);
  if (commentMatch) {
    const id = readId(commentMatch[1]!);
    if (method === 'GET') {
      return store.getComment(id) as T;
    }
    if (method === 'PATCH') {
      return store.editComment(id, readJson<CommentDraft>(init)) as T;
    }
    if (method === 'DELETE') {
      store.deleteComment(id);
      return undefined as T;
    }
  }

  // Tags
  if (path === '/api/v1/tags') {
    if (method === 'GET') {
      const { limit, offset } = readPaging(params);
      return store.listTags(limit, offset) as T;
    }
    if (method === 'POST') {
      return store.createTag(readJson<TagDraft>(init)) as T;
    }
  }
  if (path === '/api/v1/tags/counts' && method === 'GET') {
    return store.listTagCounts(readFieldValuesQuery(params)) as T;
  }
  const tagMatch = /^\/api\/v1\/tags\/([^/]+)$/.exec(path);
  if (tagMatch) {
    const id = readId(tagMatch[1]!);
    if (method === 'GET') {
      return store.getTag(id) as T;
    }
    if (method === 'PATCH') {
      return store.renameTag(id, readJson<TagDraft>(init)) as T;
    }
    if (method === 'DELETE') {
      store.deleteTag(id);
      return undefined as T;
    }
  }

  // Fields
  if (path === '/api/v1/fields/presets' && method === 'POST') {
    const { preset } = readJson<PresetRequest>(init);
    return store.applyFieldPreset(preset) as T;
  }
  const fieldsMatch = /^\/api\/v1\/fields\/([^/]+)$/.exec(path);
  if (fieldsMatch) {
    const entityType = readEntityType(fieldsMatch[1]!);
    if (method === 'GET') {
      return store.listFields(entityType) as T;
    }
    if (method === 'PUT') {
      return store.reorderFields(entityType, readJson<FieldOrder>(init)) as T;
    }
  }
  const fieldValuesMatch = /^\/api\/v1\/fields\/([^/]+)\/([^/]+)\/values$/.exec(path);
  if (fieldValuesMatch && method === 'GET') {
    const entityType = readEntityType(fieldValuesMatch[1]!);
    const key = decodeSegment(fieldValuesMatch[2]!);
    const options = readFieldValuesQuery(params);
    return store.listFieldValues(entityType, key, options) as T;
  }
  const fieldMatch = /^\/api\/v1\/fields\/([^/]+)\/([^/]+)$/.exec(path);
  if (fieldMatch) {
    const entityType = readEntityType(fieldMatch[1]!);
    const key = decodeSegment(fieldMatch[2]!);
    if (method === 'GET') {
      return store.getField(entityType, key) as T;
    }
    if (method === 'POST') {
      return store.createField(entityType, key, readJson<FieldDraft>(init)) as T;
    }
    if (method === 'PUT') {
      return store.updateField(entityType, key, readJson<FieldDraft>(init)) as T;
    }
    if (method === 'DELETE') {
      const mode = (params.get('mode') ?? 'refuse_if_used') as DeleteFieldMode;
      return store.deleteField(entityType, key, mode) as T;
    }
  }

  throw new ApiError(404, 'not_found', `no demo route for ${method} ${path}`);
}

function readJson<T>(init: RequestInit): T {
  if (typeof init.body !== 'string') {
    throw new ApiError(400, 'invalid_request', 'expected a JSON request body');
  }
  try {
    return JSON.parse(init.body) as T;
  } catch {
    throw new ApiError(400, 'invalid_request', 'request body is not valid JSON');
  }
}

function readHeader(headers: RequestInit['headers'], name: string): string {
  if (!headers) {
    return '';
  }
  const target = name.toLowerCase();
  if (headers instanceof Headers) {
    return headers.get(name) ?? '';
  }
  if (Array.isArray(headers)) {
    const pair = headers.find(([key]) => key.toLowerCase() === target);
    return pair?.[1] ?? '';
  }
  for (const [key, value] of Object.entries(headers)) {
    if (key.toLowerCase() === target && value !== undefined) {
      return String(value);
    }
  }
  return '';
}

async function uploadFromInit(
  store: DemoStore,
  entityType: EntityType,
  entityId: number,
  params: URLSearchParams,
  init: RequestInit,
) {
  const filename = params.get('filename') ?? '';
  const headerMime = readHeader(init.headers, 'content-type').trim();
  const mimeType =
    (headerMime !== '' && headerMime !== '*/*' ? headerMime : '') ||
    (init.body instanceof Blob ? init.body.type : '') ||
    'application/octet-stream';
  const body =
    init.body instanceof Blob
      ? init.body
      : init.body instanceof ArrayBuffer
        ? new Blob([init.body], { type: mimeType })
        : ArrayBuffer.isView(init.body)
          ? new Blob(
              [new Uint8Array(init.body.buffer, init.body.byteOffset, init.body.byteLength).slice()],
              { type: mimeType },
            )
          : new Blob([typeof init.body === 'string' ? init.body : ''], { type: mimeType });
  return store.uploadAttachment(entityType, entityId, filename, mimeType, body);
}

function decodeSegment(raw: string): string {
  try {
    return decodeURIComponent(raw);
  } catch {
    throw new ApiError(400, 'invalid_request', 'Invalid URL encoding');
  }
}

function readId(raw: string): number {
  const decoded = decodeSegment(raw);
  if (!/^\d+$/.test(decoded)) {
    throw new ApiError(400, 'invalid_request', `Invalid URL: expected a numeric id, got '${decoded}'`);
  }
  const id = Number(decoded);
  if (!Number.isSafeInteger(id) || id < 1) {
    throw new ApiError(400, 'invalid_request', `Invalid URL: invalid id '${decoded}'`);
  }
  return id;
}

function readEntityType(raw: string): EntityType {
  const decoded = decodeSegment(raw);
  if (decoded === 'item' || decoded === 'location') {
    return decoded;
  }
  throw new ApiError(400, 'invalid_request', `Invalid URL: unknown entity type '${decoded}'`);
}

function readPaging(params: URLSearchParams): { limit: number; offset: number } {
  const limitRaw = params.get('limit');
  const offsetRaw = params.get('offset');
  const limit = limitRaw === null ? DEFAULT_PAGE_LIMIT : Number(limitRaw);
  const offset = offsetRaw === null ? 0 : Number(offsetRaw);
  return { limit, offset };
}

const PROPERTY_PARAMETERS = [
  'name',
  'quantity_min',
  'quantity_max',
  'created_from',
  'created_before',
  'updated_from',
  'updated_before',
];

function readProperties(params: URLSearchParams): PropertyOptions {
  const text = (name: string): string | undefined => params.get(name) ?? undefined;
  const whole = (name: string): number | undefined => {
    const raw = text(name);
    if (raw !== undefined && !/^-?\d+$/.test(raw)) {
      throw new ApiError(400, 'invalid_request', `invalid ${name} value '${raw}'`);
    }
    return raw === undefined ? undefined : Number(raw);
  };
  return {
    name: text('name'),
    quantityMin: whole('quantity_min'),
    quantityMax: whole('quantity_max'),
    createdFrom: text('created_from'),
    createdBefore: text('created_before'),
    updatedFrom: text('updated_from'),
    updatedBefore: text('updated_before'),
  };
}

function readFieldValuesQuery(params: URLSearchParams): FieldValueQueryOptions | undefined {
  const allowed = new Set(['q', 'archived', 'location', 'nested', 'tag', 'tag_mode', 'field', 'field_min', 'field_max', ...PROPERTY_PARAMETERS]);
  for (const name of params.keys()) {
    if (!allowed.has(name)) {
      throw new ApiError(400, 'invalid_request', `unknown query parameter '${name}'`);
    }
  }
  const hasAny = [...allowed].some((name) => params.has(name));
  if (!hasAny) {
    return undefined;
  }
  const readSingle = (name: string): string | undefined => {
    const all = params.getAll(name);
    if (all.length > 1) {
      throw new ApiError(400, 'invalid_request', `duplicate query parameter '${name}'`);
    }
    return all[0];
  };
  const q = readSingle('q');
  const locationRaw = readSingle('location');
  const location = locationRaw === undefined ? undefined : readId(locationRaw);
  const nestedRaw = readSingle('nested');
  const nested =
    nestedRaw === undefined
      ? undefined
      : nestedRaw === 'true'
        ? true
        : nestedRaw === 'false'
          ? false
          : (() => {
              throw new ApiError(400, 'invalid_request', `invalid nested value '${nestedRaw}'`);
            })();
  const tags = params.getAll('tag').map(readId);
  const tagModeRaw = readSingle('tag_mode');
  if (tagModeRaw !== undefined && tagModeRaw !== 'all' && tagModeRaw !== 'any') {
    throw new ApiError(400, 'invalid_request', `invalid tag_mode value '${tagModeRaw}'`);
  }
  const fields = params.getAll('field');
  const fieldMin = params.getAll('field_min');
  const fieldMax = params.getAll('field_max');
  const archivedRaw = readSingle('archived');
  if (
    archivedRaw !== undefined &&
    archivedRaw !== 'exclude' &&
    archivedRaw !== 'include' &&
    archivedRaw !== 'only'
  ) {
    throw new ApiError(400, 'invalid_request', `invalid archived value '${archivedRaw}'`);
  }
  return {
    q,
    location,
    nested,
    tags,
    tagMode: tagModeRaw as ListItemsTagMode | undefined,
    fields,
    fieldMin,
    fieldMax,
    ...readProperties(params),
    archived: (archivedRaw ?? 'exclude') as ListItemsArchived,
  };
}

function readItemQuery(params: URLSearchParams, includeQuery: boolean) {
  const { limit, offset } = readPaging(params);
  const locationRaw = params.get('location');
  const location = locationRaw === null ? undefined : readId(locationRaw);
  const nestedRaw = params.get('nested');
  const nested =
    nestedRaw === null
      ? undefined
      : nestedRaw === 'true'
        ? true
        : nestedRaw === 'false'
          ? false
          : (() => {
              throw new ApiError(422, 'validation', `invalid nested value '${nestedRaw}'`);
            })();
  const tags = params.getAll('tag').map(readId);
  const tagModeValues = params.getAll('tag_mode');
  if (tagModeValues.length > 1) {
    throw new ApiError(400, 'invalid_request', `duplicate query parameter 'tag_mode'`);
  }
  const tagModeRaw = tagModeValues[0];
  if (tagModeRaw !== undefined && tagModeRaw !== 'all' && tagModeRaw !== 'any') {
    throw new ApiError(400, 'invalid_request', `invalid tag_mode value '${tagModeRaw}'`);
  }
  const fields = params.getAll('field');
  const fieldMin = params.getAll('field_min');
  const fieldMax = params.getAll('field_max');
  const archivedRaw = params.get('archived') ?? 'exclude';
  if (archivedRaw !== 'exclude' && archivedRaw !== 'include' && archivedRaw !== 'only') {
    throw new ApiError(422, 'validation', `invalid archived value '${archivedRaw}'`);
  }
  return {
    q: includeQuery ? (params.get('q') ?? '') : undefined,
    location,
    nested,
    tags,
    tagMode: tagModeRaw as ListItemsTagMode | undefined,
    fields,
    fieldMin,
    fieldMax,
    ...readProperties(params),
    archived: archivedRaw as ListItemsArchived,
    limit,
    offset,
  };
}

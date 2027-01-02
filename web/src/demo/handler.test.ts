import { afterEach, beforeEach, describe, expect, test, vi, onTestFinished } from 'vitest';
import type {
  ApiKey,
  Attachment,
  CodesState,
  Comment,
  FieldDefinition,
  FieldDeletion,
  FieldValueCount,
  Item,
  Location,
  LocationNode,
  NewApiKey,
  PageAttachment,
  PageComment,
  PageItem,
  PageTag,
  Passkey,
  Picture,
  SessionState,
  Tag,
  TagCount,
} from '../api/generated/model';
import { ApiError } from '../api/request';
import { demoAttachmentUrl } from './attachment-urls';
import { handleDemoRequest } from './handler';
import { createDemoSeed } from './seed';
import { DemoStore, getDemoStore, resetDemoStore } from './store';

function jsonInit(method: string, body?: unknown): RequestInit {
  return body === undefined
    ? { method }
    : { method, headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) };
}

describe('demo handler and store', () => {
  let store: DemoStore;

  beforeEach(() => {
    store = new DemoStore();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  test('keeps the filter buttons until the demo is reset', async () => {
    const url = '/api/v1/auth/me/filter-buttons';
    const read = () => handleDemoRequest(url, { method: 'GET' }, store);
    expect(await read()).toEqual({ filters: null });
    const put = await handleDemoRequest(url, jsonInit('PUT', { filters: ['archived'] }), store);
    expect(put).toEqual({ filters: ['archived'] });
    expect(await read()).toEqual({ filters: ['archived'] });
    store.reset();
    expect(await read()).toEqual({ filters: null });
  });

  test('auth endpoints return signed-in demo state and reject unsupported auth mutations', async () => {
    const session = await handleDemoRequest<SessionState>('/api/v1/auth/session', { method: 'GET' }, store);
    expect(session).toEqual({ state: 'signed_in', passkeys: false, name_needed: false, person: { id: 1, name: 'Demo User' } });

    const codes = await handleDemoRequest<CodesState>('/api/v1/auth/codes', { method: 'GET' }, store);
    expect(codes).toEqual({ on: false, recovery_codes_left: 0 });

    const passkeys = await handleDemoRequest<Passkey[]>('/api/v1/auth/passkeys', { method: 'GET' }, store);
    expect(passkeys).toEqual([]);

    const people = await handleDemoRequest('/api/v1/people', { method: 'GET' }, store);
    expect(people).toEqual([{ id: 1, name: 'Demo User', joined: true }]);

    for (const [method, path, body] of [
      ['POST', '/api/v1/auth/logout', undefined],
      ['POST', '/api/v1/auth/codes/start', { password: 'demo' }],
      ['POST', '/api/v1/auth/passkeys/start', { name: 'Laptop', password: 'demo' }],
      ['DELETE', '/api/v1/auth/passkeys/1', undefined],
      ['POST', '/api/v1/auth/password', { password: 'demo', new_password: 'another password' }],
      ['PATCH', '/api/v1/auth/me', { name: 'Ann' }],
      ['POST', '/api/v1/export?format=json', undefined],
      ['POST', '/api/v1/people', { name: 'Ann', password: 'demo' }],
      ['POST', '/api/v1/people/2/join-link', { password: 'demo' }],
      ['POST', '/api/v1/people/2/remove', { password: 'demo' }],
    ] as const) {
      await expect(handleDemoRequest(path, jsonInit(method, body), store)).rejects.toMatchObject({
        name: 'ApiError',
        status: 403,
        code: 'demo_disabled',
      });
    }
  });

  test('lists items newest-first and respects archived, location, nested, tag, field, and paging filters', async () => {
    const active = await handleDemoRequest<PageItem>('/api/v1/items?limit=5&offset=0', { method: 'GET' }, store);
    expect(active.total).toBe(285);
    expect(active.items).toHaveLength(5);
    expect(active.items[0]?.id).toBe(305);
    expect(active.items.every((item) => !item.archived)).toBe(true);

    const page2 = await handleDemoRequest<PageItem>('/api/v1/items?limit=50&offset=50', { method: 'GET' }, store);
    expect(page2.items).toHaveLength(50);
    expect(page2.items[0]?.id).toBeLessThan(active.items[4]!.id);

    const lastPage = await handleDemoRequest<PageItem>('/api/v1/items?limit=50&offset=250', { method: 'GET' }, store);
    expect(lastPage.items).toHaveLength(35);
    expect(lastPage.items.some((item) => item.id === 20)).toBe(true);

    const onlyArchived = await handleDemoRequest<PageItem>('/api/v1/items?archived=only', { method: 'GET' }, store);
    expect(onlyArchived.total).toBe(20);
    expect(onlyArchived.items.every((item) => item.archived)).toBe(true);

    const allItems = await handleDemoRequest<PageItem>(
      '/api/v1/items?archived=include&limit=1&offset=0',
      { method: 'GET' },
      store,
    );
    expect(allItems.total).toBe(305);

    const garageDirect = await handleDemoRequest<PageItem>(
      '/api/v1/items?location=1&limit=200',
      { method: 'GET' },
      store,
    );
    const garageNested = await handleDemoRequest<PageItem>(
      '/api/v1/items?location=1&nested=true&limit=200',
      { method: 'GET' },
      store,
    );
    expect(garageNested.total).toBeGreaterThan(garageDirect.total);
    expect(garageNested.items.some((item) => item.id === 20)).toBe(true);
    // Depth-4 location (Garage -> Workbench -> Top Drawer -> Hex Bits Tray, id 13) is included.
    expect(garageNested.items.some((item) => item.location_id === 13)).toBe(true);

    await expect(handleDemoRequest('/api/v1/items?nested=true', { method: 'GET' }, store)).rejects.toMatchObject({
      status: 422,
      code: 'validation',
    });

    const tagged = await handleDemoRequest<PageItem>('/api/v1/items?tag=7&tag=8', { method: 'GET' }, store);
    expect(tagged.total).toBeGreaterThan(0);
    expect(tagged.items.some((item) => item.id === 20)).toBe(true);

    const byMultiChoice = await handleDemoRequest<PageItem>(
      '/api/v1/items?field=power_source%3DUSB-C',
      { method: 'GET' },
      store,
    );
    expect(byMultiChoice.total).toBeGreaterThan(0);
    expect(
      byMultiChoice.items.every(
        (item) =>
          Array.isArray(item.extra.power_source) && item.extra.power_source.includes('USB-C'),
      ),
    ).toBe(true);

    await expect(
      handleDemoRequest('/api/v1/items?field=power_source%3DSolar', { method: 'GET' }, store),
    ).rejects.toMatchObject({ status: 422, code: 'validation' });

    await expect(handleDemoRequest('/api/v1/items?tag=999', { method: 'GET' }, store)).rejects.toMatchObject({
      status: 404,
      code: 'not_found',
    });
  });

  test('matches every search word from the start of a word only', async () => {
    const names = async (q: string) => {
      const page = await handleDemoRequest<PageItem>(
        `/api/v1/search?q=${q}`,
        { method: 'GET' },
        store,
      );
      return page.items.map((item) => item.name);
    };

    expect(await names('cord%20dri')).toContain('Cordless drill');
    expect(await names('ordless')).not.toContain('Cordless drill');
  });

  test('searches across item names, tags, custom fields, and descriptions', async () => {
    const byName = await handleDemoRequest<PageItem>('/api/v1/search?q=drill', { method: 'GET' }, store);
    expect(byName.items.some((item) => item.id === 20)).toBe(true);

    const byField = await handleDemoRequest<PageItem>('/api/v1/search?q=BrewLab', { method: 'GET' }, store);
    expect(byField.total).toBe(17);

    const byTag = await handleDemoRequest<PageItem>('/api/v1/search?q=seasonal', { method: 'GET' }, store);
    expect(byTag.total).toBe(20);

    const byDescription = await handleDemoRequest<PageItem>(
      '/api/v1/search?q=blow-molded',
      { method: 'GET' },
      store,
    );
    expect(byDescription.items.map((item) => item.id)).toEqual([19]);
  });

  test('creates, patches, adjusts quantity, tags, and deletes an item', async () => {
    const created = await handleDemoRequest<Item>(
      '/api/v1/items',
      jsonInit('POST', { name: '  Digital Multimeter ', location_id: 2, extra: { brand: 'VoltCore' } }),
      store,
    );
    expect(created.name).toBe('Digital Multimeter');
    expect(created.quantity).toBe(1);
    expect(created.extra).toEqual({ brand: 'VoltCore', condition: 'Good' });

    const patched = await handleDemoRequest<Item>(
      `/api/v1/items/${created.id}`,
      jsonInit('PATCH', { location_id: null, extra: { brand: null, warranty_months: 12 } }),
      store,
    );
    expect(patched.location_id).toBeNull();
    expect(patched.extra).toEqual({ condition: 'Good', warranty_months: 12 });

    const adjusted = await handleDemoRequest<Item>(
      `/api/v1/items/${created.id}/adjust`,
      jsonInit('POST', { delta: 2 }),
      store,
    );
    expect(adjusted.quantity).toBe(3);

    await expect(
      handleDemoRequest(`/api/v1/items/${created.id}/adjust`, jsonInit('POST', { delta: -5 }), store),
    ).rejects.toMatchObject({ status: 422, code: 'validation' });

    await handleDemoRequest(`/api/v1/items/${created.id}/tags/2`, { method: 'PUT' }, store);
    const itemTags = await handleDemoRequest<Tag[]>(`/api/v1/items/${created.id}/tags`, { method: 'GET' }, store);
    expect(itemTags.map((t) => t.name)).toEqual(['electronics']);

    await handleDemoRequest(`/api/v1/items/${created.id}/tags/2`, { method: 'DELETE' }, store);
    await handleDemoRequest(`/api/v1/items/${created.id}`, { method: 'DELETE' }, store);
    await expect(handleDemoRequest(`/api/v1/items/${created.id}`, { method: 'GET' }, store)).rejects.toMatchObject({
      status: 404,
      code: 'not_found',
    });
  });

  test('sets and replaces item tags atomically on create and patch in demo store', async () => {
    const beforeCount = (
      await handleDemoRequest<PageItem>('/api/v1/items?archived=include', { method: 'GET' }, store)
    ).total;

    // Unknown tag on create throws 404 and does not create the item
    await expect(
      handleDemoRequest(
        '/api/v1/items',
        jsonInit('POST', { name: 'Ghost Item', tag_ids: [2, 9999] }),
        store,
      ),
    ).rejects.toMatchObject({ status: 404, code: 'not_found' });
    const afterFailedCount = (
      await handleDemoRequest<PageItem>('/api/v1/items?archived=include', { method: 'GET' }, store)
    ).total;
    expect(afterFailedCount).toBe(beforeCount);

    // Create with deduplicated tag_ids
    const created = await handleDemoRequest<Item>(
      '/api/v1/items',
      jsonInit('POST', { name: 'Bench Vise', tag_ids: [2, 7, 2] }),
      store,
    );
    const createdTags = await handleDemoRequest<Tag[]>(
      `/api/v1/items/${created.id}/tags`,
      { method: 'GET' },
      store,
    );
    expect(createdTags.map((t) => t.id).sort((a, b) => a - b)).toEqual([2, 7]);

    // Patch omitting tag_ids leaves tags untouched
    const renamed = await handleDemoRequest<Item>(
      `/api/v1/items/${created.id}`,
      jsonInit('PATCH', { name: 'Heavy Bench Vise' }),
      store,
    );
    const afterRenameTags = await handleDemoRequest<Tag[]>(
      `/api/v1/items/${created.id}/tags`,
      { method: 'GET' },
      store,
    );
    expect(afterRenameTags.map((t) => t.id).sort((a, b) => a - b)).toEqual([2, 7]);

    // Patch with null tag_ids is refused with 422
    await expect(
      handleDemoRequest(`/api/v1/items/${created.id}`, jsonInit('PATCH', { tag_ids: null }), store),
    ).rejects.toMatchObject({ status: 422, code: 'validation' });

    // Patch with unknown tag rolls back both name and tag changes
    await expect(
      handleDemoRequest(
        `/api/v1/items/${created.id}`,
        jsonInit('PATCH', { name: 'Rolled Back', tag_ids: [8, 9999] }),
        store,
      ),
    ).rejects.toMatchObject({ status: 404, code: 'not_found' });
    const unchanged = await handleDemoRequest<Item>(
      `/api/v1/items/${created.id}`,
      { method: 'GET' },
      store,
    );
    expect(unchanged.name).toBe(renamed.name);
    const unchangedTags = await handleDemoRequest<Tag[]>(
      `/api/v1/items/${created.id}/tags`,
      { method: 'GET' },
      store,
    );
    expect(unchangedTags.map((t) => t.id).sort((a, b) => a - b)).toEqual([2, 7]);

    // Patch with only tag_ids replaces tags atomically
    await handleDemoRequest<Item>(
      `/api/v1/items/${created.id}`,
      jsonInit('PATCH', { tag_ids: [8, 8] }),
      store,
    );
    const replacedTags = await handleDemoRequest<Tag[]>(
      `/api/v1/items/${created.id}/tags`,
      { method: 'GET' },
      store,
    );
    expect(replacedTags.map((t) => t.id)).toEqual([8]);

    // Patch with empty tag_ids clears tags
    await handleDemoRequest<Item>(
      `/api/v1/items/${created.id}`,
      jsonInit('PATCH', { tag_ids: [] }),
      store,
    );
    const clearedTags = await handleDemoRequest<Tag[]>(
      `/api/v1/items/${created.id}/tags`,
      { method: 'GET' },
      store,
    );
    expect(clearedTags).toEqual([]);
  });

  test('handles location tree, cycle rejection, and guarded delete modes', async () => {
    const tree = await handleDemoRequest<LocationNode[]>('/api/v1/locations/tree', { method: 'GET' }, store);
    expect(tree.map((node) => node.name)).toEqual([
      'Basement',
      'Demo items',
      'Garage',
      'Home Office',
      'Kitchen',
      'Living Room',
      'Shed',
      'Utility Closet',
    ]);

    // Verify 4-level nesting paths exist
    const garage = tree.find((node) => node.name === 'Garage')!;
    const workbench = garage.children.find((node) => node.name === 'Workbench')!;
    const topDrawer = workbench.children.find((node) => node.name === 'Top Drawer')!;
    expect(topDrawer.children.map((node) => node.name)).toContain('Hex Bits Tray');

    const office = tree.find((node) => node.name === 'Home Office')!;
    const elecCabinet = office.children.find((node) => node.name === 'Electronics Cabinet')!;
    const sbcDrawer = elecCabinet.children.find((node) => node.name === 'SBC Drawer')!;
    expect(sbcDrawer.children.map((node) => node.name)).toContain('Sensor Box');

    // Cannot place Garage (1) inside its child Workbench (2)
    await expect(
      handleDemoRequest('/api/v1/locations/1', jsonInit('PATCH', { parent_id: 2 }), store),
    ).rejects.toMatchObject({ status: 422, code: 'validation' });

    // Non-empty delete refuses without mode; invalid mode or missing target returns 422
    await expect(handleDemoRequest('/api/v1/locations/2', { method: 'DELETE' }, store)).rejects.toMatchObject({
      status: 409,
      code: 'not_empty',
    });
    await expect(
      handleDemoRequest('/api/v1/locations/2?mode=invalid', { method: 'DELETE' }, store),
    ).rejects.toMatchObject({ status: 422, code: 'validation' });
    await expect(
      handleDemoRequest('/api/v1/locations/2?mode=reassign_to', { method: 'DELETE' }, store),
    ).rejects.toMatchObject({ status: 422, code: 'validation' });

    // Reassign contents of Workbench (2) to Tool Cabinet (3)
    await handleDemoRequest('/api/v1/locations/2?mode=reassign_to&target=3', { method: 'DELETE' }, store);
    const drill = await handleDemoRequest<Item>('/api/v1/items/20', { method: 'GET' }, store);
    expect(drill.location_id).toBe(3);

    // Unlink Garage (1): child locations move to top-level and direct items lose location
    await handleDemoRequest('/api/v1/locations/1?mode=unlink', { method: 'DELETE' }, store);
    const cabinet = await handleDemoRequest<Location>('/api/v1/locations/3', { method: 'GET' }, store);
    expect(cabinet.parent_id).toBeNull();
    const bicycle = await handleDemoRequest<Item>('/api/v1/items/9', { method: 'GET' }, store);
    expect(bicycle.location_id).toBeNull();
  });

  test('manages custom fields, presets, reordering, and guarded deletion', async () => {
    const presetAdded = await handleDemoRequest<FieldDefinition[]>(
      '/api/v1/fields/presets',
      jsonInit('POST', { preset: 'hardware' }),
      store,
    );
    expect(presetAdded.map((f) => f.key)).toEqual(['architecture', 'memory', 'connectivity']);

    // Applying the same preset again fails with 409 conflict
    await expect(
      handleDemoRequest('/api/v1/fields/presets', jsonInit('POST', { preset: 'hardware' }), store),
    ).rejects.toMatchObject({ status: 409, code: 'conflict' });

    const before = await handleDemoRequest<FieldDefinition[]>('/api/v1/fields/item', { method: 'GET' }, store);
    const reversedKeys = before.map((f) => f.key).reverse();
    const reordered = await handleDemoRequest<FieldDefinition[]>(
      '/api/v1/fields/item',
      jsonInit('PUT', { keys: reversedKeys }),
      store,
    );
    expect(reordered.map((f) => f.key)).toEqual(reversedKeys);

    // Deleting a field with values refuses unless mode=discard_values; invalid mode returns 422
    await expect(handleDemoRequest('/api/v1/fields/item/brand', { method: 'DELETE' }, store)).rejects.toMatchObject({
      status: 409,
      code: 'field_has_values',
    });
    await expect(
      handleDemoRequest('/api/v1/fields/item/brand?mode=invalid', { method: 'DELETE' }, store),
    ).rejects.toMatchObject({ status: 422, code: 'validation' });

    const deletion = await handleDemoRequest<FieldDeletion>(
      '/api/v1/fields/item/brand?mode=discard_values',
      { method: 'DELETE' },
      store,
    );
    expect(deletion.discarded).toBeGreaterThan(0);
    const drill = await handleDemoRequest<Item>('/api/v1/items/20', { method: 'GET' }, store);
    expect('brand' in drill.extra).toBe(false);
  });

  test('manages tags with case-insensitive uniqueness', async () => {
    const created = await handleDemoRequest<Tag>('/api/v1/tags', jsonInit('POST', { name: 'Workshop' }), store);
    await expect(
      handleDemoRequest('/api/v1/tags', jsonInit('POST', { name: 'workshop' }), store),
    ).rejects.toMatchObject({ status: 409, code: 'conflict' });

    const renamed = await handleDemoRequest<Tag>(
      `/api/v1/tags/${created.id}`,
      jsonInit('PATCH', { name: 'Bench' }),
      store,
    );
    expect(renamed.name).toBe('Bench');

    await handleDemoRequest(`/api/v1/tags/${created.id}`, { method: 'DELETE' }, store);
    const page = await handleDemoRequest<PageTag>('/api/v1/tags', { method: 'GET' }, store);
    expect(page.items.some((t) => t.id === created.id)).toBe(false);
  });

  test('uploads and deletes attachments and revokes object URLs on delete and reset', async () => {
    const revokeSpy = vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {});
    const createSpy = vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:demo-upload-1');

    // Seeded attachment exists and has a URL
    const seeded = await handleDemoRequest<PageAttachment>(
      '/api/v1/items/20/attachments',
      { method: 'GET' },
      store,
    );
    expect(seeded.total).toBe(6);
    expect(demoAttachmentUrl(seeded.items[0]!.id)).not.toBe('');

    const uploaded = await handleDemoRequest<Attachment>(
      '/api/v1/items/20/attachments?filename=receipt.html',
      {
        method: 'POST',
        headers: { 'Content-Type': 'text/html' },
        body: new Blob(['<script>alert(1)</script>'], { type: 'text/html' }),
      },
      store,
    );
    expect(createSpy).toHaveBeenCalledTimes(1);
    expect((createSpy.mock.calls[0]?.[0] as Blob).type).toBe('application/octet-stream');
    expect(uploaded.mime_type).toBe('text/html');
    expect(demoAttachmentUrl(uploaded.id)).toBe('blob:demo-upload-1');
    expect(uploaded.size_bytes).toBe(25);

    await handleDemoRequest(`/api/v1/attachments/${uploaded.id}`, { method: 'DELETE' }, store);
    expect(revokeSpy).toHaveBeenCalledWith('blob:demo-upload-1');
    expect(demoAttachmentUrl(uploaded.id)).toBe('');

    // Preserves Blob.type when Content-Type is '*/*' and preserves Uint8Array bodies
    createSpy.mockReturnValue('blob:demo-upload-png');
    const inferredMime = await handleDemoRequest<Attachment>(
      '/api/v1/items/20/attachments?filename=photo.png',
      {
        method: 'POST',
        headers: { 'Content-Type': '*/*' },
        body: new Blob([new Uint8Array([1, 2, 3, 4])], { type: 'image/png' }),
      },
      store,
    );
    expect(inferredMime.mime_type).toBe('image/png');
    expect((createSpy.mock.calls[1]?.[0] as Blob).type).toBe('image/png');

    createSpy.mockReturnValue('blob:demo-upload-bin');
    const binaryUpload = await handleDemoRequest<Attachment>(
      '/api/v1/items/20/attachments?filename=dump.bin',
      {
        method: 'POST',
        headers: { 'Content-Type': 'application/octet-stream' },
        body: new Uint8Array([10, 20, 30]),
      },
      store,
    );
    expect(binaryUpload.size_bytes).toBe(3);

    // Upload onto an item that survives until resetDemoStore, so reset specifically revokes its blob URL
    createSpy.mockReturnValue('blob:demo-upload-2');
    const singleton = getDemoStore();
    const extra = await handleDemoRequest<Attachment>(
      '/api/v1/items/19/attachments?filename=note.txt',
      {
        method: 'POST',
        headers: { 'Content-Type': 'text/plain' },
        body: new Blob(['Temp'], { type: 'text/plain' }),
      },
      singleton,
    );
    await handleDemoRequest('/api/v1/items/20', { method: 'DELETE' }, singleton);

    revokeSpy.mockClear();
    resetDemoStore();

    expect(revokeSpy).toHaveBeenCalledWith('blob:demo-upload-2');
    expect(demoAttachmentUrl(extra.id)).toBe('');
    const restored = await handleDemoRequest<Item>('/api/v1/items/20', { method: 'GET' }, singleton);
    expect(restored.name).toBe('Cordless drill');
  });

  test('serves the picture library and keeps an item picture until null clears it', async () => {
    const library = await handleDemoRequest<Picture[]>('/api/v1/pictures', { method: 'GET' }, store);
    expect(library.map(({ id }) => id)).toContain('hammer');

    const created = await handleDemoRequest<Item>(
      '/api/v1/items',
      jsonInit('POST', { name: 'Mallet', picture: 'hammer' }),
      store,
    );
    const patch = (body: unknown) =>
      handleDemoRequest<Item>(`/api/v1/items/${created.id}`, jsonInit('PATCH', body), store);

    expect((await patch({ name: 'Rubber mallet' })).picture).toBe('hammer');
    expect((await patch({ picture: 'saw' })).picture).toBe('saw');
    expect((await patch({ picture: null })).picture).toBeNull();
    await expect(patch({ picture: 'No Such' })).rejects.toMatchObject({ status: 422 });
  });

  test('lists images in the chosen order, ahead of a drawing', async () => {
    vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {});
    vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:demo-picture');
    const send = <T,>(path: string, method: string, body?: unknown) =>
      handleDemoRequest<T>(path, body === undefined ? { method } : jsonInit(method, body), store);
    const { id } = await send<Item>('/api/v1/items', 'POST', { name: 'Mallet' });
    const attach = async (item: number, mime: string) => {
      const attached = await handleDemoRequest<Attachment>(
        `/api/v1/items/${item}/attachments?filename=a`,
        { method: 'POST', headers: { 'Content-Type': mime }, body: new Blob(['a'], { type: mime }) },
        store,
      );
      return attached.id;
    };
    const first = await attach(id, 'image/png');
    const second = await attach(id, 'image/png');
    const patch = (body: unknown) => send<Item>(`/api/v1/items/${id}`, 'PATCH', body);
    const shown = () => send<Item>(`/api/v1/items/${id}`, 'GET');

    const third = await attach(id, 'image/png');
    expect((await patch({})).image_ids).toEqual([first, second, third]);
    expect((await patch({ picture_attachment_ids: [third, second] })).image_ids).toEqual([third, second, first]);
    const drawn = await patch({ picture: 'hammer' });
    expect([drawn.picture, drawn.primary_image_id]).toEqual(['hammer', third]);
    await send(`/api/v1/attachments/${third}`, 'DELETE');
    expect((await shown()).image_ids).toEqual([second, first]);
    expect((await patch({ picture_attachment_ids: [] })).image_ids).toEqual([first, second]);

    for (const refused of [await attach(id, 'text/plain'), await attach(20, 'image/png'), 999]) {
      await expect(patch({ picture_attachment_ids: [refused] })).rejects.toMatchObject({ status: 422 });
    }
    await expect(patch({ picture_attachment_ids: [first, first] })).rejects.toMatchObject({ status: 422 });
  });

  test('lists, creates, and revokes demo API keys', async () => {
    const initial = await handleDemoRequest<ApiKey[]>('/api/v1/api-keys', { method: 'GET' }, store);
    expect(initial).toHaveLength(2);

    const created = await handleDemoRequest<NewApiKey>(
      '/api/v1/api-keys',
      jsonInit('POST', { name: 'Backup script', scope: 'read', password: 'demo-password' }),
      store,
    );
    expect(created.key.name).toBe('Backup script');
    expect(created.token).toMatch(/^pinv_[0-9a-f]{64}$/);

    await expect(
      handleDemoRequest(
        '/api/v1/api-keys',
        jsonInit('POST', { name: 'backup script', scope: 'read', password: 'demo-password' }),
        store,
      ),
    ).rejects.toMatchObject({ status: 409, code: 'conflict' });

    await handleDemoRequest(`/api/v1/api-keys/${created.key.id}`, { method: 'DELETE' }, store);
    const after = await handleDemoRequest<ApiKey[]>('/api/v1/api-keys', { method: 'GET' }, store);
    expect(after).toHaveLength(2);
  });

  test('lists field values with counts, sorting, filter scoping, and validation errors', async () => {
    const brands = await handleDemoRequest<FieldValueCount[]>(
      '/api/v1/fields/item/brand/values',
      { method: 'GET' },
      store,
    );
    expect(brands.length).toBeGreaterThan(0);
    // Sorted by count DESC, then LOWER(value) ASC
    for (let i = 1; i < brands.length; i += 1) {
      const prev = brands[i - 1]!;
      const curr = brands[i]!;
      expect(
        prev.count > curr.count ||
          (prev.count === curr.count && prev.value.toLowerCase() <= curr.value.toLowerCase()),
      ).toBe(true);
    }

    // Multi-choice explodes arrays into distinct choice counts
    const powerSources = await handleDemoRequest<FieldValueCount[]>(
      '/api/v1/fields/item/power_source/values',
      { method: 'GET' },
      store,
    );
    expect(powerSources.some((entry) => entry.value === 'USB-C' && entry.count > 0)).toBe(true);

    // Archived items excluded by default and included on request
    store.createItem({
      name: 'Retired Drill',
      quantity: 1,
      archived: true,
      extra: { brand: 'ArchivedOnlyBrand' },
    });
    const activeAfter = await handleDemoRequest<FieldValueCount[]>(
      '/api/v1/fields/item/brand/values',
      { method: 'GET' },
      store,
    );
    const allBrands = await handleDemoRequest<FieldValueCount[]>(
      '/api/v1/fields/item/brand/values?archived=include',
      { method: 'GET' },
      store,
    );
    expect(activeAfter.some((entry) => entry.value === 'ArchivedOnlyBrand')).toBe(false);
    expect(
      allBrands.some((entry) => entry.value === 'ArchivedOnlyBrand' && entry.count === 1),
    ).toBe(true);

    // Scoped by location + nested + search query narrows brands compared to the unfiltered list
    const drillSearch = await handleDemoRequest<PageItem>(
      '/api/v1/search?location=1&nested=true&q=drill',
      { method: 'GET' },
      store,
    );
    const drillBrands = await handleDemoRequest<FieldValueCount[]>(
      '/api/v1/fields/item/brand/values?location=1&nested=true&q=drill',
      { method: 'GET' },
      store,
    );
    expect(drillBrands.length).toBeGreaterThan(0);
    expect(drillBrands.length).toBeLessThan(brands.length);
    expect(drillBrands.every((entry) => entry.count <= drillSearch.total)).toBe(true);

    // Blank search query returns empty list
    const blankQuery = await handleDemoRequest<FieldValueCount[]>(
      '/api/v1/fields/item/brand/values?q=%20%20',
      { method: 'GET' },
      store,
    );
    expect(blankQuery).toEqual([]);

    // Location boolean and text fields
    const climate = await handleDemoRequest<FieldValueCount[]>(
      '/api/v1/fields/location/climate_controlled/values',
      { method: 'GET' },
      store,
    );
    expect(climate.map((entry) => entry.value).sort()).toEqual(['false', 'true']);

    const notes = await handleDemoRequest<FieldValueCount[]>(
      '/api/v1/fields/location/access_notes/values',
      { method: 'GET' },
      store,
    );
    expect(notes.length).toBeGreaterThan(0);

    // Missing field key -> 404
    await expect(
      handleDemoRequest('/api/v1/fields/item/does_not_exist/values', { method: 'GET' }, store),
    ).rejects.toMatchObject({ status: 404, code: 'not_found' });
    await expect(
      handleDemoRequest('/api/v1/fields/location/brand/values', { method: 'GET' }, store),
    ).rejects.toMatchObject({ status: 404, code: 'not_found' });

    // Item-only filters on location fields -> 422
    for (const query of [
      'archived=include',
      'location=1',
      'nested=true',
      'tag=1',
      'tag_mode=any',
      'field=brand%3DX',
      'q=a',
    ]) {
      await expect(
        handleDemoRequest(`/api/v1/fields/location/access_notes/values?${query}`, { method: 'GET' }, store),
      ).rejects.toMatchObject({ status: 422, code: 'validation' });
    }

    // Invalid item filter parameters match list_items / search_items
    await expect(
      handleDemoRequest('/api/v1/fields/item/brand/values?nested=true', { method: 'GET' }, store),
    ).rejects.toMatchObject({ status: 422, code: 'validation' });
    await expect(
      handleDemoRequest('/api/v1/fields/item/brand/values?location=999', { method: 'GET' }, store),
    ).rejects.toMatchObject({ status: 404, code: 'not_found' });
    await expect(
      handleDemoRequest(`/api/v1/fields/item/brand/values?q=${'a'.repeat(101)}`, { method: 'GET' }, store),
    ).rejects.toMatchObject({ status: 422, code: 'validation' });
    await expect(
      handleDemoRequest('/api/v1/fields/item/brand/values?bogus=1', { method: 'GET' }, store),
    ).rejects.toMatchObject({ status: 400, code: 'invalid_request' });
  });

  test('combines same-key field filters with OR, different keys with AND, and supports tag_mode=any', async () => {
    const apex = await handleDemoRequest<PageItem>(
      '/api/v1/items?field=brand%3DApexTools',
      { method: 'GET' },
      store,
    );
    const brew = await handleDemoRequest<PageItem>(
      '/api/v1/items?field=brand%3DBrewLab',
      { method: 'GET' },
      store,
    );
    const eitherBrand = await handleDemoRequest<PageItem>(
      '/api/v1/items?field=brand%3DApexTools&field=brand%3DBrewLab',
      { method: 'GET' },
      store,
    );
    expect(eitherBrand.total).toBe(apex.total + brew.total);
    expect(
      eitherBrand.items.every(
        (item) => item.extra.brand === 'ApexTools' || item.extra.brand === 'BrewLab',
      ),
    ).toBe(true);

    // Cross-key AND combined with same-key OR
    const filtered = await handleDemoRequest<PageItem>(
      '/api/v1/items?field=brand%3DApexTools&field=brand%3DBrewLab&field=power_source%3DBattery',
      { method: 'GET' },
      store,
    );
    expect(filtered.total).toBeGreaterThan(0);
    expect(filtered.total).toBeLessThan(eitherBrand.total);
    expect(
      filtered.items.every(
        (item) =>
          (item.extra.brand === 'ApexTools' || item.extra.brand === 'BrewLab') &&
          Array.isArray(item.extra.power_source) &&
          item.extra.power_source.includes('Battery'),
      ),
    ).toBe(true);

    // tag_mode=any matches items having either tag, while default (all) requires both
    const allMode = await handleDemoRequest<PageItem>(
      '/api/v1/items?tag=3&tag=7',
      { method: 'GET' },
      store,
    );
    const anyMode = await handleDemoRequest<PageItem>(
      '/api/v1/items?tag=3&tag=7&tag_mode=any',
      { method: 'GET' },
      store,
    );
    expect(anyMode.total).toBeGreaterThan(allMode.total);

    await expect(
      handleDemoRequest('/api/v1/items?tag=3&tag_mode=some', { method: 'GET' }, store),
    ).rejects.toMatchObject({ status: 400, code: 'invalid_request' });
  });

  test('lists tag counts with filters, search, sorting, and error handling', async () => {
    // Create an unused tag to confirm zero-count tags are omitted
    const unused = await handleDemoRequest<Tag>(
      '/api/v1/tags',
      jsonInit('POST', { name: 'zzz-unused' }),
      store,
    );

    const counts = await handleDemoRequest<TagCount[]>(
      '/api/v1/tags/counts',
      { method: 'GET' },
      store,
    );
    expect(counts.length).toBeGreaterThan(0);
    expect(counts.some((entry) => entry.id === unused.id)).toBe(false);
    for (let i = 1; i < counts.length; i += 1) {
      const prev = counts[i - 1]!;
      const curr = counts[i]!;
      expect(
        prev.count > curr.count ||
          (prev.count === curr.count && prev.name.toLowerCase() <= curr.name.toLowerCase()),
      ).toBe(true);
    }

    const drillMatches = await handleDemoRequest<PageItem>(
      '/api/v1/search?location=1&nested=true&q=drill',
      { method: 'GET' },
      store,
    );
    const scoped = await handleDemoRequest<TagCount[]>(
      '/api/v1/tags/counts?location=1&nested=true&q=drill',
      { method: 'GET' },
      store,
    );
    expect(scoped.length).toBeGreaterThan(0);
    expect(scoped.length).toBeLessThan(counts.length);
    expect(scoped.every((entry) => entry.count <= drillMatches.total)).toBe(true);

    const blankQ = await handleDemoRequest<TagCount[]>(
      '/api/v1/tags/counts?q=%20%20',
      { method: 'GET' },
      store,
    );
    expect(blankQ).toEqual([]);

    // Punctuation-only tokens are ignored consistently across search and facet counts
    const withAmpersand = await handleDemoRequest<PageItem>(
      '/api/v1/search?q=drill%20%26',
      { method: 'GET' },
      store,
    );
    const countsWithAmpersand = await handleDemoRequest<TagCount[]>(
      '/api/v1/tags/counts?q=drill%20%26',
      { method: 'GET' },
      store,
    );
    expect(withAmpersand.total).toBeGreaterThan(0);
    expect(countsWithAmpersand.length).toBeGreaterThan(0);
    expect(countsWithAmpersand.every((entry) => entry.count <= withAmpersand.total)).toBe(true);

    const onlyPunctuation = await handleDemoRequest<PageItem>(
      '/api/v1/search?q=%26%26',
      { method: 'GET' },
      store,
    );
    expect(onlyPunctuation.total).toBe(0);
    expect(onlyPunctuation.items).toEqual([]);

    await expect(
      handleDemoRequest('/api/v1/tags/counts?nested=true', { method: 'GET' }, store),
    ).rejects.toMatchObject({ status: 422, code: 'validation' });
    await expect(
      handleDemoRequest(`/api/v1/tags/counts?q=${'a'.repeat(101)}`, { method: 'GET' }, store),
    ).rejects.toMatchObject({ status: 422, code: 'validation' });
    await expect(
      handleDemoRequest('/api/v1/tags/counts?tag_mode=bogus', { method: 'GET' }, store),
    ).rejects.toMatchObject({ status: 400, code: 'invalid_request' });
    await expect(
      handleDemoRequest('/api/v1/tags/counts?unknown=1', { method: 'GET' }, store),
    ).rejects.toMatchObject({ status: 400, code: 'invalid_request' });
  });

  test("shows the drill's product picture first, then its other pictures in order", async () => {
    const drill = await handleDemoRequest<Item>('/api/v1/items/20', { method: 'GET' }, store);
    const files = await handleDemoRequest<PageAttachment>(
      '/api/v1/items/20/attachments',
      { method: 'GET' },
      store,
    );
    const names = drill.image_ids.map((id) => files.items.find((file) => file.id === id)?.filename);
    expect(names).toEqual([
      'drill-product.png',
      'drill-dimensions.png',
      'drill-on-workbench.png',
      'drill-set-contents.png',
      'drill-receipt.png',
    ]);
  });

  test('tracks primary_image_id on items/locations and serves demo thumbnails', async () => {
    vi.spyOn(URL, 'revokeObjectURL').mockImplementation(() => {});
    vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:demo-thumb');

    // Seeded files: item 20 -> attachment 1, a PDF, and 2 to 6, images; location 2 -> attachment 79 first, an image
    const bench = await handleDemoRequest<Location>('/api/v1/locations/2', { method: 'GET' }, store);
    expect(bench.primary_image_id).toBe(79);

    // A newly created item starts with no primary image
    const bare = await handleDemoRequest<Item>(
      '/api/v1/items',
      jsonInit('POST', { name: 'Bare Test Item' }),
      store,
    );
    expect(bare.primary_image_id).toBeNull();

    // Seeded image thumbnail returns a Blob; PDF returns 422 not_an_image; invalid size returns 400
    const seededBytes = new Uint8Array([137, 80, 78, 71]);
    const fetchSpy = vi
      .spyOn(globalThis, 'fetch')
      .mockResolvedValueOnce(new Response(new Blob([seededBytes], { type: 'image/png' }), { status: 200 }));
    const thumb = await handleDemoRequest<Blob>(
      '/api/v1/attachments/2/thumbnail?size=sm',
      { method: 'GET' },
      store,
    );
    expect(fetchSpy).toHaveBeenCalledWith(demoAttachmentUrl(2));
    expect(thumb).toBeInstanceOf(Blob);
    expect(new Uint8Array(await thumb.arrayBuffer())).toEqual(seededBytes);

    await expect(
      handleDemoRequest('/api/v1/attachments/1/thumbnail', { method: 'GET' }, store),
    ).rejects.toMatchObject({ status: 422, code: 'not_an_image' });
    await expect(
      handleDemoRequest('/api/v1/attachments/2/thumbnail?size=xl', { method: 'GET' }, store),
    ).rejects.toMatchObject({ status: 400, code: 'invalid_request' });
    await expect(
      handleDemoRequest('/api/v1/attachments/2/thumbnail?size=sm&width=100', { method: 'GET' }, store),
    ).rejects.toMatchObject({ status: 400, code: 'invalid_request' });
    await expect(
      handleDemoRequest('/api/v1/attachments/999/thumbnail', { method: 'GET' }, store),
    ).rejects.toMatchObject({ status: 404, code: 'not_found' });

    // Uploading a non-image does not set primary_image_id; uploading an image sets it and returns its Blob
    await handleDemoRequest<Attachment>(
      `/api/v1/items/${bare.id}/attachments?filename=notes.txt`,
      { method: 'POST', headers: { 'Content-Type': 'text/plain' }, body: new Blob(['hi'], { type: 'text/plain' }) },
      store,
    );
    expect((await handleDemoRequest<Item>(`/api/v1/items/${bare.id}`, { method: 'GET' }, store)).primary_image_id).toBeNull();

    const uploadedImg = await handleDemoRequest<Attachment>(
      `/api/v1/items/${bare.id}/attachments?filename=wrench.png`,
      { method: 'POST', headers: { 'Content-Type': 'image/png' }, body: new Blob([new Uint8Array([1, 2, 3])], { type: 'image/png' }) },
      store,
    );
    expect((await handleDemoRequest<Item>(`/api/v1/items/${bare.id}`, { method: 'GET' }, store)).primary_image_id).toBe(uploadedImg.id);

    const uploadedThumb = await handleDemoRequest<Blob>(
      `/api/v1/attachments/${uploadedImg.id}/thumbnail?size=md`,
      { method: 'GET' },
      store,
    );
    expect(uploadedThumb).toBeInstanceOf(Blob);

    // Deleting the image clears primary_image_id back to null
    await handleDemoRequest(`/api/v1/attachments/${uploadedImg.id}`, { method: 'DELETE' }, store);
    expect((await handleDemoRequest<Item>(`/api/v1/items/${bare.id}`, { method: 'GET' }, store)).primary_image_id).toBeNull();
  });

  test('lists, creates, edits, deletes and searches comments on items and locations', async () => {
    const initial = await handleDemoRequest<PageComment>(
      '/api/v1/items/20/comments',
      { method: 'GET' },
      store,
    );
    expect(initial.total).toBe(1);
    expect(initial.items[0]?.body).toContain('runout');

    const foundBySeedComment = await handleDemoRequest<PageItem>(
      '/api/v1/search?q=runout',
      { method: 'GET' },
      store,
    );
    expect(foundBySeedComment.items.some((item) => item.id === 20)).toBe(true);

    const added = await handleDemoRequest<Comment>(
      '/api/v1/items/20/comments',
      jsonInit('POST', { body: '  Lubricated planetary gearbox  ' }),
      store,
    );
    expect(added.body).toBe('Lubricated planetary gearbox');
    expect(added.author).toEqual({ id: 1, name: 'Demo User', removed: false });
    expect(initial.items[0]?.author).toEqual(added.author);

    const foundByNew = await handleDemoRequest<PageItem>(
      '/api/v1/search?q=gearbox',
      { method: 'GET' },
      store,
    );
    expect(foundByNew.items.some((item) => item.id === 20)).toBe(true);

    const edited = await handleDemoRequest<Comment>(
      `/api/v1/comments/${added.id}`,
      jsonInit('PATCH', { body: 'Replaced commutator' }),
      store,
    );
    expect(edited.body).toBe('Replaced commutator');

    const locComment = await handleDemoRequest<Comment>(
      '/api/v1/locations/2/comments',
      jsonInit('POST', { body: 'Added surge protector' }),
      store,
    );
    expect(locComment.entity_type).toBe('location');

    await expect(
      handleDemoRequest('/api/v1/items/20/comments', jsonInit('POST', { body: '   ' }), store),
    ).rejects.toMatchObject({ status: 422, code: 'validation' });

    await handleDemoRequest(`/api/v1/comments/${added.id}`, { method: 'DELETE' }, store);
    await expect(
      handleDemoRequest(`/api/v1/comments/${added.id}`, { method: 'GET' }, store),
    ).rejects.toMatchObject({ status: 404, code: 'not_found' });

    // Deleting the item removes its remaining comments.
    const seedCommentId = initial.items[0]!.id;
    await handleDemoRequest('/api/v1/items/20', { method: 'DELETE' }, store);
    await expect(
      handleDemoRequest(`/api/v1/comments/${seedCommentId}`, { method: 'GET' }, store),
    ).rejects.toMatchObject({ status: 404, code: 'not_found' });
  });

  test('expanded sample dataset has skewed brands, rich comments, and bundled attachments', async () => {
    const first200 = await handleDemoRequest<PageItem>(
      '/api/v1/items?archived=include&limit=200&offset=0',
      { method: 'GET' },
      store,
    );
    const rest100 = await handleDemoRequest<PageItem>(
      '/api/v1/items?archived=include&limit=200&offset=200',
      { method: 'GET' },
      store,
    );
    const allItems = [...first200.items, ...rest100.items];
    expect(allItems).toHaveLength(305);

    const brandCounts = new Map<string, number>();
    for (const item of allItems) {
      if (typeof item.extra.brand === 'string') {
        brandCounts.set(item.extra.brand, (brandCounts.get(item.extra.brand) ?? 0) + 1);
      }
    }
    const sortedBrands = [...brandCounts.entries()].sort((a, b) => b[1] - a[1]);
    expect(sortedBrands).toHaveLength(18);
    expect(sortedBrands[0]![1]).toBeGreaterThan(sortedBrands[sortedBrands.length - 1]![1] * 5);

    const tags = await handleDemoRequest<PageTag>('/api/v1/tags?limit=50', { method: 'GET' }, store);
    expect(tags.total).toBe(21);

    // Check edited comments and attachment URLs across seeded items/locations
    const grinderComments = await handleDemoRequest<PageComment>(
      '/api/v1/items/12/comments',
      { method: 'GET' },
      store,
    );
    expect(grinderComments.total).toBe(2);
    expect(grinderComments.items.some((c) => c.updated_at !== c.created_at)).toBe(true);

    const benchFiles = await handleDemoRequest<PageAttachment>(
      '/api/v1/locations/2/attachments',
      { method: 'GET' },
      store,
    );
    expect(benchFiles.total).toBe(4);
    expect(demoAttachmentUrl(benchFiles.items[0]!.id)).not.toBe('');
  });

  test('seed expansion matches the totals pinned in sample_archive.rs', () => {
    const seed = createDemoSeed();
    expect(seed.items).toHaveLength(305);
    expect(seed.items.filter((item) => !item.archived)).toHaveLength(285);
    expect(seed.items.filter((item) => item.archived)).toHaveLength(20);
    expect(seed.locations).toHaveLength(33);
    expect(seed.tags).toHaveLength(21);
    expect(seed.fields).toHaveLength(11);
    expect(seed.attachments).toHaveLength(98);
    expect(new Set(seed.attachments.map((attachment) => attachment.sha256)).size).toBe(95);
    expect(seed.comments).toHaveLength(79);
    expect(seed.comments.filter((comment) => comment.updated_at !== comment.created_at)).toHaveLength(
      25,
    );
    expect(seed.items.filter((item) => item.location_id === null)).toHaveLength(6);
    expect(
      seed.attachments
        .slice(0, 2)
        .map((attachment) => [attachment.id, attachment.entity_type, attachment.entity_id]),
    ).toEqual([
      [1, 'item', 20],
      [2, 'item', 20],
    ]);
    expect(seed.items.find((item) => item.id === 21)).toMatchObject({
      name: 'Impact driver',
      quantity: 1,
      location_id: 2,
      archived: false,
      created_at: '2025-02-15T08:00:00.000Z',
      updated_at: '2025-03-01T10:15:00.000Z',
      extra: {
        condition: 'Good',
        brand: 'ApexTools',
        power_source: ['Battery'],
        purchased_on: '2023-06-01',
        warranty_months: 36,
        model_number: 'AT-ID18',
        price: 149,
        insured: false,
        reference_url: 'https://example.com/manuals/at-id18',
      },
    });
    expect(seed.itemTags[21]).toEqual([7, 8, 9]);
    expect(seed.items.filter((item) => item.location_id === 33).map((item) => item.name)).toEqual([
      'Empty',
      expect.stringMatching(/^Full details/),
      'Comments',
      'Picture scaling',
      'File types',
    ]);
    expect(
      seed.comments.filter((c) => c.entity_type === 'item' && c.entity_id === 303),
    ).toHaveLength(25);
    expect(
      seed.attachments
        .filter((a) => a.entity_type === 'item' && a.entity_id === 305)
        .map((a) => a.mime_type)
        .sort(),
    ).toEqual([
      'application/pdf',
      'application/zip',
      'audio/mp4',
      'image/avif',
      'image/gif',
      'image/jpeg',
      'image/png',
      'image/svg+xml',
      'image/webp',
      'text/csv',
      'text/plain',
      'text/plain',
      'video/mp4',
    ]);
    expect(
      seed.attachments.filter((a) => a.entity_type === 'item' && a.entity_id === 304),
    ).toHaveLength(6);
    expect(seed.items.find((item) => item.id === 42)).toMatchObject({
      name: 'Screwdriver bits',
      quantity: 25,
      extra: { condition: 'New' },
    });
  });

  test('rejects unknown demo endpoints with 404 ApiError', async () => {
    await expect(handleDemoRequest('/api/v1/does-not-exist', { method: 'GET' }, store)).rejects.toBeInstanceOf(
      ApiError,
    );
  });
});

describe('demo number bounds', () => {
  const items = (query: string, store: DemoStore) =>
    handleDemoRequest<PageItem>(`/api/v1/items?limit=200&${query}`, { method: 'GET' }, store);

  test('keep the items within them, bounds included', async () => {
    const store = new DemoStore();
    const all = [...(await items('', store)).items, ...(await items('offset=200', store)).items];
    const price = (item: Item) => item.extra['price'] as number | undefined;
    const bound = all.map(price).find((value) => value !== undefined)!;

    const within = await items(`field_min=price%3D${bound}&field_max=price%3D${bound}`, store);

    expect(within.total).toBeGreaterThan(0);
    expect(within.total).toBe(all.filter((item) => price(item) === bound).length);
  });

  test('apply to field values and tag counts', async () => {
    const store = new DemoStore();
    const none = 'field_min=price%3D1e12';

    await expect(
      handleDemoRequest(`/api/v1/fields/item/price/values?${none}`, { method: 'GET' }, store),
    ).resolves.toEqual([]);
    await expect(
      handleDemoRequest(`/api/v1/tags/counts?${none}`, { method: 'GET' }, store),
    ).resolves.toEqual([]);
  });

  test.each(['price%3Dabc', 'brand%3D1', 'gone%3D1'])('refuse %s', async (bound) => {
    const store = new DemoStore();

    await expect(items(`field_max=${bound}`, store)).rejects.toMatchObject({ status: 422 });
  });
});

describe('demo item property filters', () => {
  const list = (store: DemoStore, query: string) =>
    handleDemoRequest<PageItem>(`/api/v1/items?limit=200&${query}`, { method: 'GET' }, store);
  const names = async (store: DemoStore, query: string) =>
    (await list(store, query)).items.map(({ name }) => name).sort();

  /** The demo store with two more items, made later than every seeded one. */
  function twoItems(): DemoStore {
    vi.useFakeTimers({ toFake: ['Date'] });
    try {
      vi.setSystemTime(new Date('2090-01-01T23:00:00Z'));
      const store = new DemoStore();
      store.createItem({ name: 'Ångstrykjärn', quantity: 2 });
      store.createItem({ name: 'Empty jar', quantity: 0 });
      return store;
    } finally {
      vi.useRealTimers();
    }
  }

  test('finds items by a part of the name in any case', async () => {
    expect(await names(twoItems(), `name=${encodeURIComponent('ÅNG')}`)).toEqual(['Ångstrykjärn']);
  });

  test('gives the ends of the matching items', async () => {
    const store = twoItems();
    const ranges = (query: string) =>
      handleDemoRequest(`/api/v1/items/ranges?${query}`, { method: 'GET' }, store);
    const since = 'created_from=2090-01-01T00:00:00Z';
    const added = { low: '2090-01-01T23:00:00.000Z', high: '2090-01-01T23:00:00.000Z' };
    expect(await ranges(since)).toEqual({
      quantity: { low: 0, high: 2 },
      created_at: added,
      updated_at: added,
    });
    expect(await ranges(`${since}&quantity_min=1`)).toMatchObject({ quantity: { low: 2, high: 2 } });
    expect(await ranges(`${since}&q=`)).toEqual({
      quantity: null,
      created_at: null,
      updated_at: null,
    });
  });

  test('includes both days of a date field range', async () => {
    const store = twoItems();
    store.createField('item', 'filed', {
      name: 'Filed',
      field_type: 'date',
      unit: null,
      choices: [],
      multi_choice: false,
      default_value: null,
      sort_order: 99,
    });
    store.createItem({ name: 'Filed lamp', extra: { filed: '2027-01-02' } });
    const both = 'field_min=filed%3D2027-01-02&field_max=filed%3D2027-01-02';
    expect(await names(store, both)).toEqual(['Filed lamp']);
    expect(await names(store, 'field_max=filed%3D2027-01-01')).toEqual([]);
    await expect(list(store, 'field_min=filed%3D2027')).rejects.toMatchObject({ status: 422 });
  });

  test('includes both ends of a quantity range', async () => {
    const store = twoItems();
    const since = 'created_from=2090-01-01T00:00:00Z';
    expect(await names(store, `${since}&quantity_max=0`)).toEqual(['Empty jar']);
    expect(await names(store, `${since}&quantity_min=2&quantity_max=2`)).toEqual(['Ångstrykjärn']);
    await expect(list(store, 'quantity_min=-1')).rejects.toMatchObject({ status: 422 });
  });

  test('includes the instant a range starts at and excludes the one it ends before', async () => {
    const store = twoItems();
    const both = ['Empty jar', 'Ångstrykjärn'];
    expect(await names(store, 'created_from=2090-01-01T23:00:00Z')).toEqual(both);
    expect(await names(store, `created_from=${encodeURIComponent('2090-01-02T00:00:00+01:00')}`)).toEqual(both);
    expect(await names(store, 'created_from=2090-01-01T00:00:00Z&created_before=2090-01-01T23:00:00Z')).toEqual([]);
    expect(await names(store, 'updated_from=2090-01-01T23:00:00Z')).toEqual(both);
    await expect(list(store, 'created_from=now')).rejects.toMatchObject({ status: 422 });
    await expect(list(store, 'updated_before=2090-01-02')).rejects.toMatchObject({ status: 422 });
  });

  test('applies the property filters to search, field values and tag counts', async () => {
    const store = twoItems();
    const get = <T>(url: string) => handleDemoRequest<T>(url, { method: 'GET' }, store);
    const found = await get<PageItem>('/api/v1/search?q=empty&quantity_min=1&created_from=2090-01-01T00:00:00Z');
    expect(found.items).toEqual([]);
    expect(await get<TagCount[]>('/api/v1/tags/counts?name=nothing-is-called-this')).toEqual([]);
    expect(
      await get<FieldValueCount[]>('/api/v1/fields/item/condition/values?name=nothing-is-called-this'),
    ).toEqual([]);
  });
});

test('fills a date field defaulting to today with the browser’s date', () => {
  onTestFinished(() => void vi.useRealTimers());
  vi.useFakeTimers();
  vi.setSystemTime(new Date(2027, 0, 5, 23, 30));
  const store = new DemoStore();
  const draft = { name: 'Checked', field_type: 'date', default_value: 'today' } as const;
  store.createField('item', 'checked', draft);
  store.createField('location', 'checked', draft);

  expect(store.createItem({ name: 'Drill' }).extra).toMatchObject({ checked: '2027-01-05' });
  expect(store.createLocation({ name: 'Shed' }).extra).toMatchObject({ checked: '2027-01-05' });
  expect(() => store.createItem({ name: 'Saw', extra: { checked: 'today' } })).toThrow(ApiError);
});

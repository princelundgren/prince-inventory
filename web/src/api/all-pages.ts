interface Page<Record> {
  items: Record[];
  total: number;
}

/** The largest page the API gives. */
const LIMIT = 200;

/** Every record of a paged list, however many pages the server has. */
export async function allPages<Record>(
  read: (page: { limit: number; offset: number }) => Promise<Page<Record>>,
): Promise<Record[]> {
  const records: Record[] = [];
  for (;;) {
    const page = await read({ limit: LIMIT, offset: records.length });
    records.push(...page.items);
    if (page.items.length === 0 || records.length >= page.total) {
      return records;
    }
  }
}

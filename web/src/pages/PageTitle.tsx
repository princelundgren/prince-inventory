/**
 * Names the browser tab after a page. Render at most one at a time: React keeps every mounted
 * `<title>` in the head. It puts this one before the one in `index.html`, which names the tab
 * while no page does.
 */
export function PageTitle({ page }: { page: string }) {
  return <title>{`${page} · PrinceInventory`}</title>;
}

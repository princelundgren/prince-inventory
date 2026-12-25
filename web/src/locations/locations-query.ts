import { queryOptions } from '@tanstack/react-query';
import { getLocation, locationTree } from '../api/generated/client';
import type { LocationNode } from '../api/generated/model';

export const locationsQuery = queryOptions({
  queryKey: ['locations'],
  queryFn: ({ signal }) => locationTree({ signal }),
});

export function locationQuery(id: number) {
  return queryOptions({
    queryKey: ['location', id],
    queryFn: ({ signal }) => getLocation(id, { signal }),
  });
}

/** The name of every location in the tree, by its id. */
export function locationNames(tree: LocationNode[]): Map<number, string> {
  return new Map(
    tree.flatMap(({ id, name, children }) => [[id, name] as const, ...locationNames(children)]),
  );
}

export interface LocationOption {
  id: number;
  /** Its name after the names of the locations that contain it. */
  path: string;
}

/** Every location, each before the ones in it. */
export function locationOptions(tree: LocationNode[], container = ''): LocationOption[] {
  return tree.flatMap(({ id, name, children }) => {
    const path = `${container}${name}`;
    return [{ id, path }, ...locationOptions(children, `${path} / `)];
  });
}

/** The tree without this location and those inside it, which it cannot be moved into. */
export function withoutLocation(tree: LocationNode[], id: number | undefined): LocationNode[] {
  return tree
    .filter((node) => node.id !== id)
    .map((node) => ({ ...node, children: withoutLocation(node.children, id) }));
}

/** Whether the location is this one or inside it, at any depth. */
export function holdsLocation(node: LocationNode, id: number | undefined): boolean {
  return node.id === id || node.children.some((child) => holdsLocation(child, id));
}

/** The location after the ones that contain it, outermost first; empty if it is not in the tree. */
export function locationPath(tree: LocationNode[], id: number): LocationNode[] {
  for (const node of tree) {
    if (node.id === id) {
      return [node];
    }
    const inside = locationPath(node.children, id);
    if (inside.length > 0) {
      return [node, ...inside];
    }
  }
  return [];
}

import { queryOptions } from '@tanstack/react-query';
import { listPictures } from '../api/generated/client';
import type { Picture } from '../api/generated/model';
import { DRAWING_URLS } from './drawings';

/** The picture library. It is part of the server, so it is read once. */
export const picturesQuery = queryOptions({
  queryKey: ['pictures'],
  queryFn: ({ signal }) => listPictures({ signal }),
  staleTime: 'static',
  gcTime: Infinity,
});

/** The address of the drawing a name shows, if this app has it. */
export function drawingUrl(picture: Picture): string | undefined {
  return DRAWING_URLS.get(picture.drawing ?? picture.id);
}

/** The categories that have a name, in alphabetical order. */
export function pictureCategories(pictures: Picture[]): string[] {
  return [...new Set(pictures.map(({ category }) => category))].sort((a, b) => a.localeCompare(b));
}

/** The most names that are put first for matching the item's name. */
const MAX_SUGGESTED = 12;

export interface PictureSearch {
  /** What was typed in the search box. */
  query: string;
  /** A category, or nothing for all of them. */
  category: string | undefined;
  /** The name of the item the picture is for. */
  itemName: string;
}

export interface FoundPictures {
  /** Names that match the item's name, best first. Empty while something is searched for. */
  suggested: Picture[];
  /** Every other name that was asked for. */
  rest: Picture[];
}

/**
 * The names to offer. A search matches the start of each typed word in a name or its search words,
 * and puts names before search words and names like the item's before others.
 */
export function findPictures(pictures: Picture[], search: PictureSearch): FoundPictures {
  const itemWords = words(search.itemName);
  const typed = words(search.query);
  const found = pictures
    .filter(({ category }) => search.category === undefined || category === search.category)
    .map((picture) => ({
      picture,
      likeness: likeness(picture, itemWords),
      rank: rank(picture, typed),
    }))
    .filter(({ rank }) => rank !== undefined)
    .sort(
      (a, b) =>
        a.rank! - b.rank! ||
        b.likeness - a.likeness ||
        a.picture.name.localeCompare(b.picture.name),
    );
  if (typed.length > 0) {
    return { suggested: [], rest: found.map(({ picture }) => picture) };
  }
  const suggested = found
    .filter(({ likeness }) => likeness > 0)
    .slice(0, MAX_SUGGESTED)
    .map(({ picture }) => picture);
  const isSuggested = new Set(suggested);
  return {
    suggested,
    rest: found
      .map(({ picture }) => picture)
      .filter((picture) => !isSuggested.has(picture))
      .sort((a, b) => a.name.localeCompare(b.name)),
  };
}

/**
 * The drawing name for an item that has none chosen: the longest one whose words are all in the
 * item's name, the last word included, so that a "Battery charger" is not taken for a battery.
 */
export function suggestPicture(pictures: Picture[], itemName: string): Picture | undefined {
  const item = words(itemName).map(singular);
  const last = item.at(-1);
  if (last === undefined) {
    return undefined;
  }
  let best: { picture: Picture; length: number } | undefined;
  for (const picture of pictures) {
    const name = nameWords(picture);
    if (
      name.includes(last) &&
      name.every((word) => item.includes(word)) &&
      name.length > (best?.length ?? 0)
    ) {
      best = { picture, length: name.length };
    }
  }
  return best?.picture;
}

// Every row of a list asks on each render, so each library name is normalized only once.
const NAME_WORDS = new WeakMap<Picture, string[]>();

function nameWords(picture: Picture): string[] {
  let name = NAME_WORDS.get(picture);
  if (name === undefined) {
    name = words(picture.name).map(singular);
    NAME_WORDS.set(picture, name);
  }
  return name;
}

function words(text: string): string[] {
  return text
    .normalize('NFKD')
    .replace(/\p{M}/gu, '')
    .toLowerCase()
    .split(/[^\p{L}\p{N}]+/u)
    .filter((word) => word !== '');
}

/** Good enough to match "saws" with "saw" and "boxes" with "box". */
function singular(word: string): string {
  if (/(?:ss|sh|ch|x)es$/.test(word)) {
    return word.slice(0, -2);
  }
  return word.length > 3 && word.endsWith('s') && !word.endsWith('ss') ? word.slice(0, -1) : word;
}

/** How much a name is like the item's: 0 when nothing in it is. */
function likeness(picture: Picture, itemWords: string[]): number {
  const wanted = new Set(itemWords.filter((word) => word.length > 1).map(singular));
  if (wanted.size === 0) {
    return 0;
  }
  // A name may hold a single letter, as in USB-C, so all of the item's words count here.
  const item = new Set(itemWords.map(singular));
  const name = words(picture.name).map(singular);
  if (name.every((word) => item.has(word))) {
    return 100 + name.length;
  }
  const others = new Set(picture.words.map(singular));
  let score = 0;
  for (const word of wanted) {
    score += name.includes(word) ? 3 : others.has(word) ? 1 : 0;
  }
  return score;
}

/** Lower is better. Nothing when the name does not match what was typed. */
function rank(picture: Picture, typed: string[]): number | undefined {
  if (typed.length === 0) {
    return 0;
  }
  const name = words(picture.name);
  const all = [...name, ...picture.words];
  const startsWord = (among: string[]) =>
    typed.every((part) => among.some((word) => word.startsWith(part)));
  if (name.join(' ').startsWith(typed.join(' '))) {
    return 0;
  }
  if (startsWord(name)) {
    return 1;
  }
  return startsWord(all) ? 2 : undefined;
}

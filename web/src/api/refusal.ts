import { hasCode } from './request';

/** A value of a form that the server refused. */
export interface Refusal {
  /**
   * `name`, `description`, `quantity`, `unit`, `choices`, `default`, `key`, or `extra.` and the key
   * of a custom field.
   */
  field: string;
  /** What is wrong, mostly without the field's name. */
  problem: string;
}

/** By the start of the server's message. The pattern keeps what follows the field's name. */
const MESSAGES: [field: string, pattern: RegExp][] = [
  ['name', /^name (.*)$/],
  ['tags', /^tag name (.*)$/],
  ['description', /^description (.*)$/],
  // A negative quantity is refused while the request is read, which wraps the message.
  ['quantity', /(?:^|: )quantity (cannot be negative \(got -\d+\))/],
  ['unit', /^unit (.*)$/],
  ['default', /^default value (.*)$/],
  ['choices', /^choices (.*)$/],
  ['choices', /^(a choice .*)$/],
];

/** The field that the server's message is about, or `undefined` if it names none. */
export function readRefusal(error: Error): Refusal | undefined {
  // The key is part of the address, so a bad one makes the request invalid.
  if (hasCode(error, 'invalid_request')) {
    const problem = /^Invalid URL: (field key .*)$/.exec(error.message)?.[1];
    return problem === undefined ? undefined : { field: 'key', problem };
  }
  if (!hasCode(error, 'validation')) {
    return undefined;
  }
  const custom = /^field '([a-z0-9_]+)' (must be .*)$/.exec(error.message);
  if (custom !== null) {
    return { field: `extra.${custom[1]}`, problem: custom[2]! };
  }
  for (const [field, pattern] of MESSAGES) {
    const problem = pattern.exec(error.message)?.[1];
    if (problem !== undefined) {
      return { field, problem };
    }
  }
  return undefined;
}

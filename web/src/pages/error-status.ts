/** The `status` of an input: the error, if there is a problem to show. */
export function errorStatus(problem: string | undefined) {
  return problem === undefined ? undefined : { type: 'error' as const, message: problem };
}

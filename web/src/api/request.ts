import type { ProblemDetails } from './generated/model';

/** An answer other than success. `code` is `null` when it did not come from the API itself. */
export class ApiError extends Error {
  readonly status: number;
  readonly code: string | null;

  constructor(status: number, code: string | null, message: string) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
    this.code = code;
  }
}

/** Sends every request of the generated client. Throws `ApiError` unless the answer is a success. */
export async function request<T>(url: string, init: RequestInit): Promise<T> {
  if (import.meta.env.VITE_DEMO === '1') {
    const { handleDemoRequest } = await import('../demo/handler');
    return handleDemoRequest<T>(url, init);
  }
  const response = await fetch(url, init);
  if (!response.ok) {
    throw await readError(response);
  }
  return (response.status === 204 ? undefined : await response.json()) as T;
}

async function readError(response: Response): Promise<ApiError> {
  const problem = (await response.json().catch(() => null)) as Partial<ProblemDetails> | null;
  if (typeof problem?.code === 'string' && typeof problem.detail === 'string') {
    return new ApiError(response.status, problem.code, problem.detail);
  }
  return new ApiError(response.status, null, `The server answered with status ${response.status}`);
}

export function hasCode(error: Error | null, code: string): boolean {
  return error instanceof ApiError && error.code === code;
}

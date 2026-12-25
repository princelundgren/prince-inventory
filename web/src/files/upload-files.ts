import { uploadItemAttachment, uploadLocationAttachment } from '../api/generated/client';
import type { EntityType } from '../api/generated/model';
import { ApiError } from '../api/request';

/** Attaches the files one after the other. Stops at the first that fails, and says which it was. */
export async function uploadFiles(entityType: EntityType, id: number, files: File[]) {
  const send = entityType === 'item' ? uploadItemAttachment : uploadLocationAttachment;
  for (const [index, file] of files.entries()) {
    const type = file.type === '' ? 'application/octet-stream' : file.type;
    try {
      await send(id, file, { filename: file.name }, { headers: { 'Content-Type': type } });
    } catch (error) {
      throw failureOf(file, files.length - index - 1, error);
    }
  }
}

function failureOf(file: File, notSent: number, error: unknown): Error {
  const reason = error instanceof Error ? error.message : String(error);
  const rest = notSent === 0 ? '' : ` (files after it that were not sent: ${notSent})`;
  const message = `${file.name}: ${reason}${rest}`;
  return error instanceof ApiError
    ? new ApiError(error.status, error.code, message)
    : new Error(message, { cause: error });
}

import { AlertDialog } from '@astryxdesign/core/AlertDialog';
import { Button } from '@astryxdesign/core/Button';
import { useAnnounce } from '@astryxdesign/core/hooks';
import { HStack } from '@astryxdesign/core/HStack';
import { List, ListItem } from '@astryxdesign/core/List';
import { StackItem } from '@astryxdesign/core/Stack';
import { Heading, Text } from '@astryxdesign/core/Text';
import { TextArea } from '@astryxdesign/core/TextArea';
import { Timestamp } from '@astryxdesign/core/Timestamp';
import { VStack } from '@astryxdesign/core/VStack';
import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react';
import {
  createItemComment,
  createLocationComment,
  deleteComment,
  editComment,
} from '../api/generated/client';
import type { Comment, EntityType } from '../api/generated/model';
import { useWrite } from '../api/use-write';
import { LeaveGuard } from '../pages/LeaveGuard';
import { Description } from '../text/Description';
import {
  canSubmitComment,
  commentExcerpt,
  commentTargetKey,
  isCommentEdited,
  shownCommentLimit,
} from './comment-state';

interface CommentListProps {
  entityType: EntityType;
  /** The ID of the item or location that has the comments. */
  id: number;
  comments: Comment[];
}

/**
 * Timestamped notes on a record, ordered oldest first, with inline add, edit and delete controls.
 */
export function CommentList(props: CommentListProps) {
  return <CommentListInner key={commentTargetKey(props.entityType, props.id)} {...props} />;
}

function CommentListInner({ entityType, id, comments }: CommentListProps) {
  const [addDirty, setAddDirty] = useState(false);
  const [dirtyRows, setDirtyRows] = useState<Set<number>>(() => new Set());
  const setRowDirty = useCallback((commentId: number, dirty: boolean) => {
    setDirtyRows((previous) => {
      const has = previous.has(commentId);
      if (has === dirty) {
        return previous;
      }
      const next = new Set(previous);
      if (dirty) {
        next.add(commentId);
      } else {
        next.delete(commentId);
      }
      return next;
    });
  }, []);
  const hasUnsent = addDirty || dirtyRows.size > 0;

  return (
    <VStack gap={2}>
      <Heading level={3} accessibilityLevel={2}>
        Comments
      </Heading>
      {comments.length === 0 ? (
        <Text color="secondary">No comments yet</Text>
      ) : (
        <List hasDividers>
          {comments.map((comment) => (
            <CommentRow key={comment.id} comment={comment} onDirtyChange={setRowDirty} />
          ))}
        </List>
      )}
      <AddCommentForm entityType={entityType} id={id} onDirtyChange={setAddDirty} />
      <LeaveGuard
        isNeeded={() => hasUnsent}
        title="Leave without saving?"
        description="Your unsent comment will be lost."
      />
    </VStack>
  );
}

function CommentRow({
  comment,
  onDirtyChange,
}: {
  comment: Comment;
  onDirtyChange: (id: number, dirty: boolean) => void;
}) {
  const announce = useAnnounce();
  const [isEditing, setIsEditing] = useState(false);
  const [original, setOriginal] = useState(comment.body);
  const [draft, setDraft] = useState(comment.body);
  const editButton = useRef<HTMLButtonElement>(null);
  const wasEditing = useRef(false);
  const isDirty = isEditing && draft !== original;
  useEffect(() => {
    if (wasEditing.current && !isEditing) {
      editButton.current?.focus();
    }
    wasEditing.current = isEditing;
  }, [isEditing]);
  useEffect(() => {
    onDirtyChange(comment.id, isDirty);
    return () => onDirtyChange(comment.id, false);
  }, [comment.id, isDirty, onDirtyChange]);
  const save = useWrite(
    (body: string) => editComment(comment.id, { body }),
    () => {
      setIsEditing(false);
      announce('Saved comment');
    },
  );

  function startEditing() {
    setOriginal(comment.body);
    setDraft(comment.body);
    setIsEditing(true);
  }

  function handleSubmit(event: FormEvent) {
    event.preventDefault();
    if (!canSubmitComment(draft) || save.isPending) {
      return;
    }
    if (!isDirty) {
      setIsEditing(false);
      return;
    }
    save.mutate(draft);
  }

  if (isEditing) {
    return (
      <ListItem
        align="start"
        label={
          <VStack as="form" gap={2} onSubmit={handleSubmit}>
            <TextArea
              label="Edit comment"
              isLabelHidden
              value={draft}
              onChange={setDraft}
              rows={3}
              maxLength={shownCommentLimit(draft)}
              isDisabled={save.isPending}
              hasAutoFocus
            />
            <HStack gap={2}>
              <Button
                label="Save"
                type="submit"
                size="sm"
                variant="primary"
                isDisabled={!canSubmitComment(draft)}
                isLoading={save.isPending}
              />
              <Button
                label="Cancel"
                size="sm"
                variant="ghost"
                isDisabled={save.isPending}
                onClick={() => setIsEditing(false)}
              />
            </HStack>
          </VStack>
        }
      />
    );
  }

  const excerpt = commentExcerpt(comment.body);

  return (
    <ListItem
      align="start"
      label={<Description text={comment.body} />}
      description={
        <HStack gap={2} vAlign="center" wrap="wrap">
          <Text type="supporting">
            <Timestamp value={comment.created_at} format="date_time" />
            {comment.author && ` by ${comment.author.name}`}
            {comment.author?.removed && ' (removed)'}
            {isCommentEdited(comment) && ' (edited)'}
          </Text>
          <HStack gap={1}>
            <Button
              ref={editButton}
              label={`Edit comment: ${excerpt}`}
              size="sm"
              variant="ghost"
              onClick={startEditing}
            >
              Edit
            </Button>
            <DeleteCommentButton id={comment.id} excerpt={excerpt} />
          </HStack>
        </HStack>
      }
    />
  );
}

function DeleteCommentButton({ id, excerpt }: { id: number; excerpt: string }) {
  const announce = useAnnounce();
  const [isAsking, setIsAsking] = useState(false);
  const remove = useWrite(
    async () => {
      try {
        await deleteComment(id);
      } finally {
        setIsAsking(false);
      }
    },
    () => announce('Deleted comment'),
  );

  return (
    <>
      <Button
        label={`Delete comment: ${excerpt}`}
        size="sm"
        variant="ghost"
        isLoading={remove.isPending}
        onClick={() => setIsAsking(true)}
      >
        Delete
      </Button>
      <AlertDialog
        isOpen={isAsking}
        onOpenChange={() => {
          if (!remove.isPending) {
            setIsAsking(false);
          }
        }}
        title="Delete this comment?"
        description={`“${excerpt}” — this cannot be undone.`}
        actionLabel="Delete"
        isActionLoading={remove.isPending}
        onAction={() => remove.mutate()}
      />
    </>
  );
}

function AddCommentForm({
  entityType,
  id,
  onDirtyChange,
}: {
  entityType: EntityType;
  id: number;
  onDirtyChange: (dirty: boolean) => void;
}) {
  const announce = useAnnounce();
  const [body, setBody] = useState('');
  const isDirty = body.trim() !== '';
  useEffect(() => {
    onDirtyChange(isDirty);
    return () => onDirtyChange(false);
  }, [isDirty, onDirtyChange]);
  const create = entityType === 'item' ? createItemComment : createLocationComment;
  const add = useWrite(
    (text: string) => create(id, { body: text }),
    () => {
      setBody('');
      announce('Added comment');
    },
  );

  function handleSubmit(event: FormEvent) {
    event.preventDefault();
    if (!canSubmitComment(body) || add.isPending) {
      return;
    }
    add.mutate(body);
  }

  return (
    <HStack as="form" gap={2} vAlign="end" onSubmit={handleSubmit}>
      <StackItem size="fill" style={{ minWidth: 0 }}>
        <TextArea
          label="Add a comment"
          isLabelHidden
          placeholder="Add a comment…"
          value={body}
          onChange={setBody}
          rows={body === '' ? 1 : 3}
          width="100%"
          // The counter takes a line of its own, so it shows only near the limit.
          maxLength={shownCommentLimit(body)}
          isDisabled={add.isPending}
        />
      </StackItem>
      <Button
        label="Add comment"
        type="submit"
        variant="secondary"
        isDisabled={!canSubmitComment(body)}
        isLoading={add.isPending}
      >
        Add
      </Button>
    </HStack>
  );
}

import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Card } from '@astryxdesign/core/Card';
import { Center } from '@astryxdesign/core/Center';
import { Divider } from '@astryxdesign/core/Divider';
import { FormLayout } from '@astryxdesign/core/FormLayout';
import { Heading } from '@astryxdesign/core/Heading';
import { Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useRef, type ReactNode } from 'react';
import { Logo } from '../Logo';
import { PageTitle } from './PageTitle';
import { useFocusRefused } from './use-focus-refused';

interface WelcomePageProps {
  title: string;
  /** What the browser tab says. */
  tabTitle: string;
  description: string;
  submitLabel: string;
  isSubmitting: boolean;
  canSubmit: boolean;
  /** What went wrong, unless a field already shows it. */
  problem: string | null;
  /** Another way in, offered above the form, whose own button then steps back. */
  alternative?: ReactNode;
  onSubmit: () => void;
  children: ReactNode;
}

/** The centred form that signing in and first-run setup share. */
export function WelcomePage(props: WelcomePageProps) {
  const form = useRef<HTMLFormElement>(null);
  useFocusRefused(form, props.isSubmitting);

  return (
    <Center role="main" minHeight="100dvh" padding={6}>
      <PageTitle page={props.tabTitle} />
      <Card padding={8} width="100%" maxWidth={400}>
        <form
          ref={form}
          onSubmit={(event) => {
            event.preventDefault();
            if (props.canSubmit && !props.isSubmitting) {
              props.onSubmit();
            }
          }}
        >
          <VStack gap={4}>
            <Logo size={48} />
            <VStack gap={1}>
              <Heading level={1}>{props.title}</Heading>
              <Text type="body" color="secondary">
                {props.description}
              </Text>
            </VStack>
            {props.problem !== null && <Banner role="alert" status="error" title={props.problem} />}
            {props.alternative && (
              <>
                {props.alternative}
                <Divider label="or" />
              </>
            )}
            <FormLayout>{props.children}</FormLayout>
            <Button
              label={props.submitLabel}
              type="submit"
              variant={props.alternative ? 'secondary' : 'primary'}
              width="100%"
              isDisabled={!props.canSubmit}
              isLoading={props.isSubmitting}
            />
          </VStack>
        </form>
      </Card>
    </Center>
  );
}

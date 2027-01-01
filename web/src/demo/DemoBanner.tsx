import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { useToast } from '@astryxdesign/core/Toast';
import { useQueryClient } from '@tanstack/react-query';

export function DemoBanner() {
  const queryClient = useQueryClient();
  const showToast = useToast();

  async function reset() {
    if (import.meta.env.VITE_DEMO === '1') {
      const { resetDemoStore } = await import('./store');
      resetDemoStore();
    }
    queryClient.removeQueries({ type: 'inactive' });
    await queryClient.resetQueries();
    showToast({ body: 'Demo data reset' });
  }

  return (
    <Banner
      container="section"
      status="info"
      title="Demo mode"
      description="Changes stay in this tab and reset on reload."
      endContent={<Button label="Reset demo" variant="ghost" clickAction={reset} />}
    />
  );
}
